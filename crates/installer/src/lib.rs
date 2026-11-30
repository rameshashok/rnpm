use anyhow::Result;
use bytes::Bytes;
use flate2::read::GzDecoder;
use futures::future::join_all;
use indicatif::{MultiProgress, ProgressBar, ProgressStyle};
use rnpm_registry::RegistryClient;
use rnpm_resolver::ResolutionMap;
use std::{
    io::Cursor,
    path::{Path, PathBuf},
    sync::Arc,
};
use tar::Archive;

pub struct Installer {
    client: Arc<RegistryClient>,
}

impl Installer {
    pub fn new(client: RegistryClient) -> Self {
        Self { client: Arc::new(client) }
    }

    pub async fn install(&self, map: &ResolutionMap, project_dir: &Path) -> Result<()> {
        let node_modules = project_dir.join("node_modules");
        let bin_dir = node_modules.join(".bin");
        tokio::fs::create_dir_all(&bin_dir).await?;

        let mp = Arc::new(MultiProgress::new());
        let style = ProgressStyle::with_template("{spinner:.green} {msg}")
            .unwrap()
            .tick_chars("⠁⠂⠄⡀⢀⠠⠐⠈ ");

        let tasks: Vec<_> = map
            .iter()
            .map(|(name, pkg)| {
                let client = Arc::clone(&self.client);
                let tarball_url = pkg.tarball.clone();
                let dest = node_modules.join(name);
                let pb = mp.add(ProgressBar::new_spinner());
                pb.set_style(style.clone());
                pb.set_message(format!("installing {name}@{}", pkg.version));

                async move {
                    let result = install_package(&client, &tarball_url, &dest).await;
                    pb.finish_and_clear();
                    result
                }
            })
            .collect();

        let results = join_all(tasks).await;
        for r in results {
            r?;
        }

        // Create .bin shims for all packages that declare bin entries
        for (name, pkg) in map {
            if let Some(bin) = &pkg.bin {
                let pkg_dir = node_modules.join(name);
                create_bin_shims(&bin_dir, &pkg_dir, bin)?;
            }
        }

        Ok(())
    }
}

/// Write a .cmd shim (Windows) for each bin entry.
fn create_bin_shims(bin_dir: &Path, pkg_dir: &Path, bin: &serde_json::Value) -> Result<()> {
    let entries: Vec<(String, String)> = match bin {
        // "bin": "cli.js"  — single entry, name comes from package dir name
        serde_json::Value::String(target) => {
            let name = pkg_dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            vec![(name, target.clone())]
        }
        // "bin": { "vite": "bin/vite.js", ... }
        serde_json::Value::Object(map) => map
            .iter()
            .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
            .collect(),
        _ => return Ok(()),
    };

    for (bin_name, target) in entries {
        let target_path = pkg_dir.join(&target);
        // Windows .cmd shim
        let shim = format!(
            "@ECHO off\r\nnode \"%~dp0\\..\\{}\\{}\" %*\r\n",
            pkg_dir.file_name().unwrap_or_default().to_string_lossy(),
            target
        );
        std::fs::write(bin_dir.join(format!("{bin_name}.cmd")), shim)?;

        // Shell shim for Git Bash / WSL
        let sh_shim = format!(
            "#!/bin/sh\nnode \"$(dirname \"$0\")/../{}/{}\" \"$@\"\n",
            pkg_dir.file_name().unwrap_or_default().to_string_lossy(),
            target
        );
        let sh_path = bin_dir.join(&bin_name);
        std::fs::write(&sh_path, sh_shim)?;

        // Mark executable on unix
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&sh_path, std::fs::Permissions::from_mode(0o755))?;
        }

        let _ = target_path; // suppress unused warning
    }

    Ok(())
}

async fn install_package(client: &RegistryClient, tarball_url: &str, dest: &PathBuf) -> Result<()> {
    if dest.exists() {
        return Ok(());
    }

    let bytes = client.tarball_bytes(tarball_url).await?;
    let dest = dest.clone();
    tokio::task::spawn_blocking(move || extract_tarball(bytes, &dest)).await??;
    Ok(())
}

fn extract_tarball(bytes: Bytes, dest: &PathBuf) -> Result<()> {
    let gz = GzDecoder::new(Cursor::new(bytes));
    let mut archive = Archive::new(gz);

    std::fs::create_dir_all(dest)?;

    for entry in archive.entries()? {
        let mut entry = entry?;
        let entry_path = entry.path()?;

        let stripped = entry_path
            .components()
            .skip(1)
            .collect::<PathBuf>();

        if stripped.as_os_str().is_empty() {
            continue;
        }

        let out_path = dest.join(&stripped);

        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        entry.unpack(&out_path)?;
    }

    Ok(())
}
