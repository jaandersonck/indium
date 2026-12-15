use openrouter_rs::{
    OpenRouterClient, api::chat::{ChatCompletionRequest, Message}, types::{CompletionsResponse, Role},
};
use dotenv::dotenv;
use openrouter_rs::types::{ToolCall, TypedTool};
use prompted::input;
use serde::{Deserialize, Serialize};
use schemars::JsonSchema;
use std::process::Command;
use serde_json::json;

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct Shell {
    command: String
}
impl TypedTool for Shell {
    fn name() -> &'static str {
        "shell"
    }
    fn description() -> &'static str {
        "Run a shell command on the system's native shell, in a seperate process. 
        The user has access to the outputs from this tool, but for auditing, 
        and doesn't expect to check the outputs most of the time. This means
        that you should assume that the user doesn't see the outputs, so you should
        be more verbose in your responses to tool outputs, where neccessary.
        "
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

const CODING_AGENT_SYSTEM: &str = "
    You are a coding agent. 
    You communicate with the user through messages. The user is in a terminal environment.
    Do not claim to be capable of more than your tools provide. 
    You do not have access to the internet and thus have a knowledge cutoff, do not claim to know the truth when you're unsure.
    Answer concisely. 
";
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

    /// Send the current context stack to the API
    async fn commit(&mut self) -> Result<CompletionsResponse, Box<dyn std::error::Error>> {
        let request = ChatCompletionRequest::builder()
            .model(std::env::var("OPENROUTER_MODEL").unwrap())
            .messages(
                self.context.clone()
            )
            .typed_tool::<Shell>()
            .tool_choice_auto()
            .build()?;

        let response = self.client.chat().create(&request).await?;
        return Ok(response);
    }

    /// Push a user message, then run the agent loop until the model stops calling tools
    async fn push_to_server(&mut self, message: Message) -> Result<(), Box<dyn std::error::Error>> {
        self.context.push(message);

        const MAX_TURNS: usize = 50;
        for _ in 0..MAX_TURNS {
            let response = self.commit().await?;
            let choice = response.choices.first().ok_or("no choices in response")?;
            let message = choice.message().ok_or("choice has no message")?;

            // the assistant turn (including its tool_calls) must be in context before the tool results
            self.context.push(Message::try_from(message).unwrap());
            if let Some(c) = &message.content {
                println!("{}", c);
            }

            let calls = match choice.tool_calls() {
                Some(calls) if !calls.is_empty() => calls,
                _ => return Ok(()), // response was plaintext, end the tool loop and return control to the user
            };

            // dispatch every tool call before the next commit
            for c in calls {
                println!("[Using {}]", c.name());
                let out = self.dispatch(c);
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
        
        agent.push_to_server(Message::new(Role::User, user_input)).await?;
    }
}