use crate::controller::{
    ChatArtifact, ChatCommand, ChatState,
};
use crossterm::{
    execute,
    terminal::{Clear, ClearType},
    cursor::MoveTo,
    style::{Stylize}
};
use std::io::{Write, stdin, stdout};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

/// SimpleTerminalChatView displays a chat thread
/// line-by-line with coloured text.
pub struct SimpleTerminalChatView {
    /// Sender for events (other end held by controller)
    event_tx: UnboundedSender<ChatCommand>,
    /// Receiver for state (other end held by controller)
    state_rx: UnboundedReceiver<ChatState>,
    /// Receiver for lines (other end held by `run`)
    line_rx: UnboundedReceiver<String>,
    /// The most recent received state
    state: ChatState,
}
impl SimpleTerminalChatView {
    /// Creates the view, and the sender for input lines
    pub fn new(event_tx: UnboundedSender<ChatCommand>, state_rx: UnboundedReceiver<ChatState>) -> (Self, UnboundedSender<String>) {
        let (line_tx, line_rx) = unbounded_channel();
        (Self { event_tx, state_rx, line_rx, state: ChatState::new() }, line_tx)
    }

    /// Redraw when the state changes and turn line input into commands
    pub async fn listen(&mut self) {
        loop {
            tokio::select! {
                state = self.state_rx.recv() => {
                    let Some(state) = state else { return };
                    self.state = state;
                    self.draw();
                }
                line = self.line_rx.recv() => {
                    let Some(line) = line else { return };
                    self.handle_line(line.trim());
                }
            }
        }
    }

    /// A line answers the pending approval if there is one; otherwise it is a message.
    fn handle_line(&mut self, line: &str) {
        let command = match self.state.pending_approval.take() {
            Some(call_id) => match line.to_lowercase().as_str() {
                "yes" | "y" => ChatCommand::ToolApproval { call_id, approved: true },
                "no" | "n" => ChatCommand::ToolApproval { call_id, approved: false },
                _ => {
                    // not an answer: keep waiting for one
                    self.state.pending_approval = Some(call_id);
                    println!("please answer yes or no");
                    return;
                }
            },
            None if line.is_empty() => return,
            None => ChatCommand::Message(line.to_string()),
        };
        if let Err(e) = self.event_tx.send(command) {
            println!("Failed to transmit event: {e}");
        }
    }

    /// Render the current state
    fn draw(&self) {
        let _ = execute!(stdout(), Clear(ClearType::All), MoveTo(0, 0));
        let mut streaming = false; // whether we're partway through a streamed message
        for artifact in self.state.get_artifacts() {
            match artifact {
                ChatArtifact::PartialMessage { contents } => {
                    if !streaming { print!("{}: ", "indium".cyan()); }
                    streaming = true;
                    print!("{contents}");
                }
                ChatArtifact::Finish => println!(),
                ChatArtifact::Message { author, contents } => println!("{}: {}", author.as_str().cyan(), contents),
                ChatArtifact::ToolUse { name, input, .. } => println!("{} {} {}", "Tool use:".yellow(), name, input),
                ChatArtifact::ToolRequest { id, name, input, .. } => {
                    // once answered, the call shows up as a ToolUse instead
                    if self.state.pending_approval.as_ref() == Some(id) {
                        println!("{} {} {}\napprove this tool use? (yes/no)", "Tool request:".yellow(), name, input);
                    }
                }
            }
        }
        // stdout holds back unfinished lines, which is what partial messages are
        let _ = stdout().flush();
    }

    /// Read lines from the user and communicate them to `listen` through a channel.
    /// Blocks its thread, so it should be given one of its own.
    pub fn run(line_tx: UnboundedSender<String>) {
        for line in stdin().lines() {
            let Ok(line) = line else { return };
            if line_tx.send(line).is_err() { return; }
        }
    }
}
