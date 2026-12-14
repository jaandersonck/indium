use openrouter_rs::{
    OpenRouterClient,
    api::chat::{ChatCompletionRequest, Message},
    types::Role,
};
use dotenv::dotenv;
use openrouter_rs::types::{ToolCall, TypedTool};
use prompted::input;
use schemars::_private::serde_json::json;
use serde::{Deserialize, Serialize};
use schemars::JsonSchema;
use std::process::Command;

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct Shell {
    command: String
}
impl TypedTool for Shell {
    fn name() -> &'static str {
        "shell"
    }
    fn description() -> &'static str {
        "Run a shell command on the system's native shell, in a seperate process."
    }
}

fn dispatch(call: &ToolCall) -> String {
    if call.is_tool::<Shell>() {
        match call.parse_params::<Shell>() {
            Ok(p) => {
                let mut command = Command::new("/bin/zsh");
                command.arg("-c").arg(&p.command);
                
                println!("{:?}", &p);
                match command.output() {
                    Ok(out) => {
                        json!({"output": String::from_utf8_lossy(&out.stdout)}).to_string()
                    }
                    Err(e) => {
                        json!({"error": e.to_string()}).to_string()
                    }
                }
            },
            Err(e) => json!({"error": e.to_string()}).to_string(), // model sees it
        }
    } else { json!({"error": "unknown_tool"}).to_string() }
}


struct Agent {
    context: Vec<Message>,
    client: OpenRouterClient
}
impl Agent {
    fn new() -> Result<Agent, Box<dyn std::error::Error>> {
        let client = OpenRouterClient::builder()
            .api_key(std::env::var("OPENROUTER_API_KEY")?)
            .build()?;
        Ok(Agent{context: vec![
            Message::new(Role::System, "You are a simple coding agent without access to the internet. 
                You're provided with a shell tool to execute commands, but your method of correspondence
                with the user is via messages.
                When you don't know the answer to something, say so. 
                Do not try to fake responses to questions you cannot reputably find the answer to.")
        ], client})
    }

    fn add_context(&mut self, role: Role, message: &str) {
        self.context.push(Message::new(role, message));
    }
    fn delta_context(&mut self, role: Role, message: &str) -> Vec<Message> {
        self.add_context(role, message);
        self.context.clone()
    }

    async fn push_context(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let request = ChatCompletionRequest::builder()
            .model(std::env::var("OPENROUTER_MODEL").unwrap_or_else(|_| "openai/gpt-4o-mini".into()))
            .messages(
                self.context.clone()
            )
            .typed_tool::<Shell>()
            .tool_choice_auto()
            .build()?;

        let response = self.client.chat().create(&request).await?;
        let choice = response.choices.first().unwrap();
        
        match choice.content() {
            Some(c) => {
                self.context.push(Message::new(Role::Assistant, choice.content().unwrap()));
                println!("{}", c);
            },
            None => {
                println!("no response")
            }    
        }
        
        if choice.tool_calls().is_some() {
            for c in choice.tool_calls().unwrap() {
                self.context.push(Message::tool_response(c.id(), dispatch(c)));
            }
        }

        Ok(())
    }
}


#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenv().ok();

    let mut agent = Agent::new()?;

    loop {
        let test: String = input!();
        agent.context.push(Message::new(Role::User, test));
        agent.push_context().await;
        // workaround push tool calls 
        agent.push_context().await;
    }

    Ok(())
}