use anyhow::Result;
use rnpm_resolver::ResolutionMap;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, path::Path};

/// Represents `package-lock.json` lockfile version 3.
#[derive(Debug, Serialize, Deserialize)]
pub struct Lockfile {
    pub name: String,
    pub version: String,
    #[serde(rename = "lockfileVersion")]
    pub lockfile_version: u32,
    pub packages: HashMap<String, LockfilePackage>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct LockfilePackage {
    pub version: String,
    pub resolved: String,
    pub integrity: String,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub dependencies: HashMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bin: Option<serde_json::Value>,
}

impl Lockfile {
    pub fn from_resolution(name: &str, version: &str, map: &ResolutionMap) -> Self {
        let mut packages: HashMap<String, LockfilePackage> = HashMap::new();

        // Root package entry
        packages.insert(String::new(), LockfilePackage {
            version: version.to_string(),
            resolved: String::new(),
            integrity: String::new(),
            dependencies: HashMap::new(),
            bin: None,
        });

        for (pkg_name, pkg) in map {
            let key = format!("node_modules/{pkg_name}");
            packages.insert(key, LockfilePackage {
                version: pkg.version.to_string(),
                resolved: pkg.tarball.clone(),
                integrity: pkg.integrity.clone().unwrap_or_else(|| format!("sha1-{}", pkg.shasum)),
                dependencies: pkg.dependencies.clone(),
                bin: pkg.bin.clone(),
            });
        }

        Self {
            name: name.to_string(),
            version: version.to_string(),
            lockfile_version: 3,
            packages,
        }
    }

    pub fn write(&self, dir: &Path) -> Result<()> {
        let path = dir.join("package-lock.json");
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(path, json)?;
        Ok(())
    }

    pub fn read(dir: &Path) -> Result<Self> {
        let path = dir.join("package-lock.json");
        let content = std::fs::read_to_string(path)?;
        Ok(serde_json::from_str(&content)?)
    }
}
