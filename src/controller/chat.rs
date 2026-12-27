use crate::{agent::ChatAgent, types::AgentDelta};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

/// Implemented by anything that wants to be told when the chat state changes.
/// Lives with the controller so that views depend on it, and never the reverse.
pub trait ChatActionListener {
    fn update_view(&self, state: ChatState) -> Result<(), std::io::Error>;
}

/// Object responsible for trasmission and storage of state
pub struct StatePublisher {
    state: ChatState,
    tx: UnboundedSender<ChatState>,
}
impl StatePublisher {
    async fn send_state(&mut self) {
        if let Err(e) = self.tx.send(self.state.clone()) {
            println!("Issue transmitting state {}", e)
        }
    }
}
pub struct ChatController {
    agent: ChatAgent,
    publisher: StatePublisher,
    event_rx: UnboundedReceiver<ChatCommand>,
}
impl ChatController {
    /// Creates the controller along with the channel ends a view needs to talk to it:
    /// a sender for events going in, and a receiver for state coming out.
    pub fn new(agent: ChatAgent) -> (Self, UnboundedSender<ChatCommand>, UnboundedReceiver<ChatState>) {
        let (event_tx, event_rx) = mpsc::unbounded_channel();
        let (state_tx, state_rx) = mpsc::unbounded_channel();
        let publisher = StatePublisher {
            tx: state_tx,
            state: ChatState::new()
        };
        let controller = Self {
            agent,
            event_rx,
            publisher
        };
        (controller, event_tx, state_rx)
    }

    /// Shortcut to store a user's message in important places:
    /// in state, and in context.
    fn push_user(&mut self, contents: String) {
        self.agent.push_user(contents.clone());
        self.publisher.state.artifacts.push(ChatArtifact::Message { author: String::from("you"), contents },)
    }
    
    /// Start listening for Events on `self.event_rx`
    pub async fn listen(&mut self) {
        while let Some(command) = self.event_rx.recv().await {
            match command {
                ChatCommand::Message(contents) => {
                    // immediately push the user message to state, and to context
                    self.push_user(contents);

                    // todo: extract into relevant helpers if we evaluate that this is needed
                    let (tx, mut rx) = mpsc::unbounded_channel::<AgentDelta>();

                    let Self { agent: _, event_rx: _, publisher } = self;

                    // publisher is moved until this task is done
                    let handler = async {
                        publisher.send_state().await;
                        while let Some(delta) = rx.recv().await {
                            let artifact = match delta {
                                AgentDelta::Message { contents } => ChatArtifact::Message { author: String::from("indium"), contents },
                                AgentDelta::ToolUse { name, input, output } => ChatArtifact::ToolUse { name, input, output },
                            };
                            publisher.state.artifacts.push(artifact);
                            publisher.send_state().await;
                        }
                    };

                    // self is available here, since we didn't pass the whole thing into the async routine up there
                    if let Err(e) = tokio::join!(self.agent.agent_loop(tx), handler).0 {
                        println!("Failed to spawn agent loop and response handler {}", e)
                    }
                },
                _ => {
                    todo!("not implemented")
                }
            }
        }
    }
}

/// Something the view asks the controller to do.
pub enum ChatCommand {
    /// A message typed by the user.
    Message(String),
    // todo
    ToolApproval { call_id: String, approved: bool },
}

#[derive(Clone)]
pub struct ChatState {
    pub artifacts: Vec<ChatArtifact>,
}
impl ChatState {
    pub fn new() -> Self {
        Self { artifacts: vec![] }
    }
    pub fn get_artifacts(&self) -> &Vec<ChatArtifact> {
        &self.artifacts
    }
}
impl Default for ChatState {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone)]
pub enum ChatArtifact {
    Message { author: String, contents: String },
    ToolUse { name: String, input: String, output: String, }
}
