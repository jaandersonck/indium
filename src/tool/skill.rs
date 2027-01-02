use crate::{agent::skill::{Skill, SkillStore}, types::{AgentTool, BoxFuture}};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)] // emits "additionalProperties": false; rejects misspelled keys
pub struct SkillManagerArgs {
    /// The skill to query
    pub skill: String,
}
pub struct SkillManager {
    skill_store: SkillStore,
}
impl SkillManager {
    /// Create a new SkillManager given an initialized SkillStore
    fn new(skill_store: SkillStore) -> Self {
        Self {
            skill_store
        }
    }
}
impl AgentTool for SkillManager {
    fn name(&self) -> &str {
        "shell"
    }
    fn description(&self) -> &str {
        "Retreive a skill by name from the skill store. The skill store expects only names\
        that exist in the skill introduction at the beginning of a session. Skill description\
        was given earlier in the session, expect only the body as a result from a query using\
        this tool."
    }
    fn parameters(&self) -> serde_json::Value {
        serde_json::to_value(schemars::schema_for!(SkillManagerArgs)).unwrap_or(serde_json::Value::Null)
    }

    // all references in this call must have the same lifetime
    fn execute<'a>(&'a self, arguments: &'a str) -> BoxFuture<'a, String> {
        Box::pin(
            async move {
                // A malformed call goes back to the model as the tool result, so it can retry.
                let args: SkillManagerArgs = match serde_json::from_str(arguments) {
                    Ok(args) => args,
                    Err(e) => return json!({"error": format!("invalid arguments: {e}")}).to_string(),
                };
                
                match self.skill_store.get(&args.skill) {
                    Some(skill) => {
                        json!(
                            {"contents": skill.content}
                        ).to_string()
                    }, 
                    None => {
                        json!({"error": "skill not found"}).to_string()
                    }
                }
            }
        )
    }
}
