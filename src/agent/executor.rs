use crate::types::{AgentTool, AgentToolCall, BoxFuture, ToolExecutor};
use serde_json::json;
use std::sync::Arc;

pub(super) struct SimpleToolExecutor;
impl ToolExecutor for SimpleToolExecutor {
    /// Delegate a tool call to the corresponding tool and return the Future yielded by its execution. 
    /// Some upstream function receives and unwraps this future, unwrapping/receipt of the result
    /// does not exist here.
    fn execute<'a>(&'a self, tool_call: &'a AgentToolCall, tools: &'a Vec<Arc<dyn AgentTool>>) ->  BoxFuture<'a, String> {
        for i in 0..tools.len() {
            let tool = &tools[i].as_ref();
            if tool.name() == tool_call.function.name {
                // todo: we need to have some logic that vets the tool call
                // before it is executed, likely a hybrid between decision models
                // and human intervention, based on some policy.
                return tool.execute(&tool_call.function.arguments);
            }
        }
        return Box::pin(async move {
            json!({"error":"unknown_tool"}).to_string()
        })  
    }
}
