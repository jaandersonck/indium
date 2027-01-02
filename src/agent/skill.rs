//! Skill management
//! This module operates under the assumption that we're given a list of directories
//! to scan for skills.
//!
//! SkillManager will scan these directories, find skills that follow directory/SKILL.md,
//! and then cache them.

use std::collections::vec_deque::VecDeque;
use std::fs::{self, metadata};
use std::{collections::HashMap, path::PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub content: String,
}
impl Skill {
    fn get_pointer_block(&self) -> String {
        format!("<skill><name>{}</name><description>{}</description></skill>", self.name, self.description)
    }
}

/// We expect skill formatting as skill-name/SKILL.md
/// though we get name from the frontmatter
#[derive(Default, Debug)]
pub struct SkillStore {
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
    if fields.is_empty()
        || !fields.contains_key("name")
        || !fields.contains_key("description")
        || frontmatter
    {
        return Err("malformatted frontmatter".into());
    }

    Ok(Skill {
        name: fields.get("name").unwrap().to_owned(),
        description: fields.get("description").unwrap().to_owned(),
        content: content_lines.join("\n"),
    })
}

/// Given some reference `level`, scan a directory and return `(path, level + 1)` for each
/// file inside.
fn get_at_level(
    dir: &PathBuf,
    level: u32,
) -> Result<VecDeque<(PathBuf, u32)>, Box<dyn std::error::Error>> {
    // Directories at d+1
    let mut entries: VecDeque<(PathBuf, u32)> = VecDeque::new();

    let meta = metadata(dir).unwrap();
    if !meta.is_dir() {
        return Ok(entries);
    }

    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        entries.push_back((path, level));
    }

    Ok(entries)
}

/// Walk through `dir` and look for skills iteratively using a dequeue.
/// Will only look as deep as `max_depth`.
///
/// e.g. if dir = `/root`, `/root` is at depth 0 and `/root/skill_folder` is at depth 1.
///
/// If max_depth was given as 1, we could read skills as deep as `/root/skill_folder/SKILL.md`
fn walk_directory(dir: &PathBuf, max_depth: u32) -> Result<Vec<Skill>, Box<dyn std::error::Error>> {
    let mut results: Vec<Skill> = vec![];

    let mut entries = get_at_level(dir, 0).unwrap();
    while let Some((path, level)) = entries.pop_front() {
        if path.is_file() && path.file_name().unwrap() == "SKILL.md" {
            // we found a skill at `level`
            let contents = fs::read_to_string(path).unwrap();
            results.push(read_skill(contents).unwrap());
        } else if path.is_dir() && level < max_depth {
            entries.append(&mut get_at_level(&path, level + 1).unwrap());
        }
    }

    Ok(results)
}

impl SkillStore {
    pub fn new(skill_paths: &[PathBuf]) -> Self {
        Self {
            skill_paths: skill_paths.into(),
            ..Self::default()
        }
    }

    pub fn init(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        for dir in &self.skill_paths {
            let skills = walk_directory(dir, 2).unwrap();
            skills.iter().for_each(|s| {
                self.skills.insert(s.name.clone(), s.clone());
            });
        }
        Ok(())
    }

    pub fn get(&self, skill: &str) -> Option<Skill> {
        self.skills.get(skill).cloned()
    }

    pub fn get_pointers(&self) -> String {
        let mut blocks = String::new();
        for skill in self.skills.values() {
            blocks.push_str(skill.get_pointer_block().as_str());
        }

        format!("<available-skills>{}</available-skills>", blocks)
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
        assert_eq!(
            "malformatted frontmatter",
            read_skill(skill_raw).unwrap_err().to_string()
        )
    }

    #[test]
    fn test_walk_directory_respects_max_depth() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "indium-skill-walk-{}-{}",
            std::process::id(),
            unique
        ));

        // (path to SKILL.md relative to root, skill name from frontmatter)
        let layout = [
            ("SKILL.md", "level-0"),
            ("level-1/SKILL.md", "level-1"),
            ("level-1/level-2/SKILL.md", "level-2"),
            ("level-1/level-2 copy/SKILL.md", "level-2-2"),
            ("level-1/example/level-3/SKILL.md", "level-3"),
        ];
        for (rel, name) in layout {
            let path = root.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(
                &path,
                format!("---\nname: {name}\ndescription: testing {name}\n---\n# skill at {name}"),
            )
            .unwrap();
        }

        let skills = walk_directory(&root, 2).unwrap();
        
        let mut names: Vec<String> = skills.clone()
            .into_iter()
            .map(|s| s.name)
            .collect();
        names.sort();
        assert_eq!(names, ["level-0", "level-1", "level-2", "level-2-2"]);

        let mut descriptions: Vec<String> = skills.clone()
            .into_iter()
            .map(|s| s.description)
            .collect();
        descriptions.sort();
        assert_eq!(descriptions, ["testing level-0", "testing level-1", "testing level-2", "testing level-2-2"]);

        let mut content: Vec<String> = skills.clone()
            .into_iter()
            .map(|s| s.content)
            .collect();
        content.sort();
        assert_eq!(content, ["# skill at level-0", "# skill at level-1", "# skill at level-2", "# skill at level-2-2"]);

        fs::remove_dir_all(&root).unwrap();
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
        assert_eq!(
            "malformatted frontmatter",
            read_skill(skill_raw).unwrap_err().to_string()
        )
    }

    fn make_skill(name: &str, description: &str, content: &str) -> Skill {
        Skill {
            name: name.to_string(),
            description: description.to_string(),
            content: content.to_string(),
        }
    }

    /// Build a store directly from skills, bypassing the filesystem.
    fn store_with(skills: Vec<Skill>) -> SkillStore {
        SkillStore {
            skill_paths: vec![],
            skills: skills.into_iter().map(|s| (s.name.clone(), s)).collect(),
        }
    }

    #[test]
    fn test_pointer_block_format() {
        let skill = make_skill("sample-skill", "Sample skill", "# title of skill\nfirst line");
        assert_eq!(
            skill.get_pointer_block(),
            "<skill><name>sample-skill</name><description>Sample skill</description></skill>"
        );
    }

    #[test]
    fn test_pointer_block_empty_description() {
        let skill = make_skill("no-desc", "", "");
        assert_eq!(
            skill.get_pointer_block(),
            "<skill><name>no-desc</name><description></description></skill>"
        );
    }

    #[test]
    fn test_get_pointers_empty_store() {
        let store = SkillStore::default();
        assert_eq!(
            store.get_pointers(),
            "<available-skills></available-skills>"
        );
    }

    #[test]
    fn test_get_pointers_single_skill() {
        let store = store_with(vec![make_skill("only-skill", "The only one", "# body")]);
        assert_eq!(
            store.get_pointers(),
            "<available-skills><skill><name>only-skill</name><description>The only one</description></skill></available-skills>"
        );
    }

}
