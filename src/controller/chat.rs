use crate::{agent::ChatAgent, types::AgentDelta};
use std::collections::VecDeque;
use tokio::sync::{mpsc::{self, UnboundedReceiver, UnboundedSender}, oneshot};

pub struct StatePublisher {
    state: ChatState,
    tx: UnboundedSender<ChatState>,
}
impl StatePublisher {
    /// Add an artifact to the state, first collapsing the last streamed message if it is finished.
    fn push(&mut self, artifact: ChatArtifact) {
        self.collapse_partials();
        self.state.artifacts.push(artifact);
    }

    /// If the last artifact is a `Finish`, replace it and the `PartialMessage`s
    /// directly before it with one `Message`.
    fn collapse_partials(&mut self) {
        let artifacts = &mut self.state.artifacts;
        if artifacts.pop_if(|a| matches!(a, ChatArtifact::Finish)).is_none() { return; }

        let start = artifacts.iter()
            .rposition(|a| !matches!(a, ChatArtifact::PartialMessage { .. }))
            .map_or(0, |i| i + 1);
        let contents: String = artifacts.drain(start..)
            .filter_map(|a| match a {
                ChatArtifact::PartialMessage { contents } => Some(contents),
                _ => None,
            })
            .collect();

        // a response with only tool calls finishes without any text
        if !contents.is_empty() {
            artifacts.push(ChatArtifact::Message { author: String::from("indium"), contents });
        }
    }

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

    /// Shortcut to store a user's message in important places: in state, and in context
    fn push_user(&mut self, contents: String) {
        self.agent.push_user(contents.clone());
        self.publisher.push(ChatArtifact::Message { author: String::from("you"), contents })
    }
    
    /// Start listening for events.
    pub async fn listen(&mut self) {
        // messages that arrive mid-turn wait here until the turn is over
        let mut queued: VecDeque<ChatCommand> = VecDeque::new();

        // Unload queued commands
        while let Some(command) = match queued.pop_front() {
            Some(command) => Some(command),
            None => self.event_rx.recv().await,
        } {
            match command {
                ChatCommand::Message(contents) => {
                    // immediately push the user message to state, and to context
                    self.push_user(contents);

                    let (tx, mut rx) = mpsc::unbounded_channel::<AgentDelta>();

                    // borrow each field separately, so the agent and the handler can run side by side
                    let Self { agent, event_rx, publisher } = self;

                    // Handle AgentDelta responses
                    let handler = async {
                        // todo: organize this,
                        
                        // the tool call waiting for an answer, and where to send that answer
                        let mut pending: Option<(String, oneshot::Sender<bool>)> = None;
                        publisher.send_state().await;
                        loop {
                            tokio::select! {
                                delta = rx.recv() => {
                                    let Some(delta) = delta else { break }; 
                                    let artifact = match delta {
                                        // Non streaming artifacts
                                        AgentDelta::Message { contents } => ChatArtifact::Message { author: String::from("indium"), contents },
                                        AgentDelta::ToolUse { name, input, output } => ChatArtifact::ToolUse { name, input, output },
                                        AgentDelta::ToolRequest { id, name, description, input, reply } => {
                                            // Tool approval has been requested, mark this in the state
                                            publisher.state.pending_approval = Some(id.clone());
                                            pending = Some((id.clone(), reply));
                                            ChatArtifact::ToolRequest { id, name, description, input }
                                        },
                                        // Streaming artifacts
                                        AgentDelta::PartialMessage { contents } => ChatArtifact::PartialMessage { contents },
                                        AgentDelta::Finish => ChatArtifact::Finish,
                                    };
                                    publisher.push(artifact);
                                    publisher.send_state().await;
                                }
                                Some(command) = event_rx.recv() => match command {
                                    ChatCommand::ToolApproval { call_id, approved } => {
                                        // if the approval corresponds to the pending call, process it
                                        if let Some((_, reply)) = pending.take_if(|(id, _)| *id == call_id) {
                                            let _ = reply.send(approved);
                                            publisher.state.pending_approval = None;
                                            publisher.send_state().await;
                                        }
                                    }
                                    message => queued.push_back(message),
                                }
                            }
                        }
                    };

                    if let Err(e) = tokio::join!(agent.agent_loop_streamed(tx), handler).0 {
                        println!("Failed to spawn agent loop and response handler {}", e)
                    }
                },
                // No turn is running, there is no tool to approve
                ChatCommand::ToolApproval { .. } => {}
            }
        }
    }
}

/// Something the view asks the controller to do
pub enum ChatCommand {
    /// A message typed by the user.
    Message(String),
    /// The user's answer to a `ChatArtifact::ToolRequest`.
    ToolApproval { call_id: String, approved: bool },
}

#[derive(Clone)]
pub struct ChatState {
    pub artifacts: Vec<ChatArtifact>,
    /// Id of the tool call waiting for the user's answer, if there is one.
    pub pending_approval: Option<String>,
}
impl ChatState {
    pub fn new() -> Self {
        Self { artifacts: vec![], pending_approval: None }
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
    /// A piece of a message that is still being streamed.
    PartialMessage { contents: String },
    /// Marks the end of the `PartialMessage`s before it.
    Finish,
    ToolUse { name: String, input: String, output: String, },
    ToolRequest { id: String, name: String, description: String, input: String }
}
