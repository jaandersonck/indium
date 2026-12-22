use tokio::sync::mpsc;
use std::sync::Arc;
/// adapted from openrouter-rs
use serde_json::json;

pub struct Agent;

const CODING_AGENT_SYSTEM: &str = "\
You are a coding agent working in the user's terminal. Answer concisely.

Tools:
- shell: your only way to read, run, or change anything on this machine. Use it for facts about \
the working directory, repo, or installed tools instead of guessing, and batch the steps you \
already know into one call.

Ground rules:
- Call a tool when it can answer the question; do not narrate that you are about to.
- Search results come back inside the same reply as a normal answer; the user never needs to \
paste pages for you.
- When an answer rests on a search result, name the URL it came from.
- If a tool errors or returns nothing useful, say so rather than inventing an answer.
- State uncertainty instead of asserting anything you have not verified.";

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

/// One entry in the conversation context.
/// adapted from openrouter-rs `api::chat::Message`, keeping only what the agent loop needs
#[derive(Clone, Debug)]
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
    fn execute(&self, arguments: &str) -> String;
}

/// Representing an agent call to a tool
/// adapted from the similarly named struct in openrouter-rs
#[derive(Clone, Debug)]
pub struct AgentToolCall {
    pub id: String,
    /// Always "function" according to the TS type; some providers omit it.
    pub type_: String,
    pub function: FunctionCall,
    pub index: Option<u32>,
}

pub trait ToolExecutor {
    fn execute(&self, tool_call: &AgentToolCall, tools: &Vec<Arc<dyn AgentTool>>) -> String;
}

/// The actual call to the function
/// ie we have a tool called Shell, the name here is the name of the tool and the arguments are what's passed on
/// adapted from the similarly named struct in openrouter-rs
#[derive(Clone, Debug)]
pub struct FunctionCall {
    pub name: String,
    pub arguments: String,
}

/// Why the model stopped generating.
/// adapted from openrouter-rs `FinishReason`
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FinishReason {
    Stop,
    ToolCalls,
    Length,
    ContentFilter,
    Error,
    Other(String),
}

/// Token accounting for one completion.
#[derive(Clone, Debug, Default)]
pub struct AgentUsage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub total_tokens: u32,
    pub cost: Option<f64>,
}

/// One complete model turn: the assistant message plus metadata about how it ended.
#[derive(Clone, Debug)]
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

pub trait AgentDataAccess {
    fn commit(&mut self, context: Vec<AgentMessage>) -> Result<mpsc::UnboundedReceiver<AgentResponse>, Box<dyn std::error::Error>>;
    fn add_tool(&mut self, tool: Arc<dyn AgentTool>);
}
pub trait AgentExecutor {
    // placeholder: send the message, and populate the 'frontend' 
    // fn start_turn(message: AgentMessage);
}
pub struct ToolDelta {
    pub name: String,
    pub input: String,
    pub output: String,
}

pub struct AgentDelta {
    pub message: Option<String>,
    pub tool: Option<ToolDelta>,
}

pub struct AgentConfig {
    pub max_turns: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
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

struct SimpleToolExecutor;
impl ToolExecutor for SimpleToolExecutor {
    fn execute(&self, tool_call: &AgentToolCall, tools: &Vec<Arc<dyn AgentTool>>) -> String {
        println!("length of tool list {}", tools.len());
        for i in 0..tools.len() {
            let tool = &tools[i].as_ref();
            println!("attempted tool name: {}", tool_call.function.name);
            if tool.name() == tool_call.function.name {
                return tool.execute(&tool_call.function.arguments);
            }
        }
        return json!({"error":"unknown_tool"}).to_string()
    }
}

pub struct SummaryAgent {
    data_access: Box<dyn AgentDataAccess>,
    context: Vec<AgentMessage>,
}
impl SummaryAgent {
    pub fn new(data_access: Box<dyn AgentDataAccess>) -> Self {
        Self {
            data_access: data_access,
            context: vec![
                AgentMessage::new(Role::System, "You are a summary agent. Given an input, provide a summary of the given operation in 5-8 words. No other output ever.")
            ]
        }
    }

    pub async fn summary(&mut self, message: String) -> String {
        self.context.push(AgentMessage::new(Role::User, message));
        
        let response = self.data_access.commit(self.context.clone()).unwrap().recv().await.unwrap();
        response.message.content.unwrap()
    }
}

pub struct ChatAgent {
    data_access: Box<dyn AgentDataAccess>,
    context: Vec<AgentMessage>,
    config: AgentConfig,
    tools: Vec<Arc<dyn AgentTool>>,
    tool_executor: Box<dyn ToolExecutor>
}
impl ChatAgent {
    /// initialize a ChatAgent with the CODING_SYSTEM_PROMPT -- for testing
    pub fn new(data_access: Box<dyn AgentDataAccess>) -> Self {
        ChatAgent {
            data_access: data_access,
            context: vec![
                AgentMessage::new(Role::System, CODING_AGENT_SYSTEM)
            ],
            config: AgentConfig { max_turns: 64 },
            tools: vec![],
            tool_executor: Box::new(SimpleToolExecutor{}),
        }
    }
    
    pub fn add_tool(&mut self, tool: Arc<dyn AgentTool>) {
        // what are we doing here?
        self.tools.push(tool.clone());
        self.data_access.add_tool(tool.clone());
    }
    
    /// Run the agent loop with the current context. 
    /// Send `AgentDelta`s through tx
    /// 
    /// Precondition:
    /// Latest message in the context stack prompts a response i.e. not an Assistant message
    pub async fn agent_loop(&mut self, tx: mpsc::UnboundedSender<AgentDelta>) {
        for _ in 0..self.config.max_turns {
            let response = self.data_access.commit(self.context.clone()).unwrap().recv().await.unwrap();
            let message = &response.message;

            // the assistant turn (including its tool_calls) must be in context before the tool results
            self.context.push(message.clone());

            if let Some(c) = &message.content {
                tx.send(AgentDelta {message: Some(format!("{}", c).to_owned()), tool: None});
            }

            let tool_calls = response.message.tool_calls;
            if tool_calls.len() == 0 {
                // implicitly, the trasmission channel goes out of scope here
                return
            }

            // dispatch every tool call before the next commit
            for call in tool_calls {
                let out = self.tool_executor.execute(&call, &self.tools);

                let tool_delta = ToolDelta {
                    name: call.function.name.to_owned(),
                    input: call.function.arguments.to_owned(),
                    output: out.clone(),
                };

                tx.send(AgentDelta {message: None, tool: Some(tool_delta)});

                self.context.push(AgentMessage::tool_response(&call, out));
            }
            // all above calls and responses will now be committed, so the agent can decide whether to 
            // make more calls
        }
        println!("exceeded turn limit before answering.");
        return
        // Err("Exceeded turn limit before answering.".into())
    }
    
    /// Append a user message to the context without running the loop.
    pub fn push_user(&mut self, message: String) {
        self.context.push(AgentMessage::new(Role::User, message));
    }

    /// Note: this awaits the entire agent loop before returning the receiver, so every delta
    /// is buffered and arrives at once. For streaming output use `push_user` + `agent_loop`
    /// polled alongside the receiver (e.g. `tokio::join!`).
    pub async fn start_turn(&mut self, message: String) -> mpsc::UnboundedReceiver<AgentDelta> {
        let (otx, orx) = mpsc::unbounded_channel::<AgentDelta>();
        self.context.push(AgentMessage::new(Role::User, message));
        self.agent_loop(otx).await;

        orx
    }
}



