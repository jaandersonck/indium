use crate::types::{AgentTool, BoxFuture};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::process;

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
                    Ok(out) => json!({
                        // None (-> null) if the process was killed by a signal; unwrap would panic here.
                        "code": out.status.code(),
                        "stdout": String::from_utf8_lossy(&out.stdout),
                        "stderr": String::from_utf8_lossy(&out.stderr),
                    }).to_string(),
                    Err(e) => json!({"error": e.to_string()}).to_string(),
                }
            }
        )
    }

    fn get_policy(&self, _: &crate::types::AgentToolCall) -> Option<crate::types::ToolPolicy> {
        // placeholder; implement more fine-grained tool approval in here.
        None
    }
}
