use serde::{Serialize, Deserialize};
use serde_json::json;
use std::process;

use crate::indium::AgentTool;
use schemars::JsonSchema;

#[derive(Debug, Serialize, Deserialize, JsonSchema)]

/// Shell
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
        serde_json::to_value(schemars::schema_for!(Shell)).unwrap_or(serde_json::Value::Null)
    }

    /// testing implementation of serde deseralization into the object, decoupled from openrouter
    fn execute(&self, arguments: &str) -> String {
        let v: serde_json::Value = match serde_json::from_str(arguments) {
            Ok(v) => v,
            Err(e) => return json!({"error": format!("invalid arguments: {e}")}).to_string(),
        };

        if let Some(command) = v.get("command").and_then(|c| c.as_str()) {
            // "macos"   (also "linux", "windows", "ios", "android", …)
            let mut proc = match std::env::consts::OS {
                "macos" => {
                    let mut p = process::Command::new("/bin/zsh");
                    p.arg("-c");
                    p
                }
                "windows" => {
                    let mut p = process::Command::new("cmd.exe");
                    p.arg("/c");
                    p
                }
                "linux" => {
                    let mut p = process::Command::new("/bin/sh");
                    p.arg("-c");
                    p
                }
                _ => {
                    return json!({"error": "unsupported platform"}).to_string()
                }
            };

            proc.arg(command);

            match proc.output() {
                Ok(out) => {
                    return json!({
                        "code": out.status.code().unwrap(),
                        "stdout": String::from_utf8_lossy(&out.stdout),
                        "stderr": String::from_utf8_lossy(&out.stderr),
                    }
                    ).to_string()
                }
                Err(e) => {
                    return json!({"error": e.to_string()}).to_string()
                }
            }
        }        
        return json!({"error": "argument 'command' not found"}).to_string()
    }
}