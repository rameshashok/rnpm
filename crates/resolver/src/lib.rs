use anyhow::{bail, Result};
use dashmap::DashMap;
use rnpm_registry::{PackumentVersion, RegistryClient};
use semver::{Version, VersionReq};
use std::{collections::HashMap, sync::Arc};

#[derive(Debug, Clone)]
pub struct ResolvedPackage {
    pub name: String,
    pub version: Version,
    pub tarball: String,
    pub integrity: Option<String>,
    pub shasum: String,
    pub dependencies: HashMap<String, String>,
    pub optional_dependencies: HashMap<String, String>,
    pub bin: Option<serde_json::Value>,
}

impl ResolvedPackage {
    fn from_packument_version(pv: &PackumentVersion) -> Result<Self> {
        Ok(Self {
            name: pv.name.clone(),
            version: Version::parse(&pv.version)?,
            tarball: pv.dist.tarball.clone(),
            integrity: pv.dist.integrity.clone(),
            shasum: pv.dist.shasum.clone(),
            dependencies: pv.dependencies.clone(),
            optional_dependencies: pv.optional_dependencies.clone(),
            bin: pv.bin.clone(),
        })
    }
}

/// Returns true if the package's os/cpu constraints match the current platform.
fn platform_matches(os_list: &[String], cpu_list: &[String]) -> bool {
    let current_os = if cfg!(target_os = "windows") {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    };
    let current_cpu = if cfg!(target_arch = "x86_64") {
        "x64"
    } else if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x86"
    };

    let os_ok = if os_list.is_empty() {
        true
    } else {
        let has_exclude = os_list.iter().any(|o| o.starts_with('!'));
        if has_exclude {
            !os_list.iter().any(|o| o.trim_start_matches('!') == current_os)
        } else {
            os_list.iter().any(|o| o == current_os)
        }
    };

    let cpu_ok = if cpu_list.is_empty() {
        true
    } else {
        let has_exclude = cpu_list.iter().any(|c| c.starts_with('!'));
        if has_exclude {
            !cpu_list.iter().any(|c| c.trim_start_matches('!') == current_cpu)
        } else {
            cpu_list.iter().any(|c| c == current_cpu)
        }
    };

    os_ok && cpu_ok
}

pub type ResolutionMap = HashMap<String, ResolvedPackage>;

pub struct Resolver {
    client: Arc<RegistryClient>,
    cache: Arc<DashMap<String, Vec<PackumentVersion>>>,
}

impl Resolver {
    pub fn new(client: RegistryClient) -> Self {
        Self {
            client: Arc::new(client),
            cache: Arc::new(DashMap::new()),
        }
    }

    pub async fn resolve(&self, root_deps: &HashMap<String, String>) -> Result<ResolutionMap> {
        let mut resolved: ResolutionMap = HashMap::new();
        let mut queue: Vec<(String, String, bool)> = root_deps
            .iter()
            .map(|(k, v)| (k.clone(), v.clone(), false))
            .collect();

        while let Some((name, spec, optional)) = queue.pop() {
            if resolved.contains_key(&name) {
                continue;
            }

            let pkg = match self.resolve_one(&name, &spec).await {
                Ok(p) => p,
                Err(e) => {
                    if optional {
                        continue;
                    }
                    return Err(e);
                }
            };

            // Skip optional packages that don't match the current platform
            if optional {
                if let Some(pv) = self.get_packument_version(&name, &pkg.version.to_string()).await {
                    if !platform_matches(&pv.os, &pv.cpu) {
                        continue;
                    }
                }
            }

            let mut transitive: Vec<_> = pkg
                .dependencies
                .iter()
                .filter(|(dep, _)| !resolved.contains_key(*dep))
                .map(|(k, v)| (k.clone(), v.clone(), false))
                .collect();
            // optional transitive deps — skip if platform mismatch
            let opt_transitive: Vec<_> = pkg
                .optional_dependencies
                .iter()
                .filter(|(dep, _)| !resolved.contains_key(*dep))
                .map(|(k, v)| (k.clone(), v.clone(), true))
                .collect();
            transitive.extend(opt_transitive);
            resolved.insert(name, pkg);
            queue.extend(transitive);
        }

        Ok(resolved)
    }

    async fn resolve_one(&self, name: &str, spec: &str) -> Result<ResolvedPackage> {
        let versions = self.fetch_versions(name).await?;
        let reqs = parse_or_reqs(spec);

        let version = if !reqs.is_empty() {
            best_match_or(&versions, &reqs)
        } else {
            versions.iter().find(|v| v.version == spec)
        };

        match version {
            Some(v) => ResolvedPackage::from_packument_version(v),
            None => bail!("No version of '{name}' satisfies '{spec}'"),
        }
    }

    async fn get_packument_version(&self, name: &str, version: &str) -> Option<PackumentVersion> {
        self.fetch_versions(name).await.ok().and_then(|versions| {
            versions.into_iter().find(|v| v.version == version)
        })
    }

    async fn fetch_versions(&self, name: &str) -> Result<Vec<PackumentVersion>> {
        if let Some(cached) = self.cache.get(name) {
            return Ok(cached.clone());
        }
        let packument = self.client.packument(name).await?;
        let mut versions: Vec<PackumentVersion> = packument.versions.into_values().collect();
        versions.sort_by(|a, b| {
            let va = Version::parse(&a.version).unwrap_or(Version::new(0, 0, 0));
            let vb = Version::parse(&b.version).unwrap_or(Version::new(0, 0, 0));
            va.cmp(&vb)
        });
        self.cache.insert(name.to_string(), versions.clone());
        Ok(versions)
    }
}

fn parse_or_reqs(spec: &str) -> Vec<VersionReq> {
    if spec.is_empty() || spec == "*" || spec == "latest" {
        return vec![VersionReq::STAR];
    }
    spec.split("||")
        .map(|s| s.trim())
        .filter_map(|s| VersionReq::parse(s).ok())
        .collect()
}

fn best_match_or<'a>(versions: &'a [PackumentVersion], reqs: &[VersionReq]) -> Option<&'a PackumentVersion> {
    versions.iter().rev().find(|v| {
        Version::parse(&v.version)
            .map(|sv| reqs.iter().any(|r| r.matches(&sv)))
            .unwrap_or(false)
    })
}
