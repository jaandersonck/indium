use indium::agent::{ChatAgent, SimpleToolGateway, HMToolGatewayStore};
use indium::view::sterm::SimpleTerminalChatView;
use indium::controller::{ChatController};
use indium::adapter::or::OpenRouterAgentDataAccess;
use std::sync::Arc;
use indium::tool::{ExaSearch, Shell};
use dotenv::dotenv;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenv().ok();

    let executor = SimpleToolGateway::new(Box::new(HMToolGatewayStore::new()));
    let mut chat_agent = ChatAgent::new(
        Box::new(
            OpenRouterAgentDataAccess::new(
                std::env::var("OPENROUTER_API_KEY").unwrap(), 
                std::env::var("OPENROUTER_MODEL").unwrap().as_str()
            ).unwrap()
        ),
        Box::new(executor),
        None
    );
    chat_agent.add_tool(Arc::new(Shell));
    chat_agent.add_tool(Arc::new(ExaSearch::new(std::env::var("EXA_API_KEY").unwrap())));


    let (mut chat_controller, event_tx, state_rx) = ChatController::new(chat_agent);
    let (mut chat_view, line_tx) = SimpleTerminalChatView::new(event_tx, state_rx);

    // input blocks while waiting for the user, so it gets its own thread
    // run is an associated method, so we don't have to worry about transferring
    // ownership of self. note that this is why we need to communicate with
    // the rest of the view using the line channel.
    std::thread::spawn(move || SimpleTerminalChatView::run(line_tx));

    // the view stops when input is closed (Ctrl-D), which ends the program
    tokio::select! {
        _ = chat_controller.listen() => {}
        _ = chat_view.listen() => {}
    }

    Ok(())
}
