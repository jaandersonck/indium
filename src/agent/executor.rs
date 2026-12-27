use crate::types::{AgentTool, AgentToolCall, BoxFuture, ToolExecutor};
use serde_json::json;
use std::sync::Arc;

pub(super) struct SimpleToolExecutor;
impl ToolExecutor for SimpleToolExecutor {
    /// Delegate a tool call to the corresponding tool and return the Future yielded by its execution. 
    /// Some upstream function receives and unwraps this future, unwrapping/receipt of the result
    /// does not exist here.
    fn execute<'a>(&'a self, tool_call: &'a AgentToolCall, tools: &'a Vec<Arc<dyn AgentTool>>) ->  BoxFuture<'a, String> {
        let tool = tools.iter().find(|t| {t.name() == tool_call.function.name});
        if let Some(tool) = tool {
            tool.execute(&tool_call.function.arguments)
        } else {
            Box::pin(async move {
                json!({"error":"unknown_tool"}).to_string()
            })  
        }        
    }
}
