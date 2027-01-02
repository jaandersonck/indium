use dotenv::dotenv;
use indium::{
    tool::{ExaSearch, Shell},
    adapter::or::OpenRouterAgentDataAccess,
    agent::{ChatAgent, HMToolGatewayStore, SimpleToolGateway, ChatAgentConfig},
    controller::ChatController,
    config::{manager::ConfigManager, yaml::YamlRuntime},
    view::sterm::SimpleTerminalChatView,
};
use std::sync::Arc;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenv().ok();

    // very rough skeleton structure of what importing configs will look like
    let root_config_runtime = YamlRuntime::new(dirs::home_dir().unwrap().join(".indium"));
    // todo fix later
    root_config_runtime.autopopulate();
    let root_tree = root_config_runtime.read().unwrap();
    
    let mut config_manager = ConfigManager::new();
    config_manager.layer(root_tree);
    // examples of other layers in order of importance based on .layer implementation
    // ie latest layer will override previous, where it has been implemented
    // config_manager.layer(project_tree);
    // config_manager.layer(cli_flag_tree)
    // config_manager.layer(env_tree)
    
    let executor = SimpleToolGateway::new(Box::new(HMToolGatewayStore::new()));
    let mut chat_agent = ChatAgent::new(
        Box::new(
            OpenRouterAgentDataAccess::new(
                std::env::var("OPENROUTER_API_KEY").unwrap(),
                std::env::var("OPENROUTER_MODEL").unwrap().as_str(),
            )
            .unwrap(),
        ),
        Box::new(executor),
        Some(config_manager.get::<ChatAgentConfig>().unwrap()),
    );
    chat_agent.add_tool(Arc::new(Shell));
    chat_agent.add_tool(Arc::new(ExaSearch::new(
        std::env::var("EXA_API_KEY").unwrap(),
    )));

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
