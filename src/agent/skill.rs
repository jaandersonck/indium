//! Skill management
//! This module operates under the assumption that we're given a list of directories
//! to scan for skills.
//!
//! SkillManager will scan these directories, find skills that follow directory/SKILL.md,
//! and then cache them.

use std::fs::{self, metadata};
use std::{collections::HashMap, path::PathBuf};

#[derive(Clone, Debug, PartialEq)]
struct Skill {
    name: String,
    description: String,
    content: String,
}

/// We expect skill formatting as skill-name/SKILL.md
/// though we get name from the frontmatter
#[derive(Default)]
pub struct SkillManager {
    skill_paths: Vec<PathBuf>,
    skills: HashMap<String, Skill>,
}

/// Read a skill into a skill object
fn read_skill(text: String) -> Result<Skill, Box<dyn std::error::Error>> {
    let mut frontmatter: bool = false;
    let mut fields: HashMap<String, String> = HashMap::new();
    let mut content_lines: Vec<String> = vec![];

    for line in text.lines() {
        if line.trim().starts_with("---") {
            frontmatter = !frontmatter;
            continue;
        }
        if frontmatter {
            let mut parts: Vec<&str> = line.split(":").collect();
            if parts.len() < 2 {
                // can't use this pair, but will move on
                continue;
            }

            let key = parts.remove(0).trim();
            let val = parts.join(" ");
            let val = val.trim();

            fields.insert(key.to_string(), val.to_string());
        } else {
            content_lines.push(line.trim().to_string());
        }
    }
    if fields.is_empty() || !fields.contains_key("name") || !fields.contains_key("description") || frontmatter {
        return Err("malformatted frontmatter".into())
    }

    Ok(Skill {
        name: fields.get("name").unwrap().to_owned(),
        description: fields.get("description").unwrap().to_owned(),
        content: content_lines.join("\n"),
    })
}
fn walk_directory(dir: &PathBuf) -> Result<Vec<Skill>, Box<dyn std::error::Error>> {
    let mut results: Vec<Skill> = vec![];
    let meta = metadata(dir).unwrap();

    if meta.is_dir() {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_file() && path.file_name().unwrap() == "SKILL.md" {
                let contents = fs::read_to_string(path).unwrap();
                results.push(read_skill(contents).unwrap());
            } else if path.is_dir() {
            }
        }
        Ok(results)
    } else {
        Ok(results)
    }
}

impl SkillManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        for dir in &self.skill_paths {
            let skills = walk_directory(dir).unwrap();
            skills.iter().for_each(|s| {
                self.skills.insert(s.name.clone(), s.clone());
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_read_skill() {
        let skill_raw = String::from(
            "---
            name: sample-skill
            description: Sample skill
            ---
            # title of skill
            first line of skill",
        );
        assert_eq!(
            Skill {
                name: String::from("sample-skill"),
                description: String::from("Sample skill"),
                content: String::from("# title of skill\nfirst line of skill")
            },
            read_skill(skill_raw).unwrap()
        )
    }

    #[test]
    fn test_read_skill_malformatted() {
        let skill_raw = String::from(
            "---
            name: sample-skill
            description: Sample skill
            # title of skill
            first line of skill",
        );
        assert_eq!("malformatted frontmatter", read_skill(skill_raw).unwrap_err().to_string())
    }

    #[test]
    fn test_read_skill_missing_fields() {
        let skill_raw = String::from(
            "---
            not_name: not my name
            ---
            # title of skill
            first line of skill",
        );
        assert_eq!("malformatted frontmatter", read_skill(skill_raw).unwrap_err().to_string())
    }
}
