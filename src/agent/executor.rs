use crate::types::{AgentDelta, AgentTool, AgentToolCall, BoxFuture, ToolExecutor};
use serde_json::json;
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot};

/// A tool executor that handles calls sequentially
pub struct SimpleToolExecutor;
impl ToolExecutor for SimpleToolExecutor {
    /// Delegate a tool call to the corresponding tool and return the Future yielded by its execution.
    /// Some upstream function receives and unwraps this future, unwrapping/receipt of the result
    /// does not exist here.
    fn execute<'a>(
        &'a mut self,
        tool_call: &'a AgentToolCall,
        tools: &'a [Arc<dyn AgentTool>],
        tx: mpsc::UnboundedSender<AgentDelta>,
    ) -> BoxFuture<'a, String> {
        Box::pin(async move {
            let Some(tool) = tools.iter().find(|t| t.name() == tool_call.function.name) else {
                return json!({"error": "unknown_tool"}).to_string();
            };

            // ask for a single message back over a channel
            let (reply, answer) = oneshot::channel();
            let _ = tx.send(AgentDelta::ToolRequest {
                id: tool_call.id.clone(),
                name: tool_call.function.name.clone(),
                description: String::from("to be implemented"),
                input: tool_call.function.arguments.clone(),
                reply,
            });

            // pauses here until the user answers; default to false if something 
            // fails
            if !answer.await.unwrap_or(false) {
                return json!({"error": "denied_by_user"}).to_string();
            }
            tool.execute(&tool_call.function.arguments).await
        })
    }
}
