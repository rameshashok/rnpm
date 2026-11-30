mod package_json;

use anyhow::{bail, Result};
use clap::{Parser, Subcommand};
use console::{style, Emoji};
use indicatif::{ProgressBar, ProgressStyle};
use package_json::PackageJson;
use rnpm_installer::Installer;
use rnpm_lockfile::Lockfile;
use rnpm_registry::RegistryClient;
use rnpm_resolver::Resolver;
use std::path::PathBuf;
use std::time::Duration;

static SPARKLE: Emoji = Emoji("✨ ", "");
static PACKAGE: Emoji = Emoji("📦 ", "");
static CHECKMARK: Emoji = Emoji("✔  ", "");
static TRASH: Emoji = Emoji("🗑  ", "");
static WRENCH: Emoji = Emoji("🔧 ", "");

#[derive(Parser)]
#[command(name = "rnpm", version, about = "Fast npm-compatible package manager")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Install all dependencies from package.json
    Install,
    /// Add one or more packages
    #[command(alias = "i")]
    Add {
        packages: Vec<String>,
        #[arg(short = 'D', long)]
        save_dev: bool,
    },
    /// Remove one or more packages
    #[command(alias = "rm")]
    Remove { packages: Vec<String> },
    /// Run a script defined in package.json
    Run { script: String, args: Vec<String> },
    /// Create a package.json interactively (non-interactive defaults)
    Init {
        #[arg(short, long, default_value = ".")]
        dir: PathBuf,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let cwd = std::env::current_dir()?;

    let result = match cli.command.unwrap_or(Command::Install) {
        Command::Install => cmd_install(&cwd).await,
        Command::Add { packages, save_dev } => cmd_add(&cwd, packages, save_dev).await,
        Command::Remove { packages } => cmd_remove(&cwd, packages).await,
        Command::Run { script, args } => cmd_run(&cwd, &script, args).await,
        Command::Init { dir } => cmd_init(&dir),
    };

    if let Err(e) = &result {
        eprintln!("{} {}", style("error").red().bold(), style(e).red());
    }

    result
}

fn spinner(msg: &str) -> ProgressBar {
    let pb = ProgressBar::new_spinner();
    pb.set_style(
        ProgressStyle::default_spinner()
            .tick_strings(&["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"])
            .template("{spinner:.cyan} {msg}")
            .unwrap(),
    );
    pb.set_message(msg.to_string());
    pb.enable_steady_tick(Duration::from_millis(80));
    pb
}

async fn cmd_install(cwd: &PathBuf) -> Result<()> {
    let pkg = PackageJson::read(cwd)?;
    let client = RegistryClient::default();
    let resolver = Resolver::new(client.clone());

    let mut all_deps = pkg.dependencies.clone();
    all_deps.extend(pkg.dev_dependencies.clone());

    let sp = spinner(&format!("Resolving {} dependencies...", all_deps.len()));
    let map = resolver.resolve(&all_deps).await?;
    sp.finish_and_clear();

    let sp = spinner(&format!("Installing {} packages...", map.len()));
    let installer = Installer::new(client);
    installer.install(&map, cwd).await?;
    sp.finish_and_clear();

    let lockfile = Lockfile::from_resolution(&pkg.name, &pkg.version, &map);
    lockfile.write(cwd)?;

    println!(
        "{}{} Installed {} packages",
        CHECKMARK,
        style("done").green().bold(),
        style(map.len()).cyan().bold()
    );
    Ok(())
}

async fn cmd_add(cwd: &PathBuf, packages: Vec<String>, save_dev: bool) -> Result<()> {
    if packages.is_empty() {
        bail!("No packages specified");
    }

    let mut pkg = PackageJson::read(cwd)?;
    let client = RegistryClient::default();
    let resolver = Resolver::new(client.clone());

    let mut new_deps = std::collections::HashMap::new();
    for p in &packages {
        let (name, spec) = parse_pkg_spec(p);
        new_deps.insert(name.to_string(), spec.to_string());
    }

    let label = if save_dev { "devDependencies" } else { "dependencies" };
    let sp = spinner(&format!(
        "Resolving {} package(s) into {}...",
        packages.len(),
        label
    ));
    let map = resolver.resolve(&new_deps).await?;
    sp.finish_and_clear();

    for (name, resolved) in &map {
        let spec = format!("^{}", resolved.version);
        if save_dev {
            pkg.dev_dependencies.insert(name.clone(), spec);
        } else {
            pkg.dependencies.insert(name.clone(), spec);
        }
    }

    let all_map = {
        let mut all = pkg.dependencies.clone();
        all.extend(pkg.dev_dependencies.clone());
        let sp2 = spinner("Resolving full dependency tree...");
        let result = resolver.resolve(&all).await?;
        sp2.finish_and_clear();
        result
    };

    let sp = spinner(&format!("Installing {} packages...", all_map.len()));
    let installer = Installer::new(client);
    installer.install(&all_map, cwd).await?;
    sp.finish_and_clear();

    pkg.write(cwd)?;
    let lockfile = Lockfile::from_resolution(&pkg.name, &pkg.version, &all_map);
    lockfile.write(cwd)?;

    for p in &packages {
        println!(
            "  {} {} {}",
            PACKAGE,
            style(p).cyan(),
            style(format!("({})", label)).dim()
        );
    }
    println!(
        "{}{} Added {} package(s)",
        CHECKMARK,
        style("done").green().bold(),
        style(packages.len()).cyan().bold()
    );
    Ok(())
}

async fn cmd_remove(cwd: &PathBuf, packages: Vec<String>) -> Result<()> {
    if packages.is_empty() {
        bail!("No packages specified");
    }

    let mut pkg = PackageJson::read(cwd)?;
    for name in &packages {
        pkg.dependencies.remove(name);
        pkg.dev_dependencies.remove(name);
        let path = cwd.join("node_modules").join(name);
        if path.exists() {
            std::fs::remove_dir_all(&path)?;
        }
        println!("  {}{}", TRASH, style(name).cyan());
    }

    pkg.write(cwd)?;
    println!(
        "{}{} Removed {} package(s)",
        CHECKMARK,
        style("done").green().bold(),
        style(packages.len()).cyan().bold()
    );
    Ok(())
}

async fn cmd_run(cwd: &PathBuf, script: &str, extra_args: Vec<String>) -> Result<()> {
    let pkg = PackageJson::read(cwd)?;

    let cmd_str = match pkg.scripts.get(script) {
        Some(s) => s.clone(),
        None => bail!("Script '{}' not found in package.json", script),
    };

    let full_cmd = if extra_args.is_empty() {
        cmd_str
    } else {
        format!("{cmd_str} {}", extra_args.join(" "))
    };

    println!();
    println!(
        "  {} {}",
        style(">").dim(),
        style(script).cyan().bold()
    );
    println!(
        "  {} {}",
        style(">").dim(),
        style(&full_cmd).dim()
    );
    println!();

    let bin_dir = cwd.join("node_modules").join(".bin");
    let path_env = std::env::var("PATH").unwrap_or_default();
    let new_path = format!("{};{}", bin_dir.display(), path_env);

    let status = if cfg!(target_os = "windows") {
        std::process::Command::new("cmd")
            .args(["/C", &full_cmd])
            .current_dir(cwd)
            .env("PATH", &new_path)
            .status()?
    } else {
        std::process::Command::new("sh")
            .args(["-c", &full_cmd])
            .current_dir(cwd)
            .env("PATH", &new_path)
            .status()?
    };

    println!();
    if status.success() {
        println!(
            "  {}{} {}",
            WRENCH,
            style(script).cyan().bold(),
            style("exited successfully").green()
        );
    } else {
        bail!("Script '{}' exited with status {}", script, status);
    }
    Ok(())
}

fn cmd_init(dir: &PathBuf) -> Result<()> {
    let name = dir
        .canonicalize()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "my-package".to_string());

    let pkg = PackageJson {
        name: name.clone(),
        version: "1.0.0".to_string(),
        description: Some(String::new()),
        main: Some("index.js".to_string()),
        scripts: [("test".to_string(), "echo \"Error: no test specified\" && exit 1".to_string())]
            .into_iter()
            .collect(),
        dependencies: Default::default(),
        dev_dependencies: Default::default(),
    };

    std::fs::create_dir_all(dir)?;
    pkg.write(dir)?;

    println!(
        "{}{} Created {} in {}",
        SPARKLE,
        style("done").green().bold(),
        style("package.json").cyan(),
        style(dir.display()).dim()
    );
    Ok(())
}

fn parse_pkg_spec(s: &str) -> (&str, &str) {
    if s.starts_with('@') {
        if let Some(at) = s[1..].rfind('@') {
            let idx = at + 1;
            return (&s[..idx], &s[idx + 1..]);
        }
        return (s, "latest");
    }
    match s.rfind('@') {
        Some(i) => (&s[..i], &s[i + 1..]),
        None => (s, "latest"),
    }
}
