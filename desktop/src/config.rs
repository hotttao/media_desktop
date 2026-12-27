//! Read trusted, local configuration at startup. No network requests are made here.
use serde::Deserialize;
use std::{
    collections::HashSet,
    env, fs, io,
    net::SocketAddr,
    path::{Path, PathBuf},
};

pub fn data_root() -> io::Result<PathBuf> {
    if let Some(path) = env::var_os("MEDIA_DESKTOP_DATA_DIR") {
        return absolute(path.into());
    }

    let variable = |key| {
        env::var_os(key)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let base = if cfg!(windows) {
        variable("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        variable("HOME").map(|p| p.join("Library/Application Support"))
    } else {
        variable("XDG_DATA_HOME").or_else(|| variable("HOME").map(|p| p.join(".local/share")))
    };
    base.map(|p| p.join("media_desktop"))
        .ok_or_else(|| io::Error::other("no user data directory available"))
}

fn absolute(path: PathBuf) -> io::Result<PathBuf> {
    if path.is_absolute() && path.file_name().is_some() {
        Ok(path)
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected an absolute application directory",
        ))
    }
}

pub fn prepare(root: &Path) -> io::Result<PathBuf> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(root)?;
    let meta = root.symlink_metadata()?;
    if !meta.is_dir() {
        return Err(io::Error::other("expected a private application directory"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "application directory must be private (0700)",
            ));
        }
    }
    let db = root.join("desktop.sqlite3");
    match db.symlink_metadata() {
        Ok(meta) if !meta.is_file() => Err(io::Error::other("expected a regular database file")),
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(db),
    }
}

#[derive(Deserialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub node_ref: String,
    pub name: String,
    pub listener: SocketAddr,
}

/// A missing catalog means direct-only editing. Bad or ambiguous mappings are
/// rejected as a whole, so a saved selection can never silently change targets.
pub fn catalog(root: &Path) -> io::Result<Vec<Node>> {
    let path = root.join("nodes.json");
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid node catalog");
    match path.symlink_metadata() {
        Ok(meta) if !meta.is_file() || meta.len() > 1024 * 1024 => return Err(invalid()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(error) => return Err(error),
        _ => {}
    }
    let rows: Vec<Node> = serde_json::from_slice(&fs::read(path)?).map_err(|_| invalid())?;
    let mut keys = HashSet::new();
    let mut addresses = HashSet::new();
    let mut names = HashSet::new();
    let mut result = Vec::with_capacity(rows.len());
    for node in rows {
        let name = node.name.trim();
        if profile_service::validate_node_ref(&node.node_ref).is_err()
            || name.is_empty()
            || name.chars().any(char::is_control)
            || !node.listener.ip().is_loopback()
            || node.listener.port() == 0
            || !keys.insert(node.node_ref.clone())
            || !addresses.insert(node.listener)
            || !names.insert(name.to_owned())
        {
            return Err(invalid());
        }
        result.push(Node {
            name: name.to_owned(),
            ..node
        });
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_root_must_be_absolute_and_not_the_filesystem_root() {
        assert!(absolute("relative".into()).is_err());
        assert!(absolute("/".into()).is_err());
    }

    #[test]
    fn only_unambiguous_loopback_listeners_can_be_selected() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("nodes.json");
        assert!(catalog(tmp.path())?.is_empty());
        let one = r#"{"node_ref":"one","name":"节点一","listener":"127.0.0.1:9001"}"#;
        fs::write(&path, format!("[{one}]"))?;
        assert_eq!(
            catalog(tmp.path())?,
            vec![serde_json::from_str::<Node>(one)?]
        );
        for bad in [
            one.replace("127.0.0.1", "0.0.0.0"),
            one.replace("9001", "0"),
            one.replace("one", "not/a/key"),
            one.replace("节点一", "  "),
            one.replace("name", "other"),
            format!("{one},{}", one.replace("one", "two")),
            format!("{one},{}", one.replace("9001", "9002")),
            format!(
                "{one},{}",
                one.replace("one", "two").replace("9001", "9002")
            ),
        ] {
            fs::write(&path, format!("[{bad}]"))?;
            assert!(catalog(tmp.path()).is_err());
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinks_and_creates_private_app_root_only() -> io::Result<()> {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("user-data");
        let file = prepare(&root)?;
        assert_eq!(root.metadata()?.permissions().mode() & 0o077, 0);
        assert!(!file.exists() && !root.join("profiles").exists());
        symlink(temp.path().join("other"), &file)?;
        assert!(prepare(&root).is_err());
        Ok(())
    }
}
