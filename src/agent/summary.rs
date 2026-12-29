use crate::types::{AgentDataAccess, AgentMessage, Role};

pub const SUMMARY: &str = "You are a summary agent. Given an input, provide a summary of the operation in 5-8 words. The output should contain this summary only.";

/// Disposable one turn text manipulation
pub struct EphemeralAgent {
    data_access: Box<dyn AgentDataAccess>,
    context: Vec<AgentMessage>
}
impl EphemeralAgent {
    /// Initialize a new agent with a preset system prompt.
    pub fn new(data_access: Box<dyn AgentDataAccess>, system: &str) -> Self {
        Self {
            data_access,
            context: vec![
                AgentMessage::new(Role::System, system.to_string()),
            ]
        }
    }

    /// Send an ephemeral message and wait for the text of the response. 
    /// Agent context is not modified.
    pub async fn execute(&mut self, message: String) -> String {
        let mut ctx = self.context.clone();
        ctx.push(AgentMessage::new(Role::User, message));
        
        let response = self.data_access.commit(ctx).unwrap().recv().await.unwrap();
        response.message.content.unwrap()
    }
}
