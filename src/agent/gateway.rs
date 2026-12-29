// Planned tool calling structure
// ToolCall -> Gateway -> Executor -> Tool      (low risk)
// ToolCall -> Gateway -> Executor ->           (manual approval required)
//              View <- Controller <- 
//                                 -> Tool
use crate::types::{AgentTool, AgentToolCall, ToolExecutor, AgentDelta, BoxFuture, ToolPolicy};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::oneshot;
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;

pub trait ToolGatewayStore: Send + Sync {
    fn get(&self, id: String) -> bool;
    fn set(&mut self, id: String, approval: bool);
}
pub struct HMToolGatewayStore {
    map: HashMap<String, bool>
}
impl HMToolGatewayStore {
    pub fn new() -> Self {
        Self {
            map: HashMap::new()
        }
    }
}
impl Default for HMToolGatewayStore {
    fn default() -> Self {
        HMToolGatewayStore::new()
    }
}
impl ToolGatewayStore for HMToolGatewayStore {
    fn get(&self, id: String) -> bool {
        if let Some(a) = self.map.get(&id) {
            a.to_owned()
        } else { false }
    }
    fn set(&mut self, id: String, approval: bool) {
        self.map.insert(id, approval);
    }
}

pub struct SimpleToolGateway {
    store: Box<dyn ToolGatewayStore>,
}
impl SimpleToolGateway {
    pub fn new(store: Box<dyn ToolGatewayStore>) -> Self {
        Self {store}
    }
}
impl ToolExecutor for SimpleToolGateway {
    /// Delegate a tool call to the corresponding tool and return the Future yielded by its execution.
    /// Some upstream function receives and unwraps this future, unwrapping/receipt of the result
    /// does not exist here.
    fn execute<'a>(
        &'a mut self,
        tool_call: &'a AgentToolCall,
        tools: &'a [Arc<dyn AgentTool>],
        tx: UnboundedSender<AgentDelta>,
    ) -> BoxFuture<'a, String> {
        Box::pin(async move {
            let Some(tool) = tools.iter().find(|t| t.name() == tool_call.function.name) else {
                return json!({"error": "unknown_tool"}).to_string();
            };

            let policy: ToolPolicy = if let Some(p) = tool.get_policy(tool_call) { p } else { 
                ToolPolicy::new(tool.name().to_string(), String::from("root"), None)
            };

            let allowed = self.store.get(policy.policy_string());

            // We treat disallowed as forgiveable; there is no such thing
            // as a permanently disallowed tool call right now.

            if !allowed {
                // Send a tool request back to the consumer, with the sender 
                // for a single-use channel where we can get the the response.
                let (reply, answer) = oneshot::channel();
                let _ = tx.send(AgentDelta::ToolRequest {
                    id: tool_call.id.clone(),
                    name: tool_call.function.name.clone(),
                    description: String::from("to be implemented"),
                    input: tool_call.function.arguments.clone(),
                    reply,
                });
    
                // Wait for the user to answer
                if !answer.await.unwrap_or(false) {
                    return json!({"error": "denied_by_user"}).to_string();
                }

                // set this tool use as approved for next time
                self.store.set(policy.policy_string(), true);
            } 
            
            tool.execute(&tool_call.function.arguments).await
        })
    }
}
