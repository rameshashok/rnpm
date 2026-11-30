use anyhow::Result;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const DEFAULT_REGISTRY: &str = "https://registry.npmjs.org";

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PackumentDist {
    pub tarball: String,
    pub shasum: String,
    #[serde(default)]
    pub integrity: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PackumentVersion {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub dependencies: HashMap<String, String>,
    #[serde(rename = "devDependencies", default)]
    pub dev_dependencies: HashMap<String, String>,
    #[serde(rename = "peerDependencies", default)]
    pub peer_dependencies: HashMap<String, String>,
    #[serde(rename = "optionalDependencies", default)]
    pub optional_dependencies: HashMap<String, String>,
    pub dist: PackumentDist,
    #[serde(default)]
    pub bin: Option<serde_json::Value>,
    #[serde(default)]
    pub scripts: Option<HashMap<String, String>>,
    #[serde(default)]
    pub engines: Option<HashMap<String, String>>,
    /// e.g. ["linux", "darwin", "win32"] or ["!win32"]
    #[serde(default)]
    pub os: Vec<String>,
    /// e.g. ["x64", "arm64"]
    #[serde(default)]
    pub cpu: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct Packument {
    pub name: String,
    pub versions: HashMap<String, PackumentVersion>,
    #[serde(rename = "dist-tags", default)]
    pub dist_tags: HashMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct RegistryClient {
    client: Client,
    registry: String,
}

impl RegistryClient {
    pub fn new(registry: impl Into<String>) -> Self {
        let client = Client::builder()
            .user_agent("rnpm/0.1.0")
            .build()
            .expect("failed to build HTTP client");
        Self { client, registry: registry.into() }
    }

    pub fn default() -> Self {
        Self::new(DEFAULT_REGISTRY)
    }

    pub async fn packument(&self, name: &str) -> Result<Packument> {
        let url = format!("{}/{}", self.registry, name);
        let packument = self
            .client
            .get(&url)
            .header("Accept", "application/vnd.npm.install-v1+json; q=1.0, application/json; q=0.8")
            .send()
            .await?
            .error_for_status()?
            .json::<Packument>()
            .await?;
        Ok(packument)
    }

    pub async fn tarball_bytes(&self, url: &str) -> Result<bytes::Bytes> {
        let bytes = self
            .client
            .get(url)
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?;
        Ok(bytes)
    }
}
