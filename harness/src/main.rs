//! Check the declared dependency graph, including disabled, dev and build dependencies.
mod layers;
mod source;

use layers::Layer;
use serde::Deserialize;
use std::{
    collections::HashMap,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

type Check = Result<(), Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Workspace {
    workspace_root: PathBuf,
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    manifest_path: PathBuf,
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Dependency {
    name: String,
    path: Option<PathBuf>,
    kind: Option<String>,
}

fn main() -> Check {
    let output = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args(["metadata", "--locked", "--no-deps", "--format-version", "1"])
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    let workspace: Workspace = serde_json::from_slice(&output.stdout)?;
    let root = &workspace.workspace_root;
    let mut layers = HashMap::new();
    for package in &workspace.packages {
        let dir = package
            .manifest_path
            .parent()
            .ok_or("missing crate directory")?;
        let layer = Layer::at(dir.strip_prefix(root)?)
            .ok_or_else(|| format!("unknown architecture layer: {}", dir.display()))?;
        layers.insert(dir, layer);
    }
    for package in &workspace.packages {
        let dir = package
            .manifest_path
            .parent()
            .ok_or("missing crate directory")?;
        let layer = layers[dir];
        for dep in &package.dependencies {
            // Cargo exposes the original package name, independent of local aliases.
            let allowed = match &dep.path {
                Some(path) => layers
                    .get(path.as_path())
                    .is_some_and(|target| layer.allows(*target)),
                None => layer.allows_external(&dep.name, dep.kind.as_deref()),
            };
            if !allowed {
                return Err(format!(
                    "{} ({layer:?}) must not depend on {}",
                    package.name, dep.name
                )
                .into());
            }
        }
        if !matches!(layer, Layer::Generated | Layer::Harness) {
            source::check_dir(&dir.join("src"), layer)?;
        }
    }
    check_idl(&root.join("idl/desktop"))?;
    println!(
        "archcheck: {} crates, dependency boundaries and IDL passed",
        layers.len()
    );
    Ok(())
}

fn check_idl(dir: &Path) -> Check {
    let mut count = 0;
    for file in fs::read_dir(dir)? {
        let path = file?.path();
        if path.is_dir() {
            return Err(format!("expected a flat IDL directory: {}", path.display()).into());
        }
        if path.extension().is_none_or(|ext| ext != "proto") {
            continue;
        }
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("invalid IDL path")?;
        let schema = fs::read_to_string(&path)?;
        for declaration in [
            "syntax = \"proto3\";".to_owned(),
            format!("package desktop.{name};"),
            format!("option go_package = \"desktop/{name}\";"),
        ] {
            if !schema.lines().any(|line| line.trim() == declaration) {
                return Err(format!("{}: expected {declaration}", path.display()).into());
            }
        }
        count += 1;
    }
    if count == 0 {
        return Err("missing desktop IDL".into());
    }
    Ok(())
}
