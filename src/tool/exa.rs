use crate::types::{AgentTool, BoxFuture, ToolPolicy, AgentToolCall};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::Duration;

const EXA_SEARCH_URL: &str = "https://api.exa.ai/search";

// Arguments the model sends to the `web_search` tool; see the note on `ShellArgs` in shell.rs.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExaSearchArgs {
    /// Natural-language description of what to find.
    pub query: String,
}

// The parts of Exa's response worth spending context on; serde drops the rest.
#[derive(Serialize, Deserialize)]
struct ExaResponse {
    results: Vec<ExaResult>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExaResult {
    title: Option<String>,
    url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    published_date: Option<String>,
    #[serde(default)]
    highlights: Vec<String>,
}

/// Web search over Exa's `lite` search type (cached pages only, no live crawling).
/// Holds the client so calls share its connection pool.
pub struct ExaSearch {
    client: reqwest::Client,
    api_key: String,
}
impl ExaSearch {
    pub fn new(api_key: impl Into<String>) -> Self {
        ExaSearch { client: reqwest::Client::new(), api_key: api_key.into() }
    }

    async fn search(&self, query: &str) -> Result<ExaResponse, String> {
        let response = self.client
            .post(EXA_SEARCH_URL)
            .header("x-api-key", &self.api_key)
            .timeout(Duration::from_secs(10))
            .json(&json!({
                "query": query,
                "type": "lite",
                "numResults": 5,
                "contents": { "highlights": true },
            }))
            .send()
            .await
            .map_err(|e| e.to_string())?;

        let status = response.status();
        if !status.is_success() {
            // Exa explains the failure in the body, which `error_for_status` would discard.
            return Err(format!("{status}: {}", response.text().await.unwrap_or_default()));
        }
        response.json().await.map_err(|e| e.to_string())
    }
}
impl AgentTool for ExaSearch {
    fn name(&self) -> &str {
        "web_search"
    }
    fn description(&self) -> &str {
        "Search the web. Returns up to 5 results, each with title, url, and relevant excerpts. \
         Use it for current facts or anything you are unsure of. Results may be slightly stale."
    }
    fn parameters(&self) -> serde_json::Value {
        serde_json::to_value(schemars::schema_for!(ExaSearchArgs)).unwrap_or(serde_json::Value::Null)
    }
    fn execute<'a>(&'a self, arguments: &'a str) -> BoxFuture<'a, String> {
        Box::pin(async move {
            let args: ExaSearchArgs = match serde_json::from_str(arguments) {
                Ok(args) => args,
                Err(e) => return json!({"error": format!("invalid arguments: {e}")}).to_string(),
            };
            match self.search(&args.query).await {
                Ok(found) => json!(found).to_string(),
                Err(e) => json!({"error": e}).to_string(),
            }
        })
    }

    fn get_policy(&self, _: &AgentToolCall) -> Option<ToolPolicy> { None }
}
