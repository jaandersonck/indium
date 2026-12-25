use crate::types::{AgentDataAccess, AgentMessage, Role};

/// Disposable one-turn text manipulation
pub struct SummaryAgent {
    data_access: Box<dyn AgentDataAccess>,
    context: Vec<AgentMessage>
}
impl SummaryAgent {
    pub fn new(data_access: Box<dyn AgentDataAccess>) -> Self {
        Self {
            data_access: data_access,
            context: vec![
                AgentMessage::new(Role::System, "You are a summary agent. Given an input, provide a summary of the given operation in 5-8 words. No other output ever."),
            ]
        }
    }

    pub async fn summary(&mut self, message: String) -> String {
        self.context.push(AgentMessage::new(Role::User, message));
        
        let response = self.data_access.commit(self.context.clone()).unwrap().recv().await.unwrap();
        response.message.content.unwrap()
    }
}
