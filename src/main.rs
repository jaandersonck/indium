use dotenv::dotenv;
use prompted::input;
use tokio::sync::mpsc::{unbounded_channel};
use std::sync::Arc;
use indium::indium::{ChatAgent, SummaryAgent};
use indium::types::AgentDelta;
use indium::tools::{ExaSearch, Shell};
use indium::or::OpenRouterAgentDataAccess;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenv().ok();

    let mut chat_agent = ChatAgent::new(
        Box::new(
            OpenRouterAgentDataAccess::new(
                std::env::var("OPENROUTER_API_KEY").unwrap(), 
                "mistralai/mistral-5-nano").unwrap()
        )
    );
    chat_agent.add_tool(Arc::new(Shell));
    chat_agent.add_tool(Arc::new(ExaSearch::new(std::env::var("EXA_API_KEY").unwrap())));

    let mut s = SummaryAgent::new(Box::new(
        OpenRouterAgentDataAccess::new(
            std::env::var("OPENROUTER_API_KEY").unwrap(), 
            "mistralai/mistral-5-nano").unwrap())
    );

    // let mut args: Vec<String> = std::env::args().collect();
    // args.remove(0);

    
    loop {
        let user_input: String = input!();
        if user_input == "" { continue; } 

        let (tx, mut rx) = unbounded_channel::<AgentDelta>();
        chat_agent.push_user(user_input);

        let printer = async {
            // This rx is active until all senders go out of scope
            // in which case control is returned to the user
            while let Some(d) = rx.recv().await {
                if let Some(m) = d.message {
                    println!("{}", m)
                }

                if let Some(t) = d.tool {
                    println!("Tool use: {}", t.name);
                    // messy and blocking?? think this is blocking because of the await.
                    println!("{}", s.summary(format!("input: {} \n output: {}", t.input, t.output)).await);
                }
            }
        };

        // Run the agent loop and the printer concurrently
        tokio::join!(chat_agent.agent_loop(tx), printer);
    }
}