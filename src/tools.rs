use serde::{Serialize, Deserialize};
use serde_json::json;
use tokio::sync::mpsc::unbounded_channel;
use std::process;
use std::time::Duration;
use crate::types::{AgentTool, BoxFuture};
use schemars::JsonSchema;

// Arguments the model sends to the `shell` tool.
// This struct is the single source of truth: `Shell::parameters` derives the JSON Schema
// from it and `Shell::execute` parses into it, so the two can't drift apart.
// `///` doc comments inside become the schema's `description`s, i.e. what the model reads,
// so the notes here are plain `//` to keep them out of the schema.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)] // emits "additionalProperties": false; rejects misspelled keys
pub struct ShellArgs {
    /// The command line to run, in the syntax of the machine's native shell
    /// (zsh on macOS, bash on Linux, cmd.exe on Windows).
    pub command: String,
}

/// Shell tool. Holds no per-call state; arguments arrive as `ShellArgs`.
pub struct Shell;
impl AgentTool for Shell {
    fn name(&self) -> &str {
        "shell"
    }
    fn description(&self) -> &str {
        "Run a command via the machine's native shell. \
         Each call is a fresh shell: no cwd, env, or background job carries over. Trim noisy \
         output (e.g. `| tail -40`) to keep the result small. The user sees \
         most often only your messages, so summarize what matters."
    }
    fn parameters(&self) -> serde_json::Value {
        serde_json::to_value(schemars::schema_for!(ShellArgs)).unwrap_or(serde_json::Value::Null)
    }

    // all references in this call must have the same lifetime
    fn execute<'a>(&'a self, arguments: &'a str) -> BoxFuture<'a, String> {
        Box::pin(
            async move {
                // A malformed call goes back to the model as the tool result, so it can retry.
                let args: ShellArgs = match serde_json::from_str(arguments) {
                    Ok(args) => args,
                    Err(e) => return json!({"error": format!("invalid arguments: {e}")}).to_string(),
                };
                // "macos"   (also "linux", "windows", "ios", "android", …)
                let sh = match std::env::consts::OS {
                    "macos" => "/bin/zsh",
                    "linux" => "/bin/bash",
                    "windows" => "cmd.exe",
                    _ => {
                        return json!({"error": "unsupported platform"}).to_string()
                    }
                };
                let flag = if std::env::consts::OS == "windows" { "/c" } else { "-c" };
        
                let mut proc = process::Command::new(sh);
                proc.arg(flag).arg(args.command);
                
                match proc.output() {
                    Ok(out) => return json!({
                        // None (-> null) if the process was killed by a signal; unwrap would panic here.
                        "code": out.status.code(),
                        "stdout": String::from_utf8_lossy(&out.stdout),
                        "stderr": String::from_utf8_lossy(&out.stderr),
                    }).to_string(),
                    Err(e) => return json!({"error": e.to_string()}).to_string(),
                }
            }
        )
    }
}

const EXA_SEARCH_URL: &str = "https://api.exa.ai/search";

// Arguments the model sends to the `web_search` tool; see the note on `ShellArgs`.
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
}
