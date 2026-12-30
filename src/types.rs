use serde::Serialize;
use std::pin::Pin;
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot};

/// A boxed future that cannot be moved in memory
/// We can specify this as the return type for non-async functions,
/// and then await their values further up in the control flow
/// in asynchronous functions.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Framework-agnostic error raised while translating or producing agent data.
#[derive(Debug, Clone)]
pub enum AgentError {
    /// The backend returned a response with no usable message (no choices, or a non-chat choice).
    EmptyResponse,
    /// The backend reported an error for this turn.
    Backend(String),
}
impl std::fmt::Display for AgentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AgentError::EmptyResponse => f.write_str("response contained no message"),
            AgentError::Backend(msg) => write!(f, "backend error: {msg}"),
        }
    }
}
impl std::error::Error for AgentError {}

// types below are subject to change
// Currently, the idea is to abstract llm interaction into a common interface that sits between
// the agent loop and the underlying sdk/api for inference. Heavy inspiration has been taken from
// the openrouter-rs types, and thus these types resemble strongly the openai completions api 
// form of responses. This may prove limiting, so we will eventually need to come up with a more
// general, all-encompassing format that takes into account all important information for a request.
// It's then the responsibility of platform specific adapters to translate into these types.
// This planning has yet to be completed.

/// One entry in the conversation context.
/// adapted from openrouter-rs `api::chat::Message`, keeping only what the agent loop needs
#[derive(Clone, Debug, Serialize)]
pub struct AgentMessage {
    pub role: Role,
    /// `None` is meaningful: assistant messages that only carry tool calls have null content.
    pub content: Option<String>,
    /// Tool name, for `Role::Tool` responses.
    pub name: Option<String>,
    /// Id of the call this message answers, for `Role::Tool` responses.
    pub tool_call_id: Option<String>,
    /// Tool calls requested by an assistant message; empty otherwise.
    pub tool_calls: Vec<AgentToolCall>,
    pub reasoning: Option<String>,
}
impl AgentMessage {
    pub fn new(role: Role, content: impl Into<String>) -> Self {
        AgentMessage {
            role,
            content: Some(content.into()),
            name: None,
            tool_call_id: None,
            tool_calls: vec![],
            reasoning: None,
        }
    }
    
    /// The result of executing `call`, to be appended to the context.
    pub fn tool_response(call: &AgentToolCall, output: impl Into<String>) -> Self {
        AgentMessage {
            name: Some(call.function.name.clone()),
            tool_call_id: Some(call.id.clone()),
            ..AgentMessage::new(Role::Tool, output)
        }
    }
}

pub trait AgentTool: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    /// JSON Schema (an object schema) for the arguments `execute` accepts.
    fn parameters(&self) -> serde_json::Value;
    /// Execute the tool given arguments, with the expectation that they follow `self.parameters`'
    /// formatting. Return a BoxedFuture that will be unwrapped further up. ** rewrite this
    fn execute<'a>(&'a self, arguments: &'a str) -> BoxFuture<'a, String>;

    /// Those that would benefit from tigher-scoped tool permissions
    /// could decide to implement a non-`None` return type for 
    /// this method, returning `ToolPolicy` based on the requested action 
    /// in `tool_call`.
    /// 
    /// e.g. shell has an extremely broad scope and an approval
    /// of one shell use shouldn't mean we automatically approve 
    /// everything the agent does with shell. Instead, we can define
    /// more specific patterns of regulation within that tool.
    /// 
    /// For other tools that return `None`, we treat them as simple
    /// enough to classify by their name. 
    /// 
    /// e.g. web search can appropriately be approved once.
    fn get_policy(&self, _tool_call: &AgentToolCall) -> Option<ToolPolicy> { None }
}

/// A ToolPolicy is a unique way of representing some tool action.
pub struct ToolPolicy {
    namespace: String,
    policy_id: String,
    comment: Option<String>, 
}
impl ToolPolicy {
    pub fn new(namespace: String, policy_id: String, comment: Option<String>) -> Self {
        Self {
            namespace, policy_id, comment
        }
    }

    pub fn policy_string(&self) -> String {
       format!("{}/{}", self.namespace, self.policy_id)
    }
}



/// Representing an agent call to a tool
/// adapted from the similarly named struct in openrouter-rs
#[derive(Clone, Debug, Serialize)]
pub struct AgentToolCall {
    pub id: String,
    /// Always "function" according to the TS type; some providers omit it.
    pub type_: String,
    pub function: FunctionCall,
    pub index: Option<u32>,
}

pub trait ToolExecutor: Send + Sync {
    /// Delegate a tool call to the respective tool, pass on the Future, not trying to unwrap it here.
    fn execute<'a>(&'a mut self, tool_call: &'a AgentToolCall, tools: &'a [Arc<dyn AgentTool>], tx: mpsc::UnboundedSender<AgentDelta>) -> BoxFuture<'a, String>;
}

/// The actual call to the function
/// ie we have a tool called Shell, the name here is the name of the tool and the arguments are what's passed on
/// adapted from the similarly named struct in openrouter-rs
#[derive(Clone, Debug, Serialize)]
pub struct FunctionCall {
    pub name: String,
    pub arguments: String,
}

/// Why the model stopped generating.
/// adapted from openrouter-rs `FinishReason`
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum FinishReason {
    Stop,
    ToolCalls,
    Length,
    ContentFilter,
    Error,
    Other(String),
}

/// Token accounting for one completion.
#[derive(Clone, Debug, Default, Serialize)]
pub struct AgentUsage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub total_tokens: u32,
    pub cost: Option<f64>,
}

/// One complete model turn: the assistant message plus metadata about how it ended.
#[derive(Clone, Debug, Serialize)]
pub struct AgentResponse {
    pub id: String,
    pub model: String,
    pub message: AgentMessage,
    pub finish_reason: Option<FinishReason>,
    pub usage: Option<AgentUsage>,
}
impl AgentResponse {
    pub fn wants_tools(&self) -> bool {
        !self.message.tool_calls.is_empty()
    }
}

pub trait AgentDataAccess: Send {
    fn commit(&mut self, context: Vec<AgentMessage>) -> Result<mpsc::UnboundedReceiver<AgentResponse>, Box<dyn std::error::Error>>;
    fn add_tool(&mut self, tool: Arc<dyn AgentTool>);
    fn commit_streamed(&mut self, _context: Vec<AgentMessage>) -> Result<mpsc::UnboundedReceiver<AgentResponse>, Box<dyn std::error::Error>> {
        todo!("streamed commit not implemented")
    }
}
pub trait AgentExecutor {
    // placeholder: send the message, and populate the 'frontend' 
    // fn start_turn(message: AgentMessage);
}
/// One piece of output from the agent loop.
pub enum AgentDelta {
    // Indication that we're at the end of a message stream
    Finish,
    // Partial message as received in streaming case
    PartialMessage { contents: String },
    // Message as received in non-streaming case
    Message { contents: String }, 
    ToolUse { name: String, input: String, output: String },
    /// Asks permission to run a tool. The executor waits until `reply` is answered or dropped.
    ToolRequest { id: String, name: String, description: String, input: String, reply: oneshot::Sender<bool> }
}

pub struct AgentConfig {
    pub max_turns: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum Role {
    System,
    Developer,
    User,
    Assistant,
    Tool,
    Other(String),
}
impl Role {
    pub fn as_str(&self) -> &str {
        match self {
            Role::System => "system",
            Role::Developer => "developer",
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::Tool => "tool",
            Role::Other(value) => value.as_str(),
        }
    }
}
impl From<&str> for Role {
    fn from(value: &str) -> Self {
        match value {
            "system" => Role::System,
            "developer" => Role::Developer,
            "user" => Role::User,
            "assistant" => Role::Assistant,
            "tool" => Role::Tool,
            other => Role::Other(other.to_string()),
        }
    }
}
