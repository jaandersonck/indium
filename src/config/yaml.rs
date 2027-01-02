use std::collections::BTreeMap;
use std::fs::{create_dir_all, exists, read_to_string};
use std::path::PathBuf;

const CONFIG_FILE: &str = "indium.yml";

pub struct YamlRuntime {
    dir: PathBuf,
}
impl YamlRuntime {
    /// New YamlRuntime from a root directory to search for config
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Create directory if not present.
    pub fn autopopulate(&self) -> Result<(), Box<dyn std::error::Error>> {
        if !exists(&self.dir)? {
            create_dir_all(&self.dir)?
        }
        Ok(())
    }

    /// Read the config file at dir/CONFIG_FILE and return the tree that was produced
    pub fn read(&self) -> Result<valuetree::Value, Box<dyn std::error::Error>> {
        let conf_file_path = self.dir.join(CONFIG_FILE);
        match read_to_string(conf_file_path) {
            Ok(content) => {
                let tree: BTreeMap<String, yaml_serde::Value> =
                    yaml_serde::from_str(content.as_str()).unwrap();
                Ok(valuetree::to_value(tree)?)
            }
            Err(e) => Err(e.into()),
        }
    }
}
