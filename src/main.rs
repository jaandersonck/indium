use openrouter_rs::{
    OpenRouterClient, api::chat::{ChatCompletionRequest, Message}, types::{CompletionsResponse, Role},
};
use dotenv::dotenv;
use openrouter_rs::types::{ServerTool, ToolCall, TypedTool};
use prompted::input;
use serde::{Deserialize, Serialize};
use schemars::JsonSchema;
use std::process::Command;
use serde_json::json;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender, unbounded_channel};

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct Shell {
    /// The command to run. No TTY, so use non-interactive flags (e.g. `git --no-pager log`).
    command: String
}
impl TypedTool for Shell {
    fn name() -> &'static str {
        "shell"
    }
    fn description() -> &'static str {
        "Run a command via `/bin/zsh -c` on the user's machine and get its stdout back. \
         Each call is a fresh shell: no cwd, env, or background job carries over. stderr and the \
         exit code are discarded, so add `2>&1` (and `; echo exit=$?`) when a failure must be \
         visible, and trim noisy output (e.g. `| tail -40`) to keep the result small. The user sees \
         most often only your messages, so summarize what matters."
    }
}
impl Shell {
    fn execute(&self) -> String {
        let mut command = Command::new("/bin/zsh");
        command.arg("-c").arg(&self.command);
        
        match command.output() {
            Ok(out) => {
                json!({"output": String::from_utf8_lossy(&out.stdout)}).to_string()
            }
            Err(e) => {
                json!({"error": e.to_string()}).to_string()
            }
        }
    }
}

const CODING_AGENT_SYSTEM: &str = "\
You are a coding agent working in the user's terminal. Answer concisely.

Tools:
- shell: your only way to read, run, or change anything on this machine. Use it for facts about \
the working directory, repo, or installed tools instead of guessing, and batch the steps you \
already know into one call.
- web_search: the only way you learn anything after your knowledge cutoff. Use it for \
current or version-specific facts and anything you are unsure of; skip it for stable knowledge \
and for anything the local files already answer. Searches are billed, so spend one precise \
query rather than several narrow ones.

Ground rules:
- Call a tool when it can answer the question; do not narrate that you are about to.
- Search results come back inside the same reply as a normal answer; the user never needs to \
paste pages for you.
- When an answer rests on a search result, name the URL it came from.
- If a tool errors or returns nothing useful, say so rather than inventing an answer.
- State uncertainty instead of asserting anything you have not verified.";

/// Collapse whitespace and cap length so tool arguments stay one readable line.
fn elide(s: &str, max: usize) -> String {
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max { flat } else { format!("{}…", flat.chars().take(max).collect::<String>()) }
}

struct AgentFactory;
impl AgentFactory {
    fn new_agent_with_system(system_prompt: &str) -> Result<Agent, Box<dyn std::error::Error>> {
        let client = OpenRouterClient::builder()
            .api_key(std::env::var("OPENROUTER_API_KEY")?)
            .build()?;
        Ok(Agent{context: vec![
            Message::new(Role::System, system_prompt)
        ], client})
    }
    fn new_coding_agent() -> Result<Agent, Box<dyn std::error::Error>> {
        AgentFactory::new_agent_with_system(CODING_AGENT_SYSTEM)
    }
}

struct ToolDelta {
    name: String,
    input: String,
    output: String,
}

struct AgentDelta {
    message: Option<String>,
    tool: Option<ToolDelta>,
}

struct Agent {
    context: Vec<Message>,
    client: OpenRouterClient
}
impl Agent {
    fn dispatch(&self, call: &ToolCall) -> String {
        if call.is_tool::<Shell>() {
            match call.parse_params::<Shell>() {
                Ok(p) => {
                    p.execute()
                },
                Err(e) => json!({"error": e.to_string()}).to_string(), // model sees it
            }
        } else { json!({"error": "unknown_tool"}).to_string() }
    }

    async fn start_turn(&mut self, message: Message) -> UnboundedReceiver<AgentDelta> {
        let (tx, rx) = unbounded_channel();

        self.push_to_server(message, tx).await;
        
        rx
    }
    
    /// Send the current context stack to the API
    async fn commit(&mut self) -> Result<CompletionsResponse, Box<dyn std::error::Error>> {
        let request = ChatCompletionRequest::builder()
            .model(std::env::var("OPENROUTER_MODEL").unwrap())
            .messages(
                self.context.clone()
            )
            .typed_tool::<Shell>()
            .server_tool(ServerTool::web_search_with_parameters(json!({
                "engine": "auto",
                "max_results": 5,
                "max_uses": 3,
                "max_total_results": 20
            })))
            .tool_choice_auto()
            .build()?;

        let response = self.client.chat().create(&request).await?;
        return Ok(response);
    }

    /// Push a user message, then run the agent loop until the model stops calling tools
    async fn push_to_server(&mut self, message: Message, tx: UnboundedSender<AgentDelta>) -> Result<(), Box<dyn std::error::Error>> {
        self.context.push(message);

        const MAX_TURNS: usize = 50;
        for _ in 0..MAX_TURNS {
            let response = self.commit().await?;
            let choice = response.choices.first().ok_or("no choices in response")?;
            let message = choice.message().ok_or("choice has no message")?;

            // the assistant turn (including its tool_calls) must be in context before the tool results
            self.context.push(Message::try_from(message).unwrap());

            // web_search runs server-side and never appears in `tool_calls`, so report it from the
            // rehydration records instead; providers that search natively only fill in usage.
            let mut announced = false;
            for d in message.reasoning_details.iter().flatten() {
                if d.block_type == "reasoning.server_tool_call" {
                    let detail = d.arguments.as_deref()
                        .and_then(|a| serde_json::from_str::<serde_json::Value>(a).ok())
                        .and_then(|v| v.get("query").and_then(|q| q.as_str()).map(str::to_owned))
                        .unwrap_or_else(|| d.arguments.clone().unwrap_or_default());
                    println!("[Using {}: {}]",
                        d.tool_name.as_deref().unwrap_or("server tool"), elide(&detail, 80));
                    announced = true;
                }
            }
            if !announced {
                if let Some(n) = response.usage.as_ref()
                    .and_then(|u| u.server_tool_use_details.as_ref())
                    .and_then(|d| d.web_search_requests)
                    .filter(|n| *n > 0)
                {   
                    // tx.send(AgentDelta {content: format!("[Using web search: {} request(s)]", n).to_owned()});
                }
            }

            if let Some(c) = &message.content {
                tx.send(AgentDelta {message: Some(format!("{}", c).to_owned()), tool: None});
            }

            let calls = match choice.tool_calls() {
                Some(calls) if !calls.is_empty() => calls,
                _ => return Ok(()), // response was plaintext, end the tool loop and return control to the user
            };

            // dispatch every tool call before the next commit
            for c in calls {
                let out = self.dispatch(c);

                let tool_delta = ToolDelta {
                    name: c.name().to_owned(),
                    input: c.arguments_json().to_owned(),
                    output: out.clone(),
                };

                tx.send(AgentDelta {message: None, tool: Some(tool_delta)});
                
                self.context.push(Message::tool_response(c.id(), out));
            }
            // all above calls and responses will now be committed, so the agent can decide whether to 
            // make more calls
        }
        Err("agent exceeded MAX_TURNS without a final answer".into())
    }
}


#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenv().ok();

    let mut agent = AgentFactory::new_coding_agent()?;

    loop {
        let user_input: String = input!();
        if user_input == "" { continue; } 

        let mut rx = agent.start_turn(Message::new(Role::User, user_input)).await;

        while let Some(d) = rx.recv().await {
            if let Some(m) = d.message {
                println!("{}", m)
            }

            if let Some(t) = d.tool {
                println!("Tool use: {}", t.name);
                println!("Tool use: {}", t.input);
                println!("Tool use: {}", t.output);
            }
        }
    }
}