/// Implementation of the Agent Architecture on the OpenRouter Completions API (OpenAI style)
use crate::indium::{
    self, AgentDataAccess, AgentError, AgentMessage, AgentResponse, AgentTool, AgentToolCall,
    AgentUsage, FinishReason, FunctionCall,
};
use openrouter_rs::{
    OpenRouterClient,
    api::chat::{self as or_chat, ChatCompletionRequest},
    types as or,
};
use std::sync::Arc;
use tokio::sync::mpsc;

impl From<indium::Role> for or::Role {
    fn from(value: indium::Role) -> Self {
        match value {
            indium::Role::System => or::Role::System,
            indium::Role::Developer => or::Role::Developer,
            indium::Role::User => or::Role::User,
            indium::Role::Assistant => or::Role::Assistant,
            indium::Role::Tool => or::Role::Tool,
            indium::Role::Other(value) => or::Role::Other(value),
        }
    }
}

impl From<or::Role> for indium::Role {
    fn from(value: or::Role) -> Self {
        // or::Role is #[non_exhaustive]; its wire string is the stable contract.
        indium::Role::from(value.as_str())
    }
}

impl From<or::ToolCall> for AgentToolCall {
    fn from(value: or::ToolCall) -> Self {
        AgentToolCall {
            id: value.id,
            type_: value.type_,
            function: FunctionCall {
                name: value.function.name,
                arguments: value.function.arguments,
            },
            index: value.index,
        }
    }
}

impl From<AgentToolCall> for or::ToolCall {
    fn from(value: AgentToolCall) -> Self {
        // non_exhaustive: must go through the constructor rather than a struct literal.
        let call = or::ToolCall::new(value.id, value.function.name, value.function.arguments);
        match value.index {
            Some(i) => call.with_index(i),
            None => call,
        }
    }
}

// ---- Tool definitions ----------------------------------------------------

/// `AgentTool` is a trait, so the conversion is from a borrowed trait object
/// (`Into::into` takes `self` by value, which an unsized `dyn AgentTool` can't be).
impl From<&dyn AgentTool> for or::Tool {
    fn from(tool: &dyn AgentTool) -> Self {
        or::Tool::new(tool.name(), tool.description(), tool.parameters())
    }
}

/// Lets `&Vec<Box<dyn AgentTool>>` iterators feed `ChatCompletionRequestBuilder::tools` directly.
impl From<&Box<dyn AgentTool>> for or::Tool {
    fn from(tool: &Box<dyn AgentTool>) -> Self {
        or::Tool::from(tool.as_ref())
    }
}

fn content_to_text(content: or_chat::Content) -> Option<String> {
    match content {
        or_chat::Content::Text(text) => Some(text),
        or_chat::Content::Parts(parts) => {
            // Only text parts are representable in AgentMessage; media parts are dropped.
            let text: Vec<String> = parts
                .into_iter()
                .filter_map(|part| match part {
                    or_chat::ContentPart::Text { text, .. } => Some(text),
                    _ => None,
                })
                .collect();
            if text.is_empty() {
                None
            } else {
                Some(text.join("\n"))
            }
        }
        _ => None, // Content::Null and any future variant
    }
}

/// Request-side message (what we send in `messages`).
impl From<or_chat::Message> for AgentMessage {
    fn from(value: or_chat::Message) -> Self {
        AgentMessage {
            role: value.role.into(),
            content: content_to_text(value.content),
            name: value.name,
            tool_call_id: value.tool_call_id,
            tool_calls: value
                .tool_calls
                .unwrap_or_default()
                .into_iter()
                .map(Into::into)
                .collect(),
            reasoning: value.reasoning,
        }
    }
}

/// Response-side message (what comes back in `choices[i].message`).
impl From<or::Message> for AgentMessage {
    fn from(value: or::Message) -> Self {
        AgentMessage {
            // A completion's message is the assistant's unless the provider says otherwise.
            role: value
                .role
                .as_deref()
                .map(indium::Role::from)
                .unwrap_or(indium::Role::Assistant),
            content: value.content,
            name: value.name,
            tool_call_id: None,
            tool_calls: value
                .tool_calls
                .unwrap_or_default()
                .into_iter()
                .map(Into::into)
                .collect(),
            reasoning: value
                .reasoning
                .or(value.reasoning_content)
                .or(value.reasoning_text),
        }
    }
}

impl From<AgentMessage> for or_chat::Message {
    fn from(value: AgentMessage) -> Self {
        let content = match value.content {
            Some(text) => or_chat::Content::Text(text),
            None => or_chat::Content::Null,
        };
        // non_exhaustive: build with new(), then set the pub fields.
        let mut message = or_chat::Message::new(value.role.into(), content);
        message.name = value.name;
        message.tool_call_id = value.tool_call_id;
        message.reasoning = value.reasoning;
        if !value.tool_calls.is_empty() {
            message.tool_calls = Some(value.tool_calls.into_iter().map(Into::into).collect());
        }
        message
    }
}

// ---- Responses -----------------------------------------------------------

impl From<or::FinishReason> for FinishReason {
    fn from(value: or::FinishReason) -> Self {
        match value {
            or::FinishReason::Stop => FinishReason::Stop,
            or::FinishReason::ToolCalls => FinishReason::ToolCalls,
            or::FinishReason::Length => FinishReason::Length,
            or::FinishReason::ContentFilter => FinishReason::ContentFilter,
            or::FinishReason::Error => FinishReason::Error,
            other => FinishReason::Other(other.as_str().to_string()),
        }
    }
}

impl From<or::ResponseUsage> for AgentUsage {
    fn from(value: or::ResponseUsage) -> Self {
        AgentUsage {
            prompt_tokens: value.prompt_tokens,
            completion_tokens: value.completion_tokens,
            total_tokens: value.total_tokens,
            cost: value.cost,
        }
    }
}

/// Fallible: a completion may carry zero choices, a per-choice error, or a non-chat choice,
/// none of which map onto a single assistant message.
impl TryFrom<or::CompletionsResponse> for AgentResponse {
    type Error = AgentError;

    fn try_from(value: or::CompletionsResponse) -> Result<Self, Self::Error> {
        // The agent never requests n > 1, so only the first choice is meaningful.
        let choice = value
            .choices
            .into_iter()
            .next()
            .ok_or(AgentError::EmptyResponse)?;
        let or::Choice::NonStreaming(choice) = choice else {
            return Err(AgentError::EmptyResponse);
        };
        if let Some(err) = choice.error {
            return Err(AgentError::Backend(format!("{err:?}")));
        }
        Ok(AgentResponse {
            id: value.id,
            model: value.model,
            message: choice.message.into(),
            finish_reason: choice.finish_reason.map(Into::into),
            usage: value.usage.map(Into::into),
        })
    }
}

/// Cheap to clone: the client is internally shared, and each tool is reference-counted,
/// so a clone handed to a spawned task shares the same tool instances.
#[derive(Clone)]
pub struct OpenRouterAgentDataAccess {
    client: OpenRouterClient,
    tools: Vec<Arc<dyn AgentTool>>,
    model: String
}
impl OpenRouterAgentDataAccess {
    pub fn new(api_key: String, model: &str) -> Result<Self, Box<dyn std::error::Error>> {
        Ok(OpenRouterAgentDataAccess {
            client: OpenRouterClient::builder()
                .api_key(api_key)
                .build()?,
            
            tools: vec![],
            model: model.to_string(),
        })
    }
}

impl OpenRouterAgentDataAccess {
    async fn handle(
        &self,
        context: Vec<AgentMessage>,
        tx: mpsc::UnboundedSender<AgentResponse>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let request = ChatCompletionRequest::builder()
            .model(&self.model)
            .messages(context.iter().map(|x| x.clone().into()).collect())
            .tools(self.tools.iter().map(|b| {
                let t = b.as_ref();
                let tool: or::Tool = t.into();
                tool
            }))
            .tool_choice_auto()
            .build()?;

        let response = self.client.chat().create(&request).await?;

        // A closed receiver just means the caller stopped listening.
        let _ = tx.send(AgentResponse::try_from(response)?);

        Ok(())
    }
}

impl AgentDataAccess for OpenRouterAgentDataAccess {
    fn commit(
        &mut self,
        context: Vec<AgentMessage>,
    ) -> Result<mpsc::UnboundedReceiver<AgentResponse>, Box<dyn std::error::Error>> {
        let (tx, rx) = mpsc::unbounded_channel::<AgentResponse>();

        // The task must be 'static, so it can't borrow `self`; it gets its own handle instead.
        // Cloning bumps one refcount per tool, so nothing is moved out of `self`.
        let this = self.clone();
        tokio::spawn(async move {
            if let Err(e) = this.handle(context, tx).await {
                eprintln!("{e}");
            }
        });
        Ok(rx)
    }

    fn add_tool(&mut self, tool: Arc<dyn indium::AgentTool>) {
        // Moves the tool into a new Arc allocation (which also holds the refcounts); once per tool.
        self.tools.push(tool);
    }
}
