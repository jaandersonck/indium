use indium::agent::ChatAgent;
use indium::view::sterm::SimpleTerminalChatView;
use indium::controller::{ChatArtifact, ChatController, ChatState};
use indium::or::OpenRouterAgentDataAccess;
use tokio::sync::mpsc;
use std::sync::Arc;
use indium::tools::{ExaSearch, Shell};
use dotenv::dotenv;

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


    let (mut chat_controller, event_tx, state_rx) = ChatController::new(chat_agent);
    let mut chat_view = SimpleTerminalChatView::new(state_rx);

    // input blocks while waiting for the user, so it gets its own thread
    std::thread::spawn(move || SimpleTerminalChatView::run(event_tx));

    tokio::join!(chat_controller.listen(), chat_view.listen());

    Ok(())
}
