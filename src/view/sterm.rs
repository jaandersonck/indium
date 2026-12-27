use crate::controller::{
    ChatArtifact, ChatCommand, ChatState,
};
use crossterm::{
    execute,
    terminal::{Clear, ClearType},
    cursor::MoveTo,
    style::{Stylize}
};
use std::io::stdout;
use prompted::input;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

/// SimpleTerminalChatView displays a chat thread with not 
/// much more than `println!()` and some colours. It is primarily 
/// to demonstrate the functionality of the View/Controller 
/// interaction.
/// 
/// Data transport is uni-directional, and explicit. events go one direction, 
/// state comes the other.
pub struct SimpleTerminalChatView {
    state_rx: UnboundedReceiver<ChatState>,
}
impl SimpleTerminalChatView {
    pub fn new(state_rx: UnboundedReceiver<ChatState>) -> Self {
        Self { state_rx }
    }

    /// Listen for changes in state from `state_rx`; the view render
    /// loop.
    pub async fn listen(&mut self) {
        while let Some(state) = self.state_rx.recv().await {
            let _ = execute!(stdout(), Clear(ClearType::All), MoveTo(0, 0));
            for artifact in state.get_artifacts() {
                match artifact {
                    ChatArtifact::Message { author, contents } => println!("{}: {}", author.as_str().cyan(), contents),
                    ChatArtifact::ToolUse { name, input, .. } => println!("{} {} {}", "Tool use:".yellow(), name, input),
                }
            }
        }
    }

    /// Run the user input loop. Blocks its thread, so give it one of its own.
    /// Takes no `self`, so it can run while `listen` holds the view.
    pub fn run(event_tx: UnboundedSender<ChatCommand>) {
        loop {
            let user_input: String = input!();
            if user_input.is_empty() { continue; } 

            let event = ChatCommand::Message(user_input);
            if let Err(e) = event_tx.send(event) {
                println!("Failed to transmit event: {e}");
                return; // the controller is gone, so nothing can receive input any more
            };
        }
    }
}