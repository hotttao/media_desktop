//! A profile keeps its original engine even when its extensions are switched off.
//! A missing bundled Chromium must never make Chrome open that Chromium's data.
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

pub(super) struct Engine {
    pub program: PathBuf,
    pub chromium: bool,
}

fn configured(key: &str) -> io::Result<Option<PathBuf>> {
    match env::var_os(key).map(PathBuf::from) {
        None => Ok(None),
        Some(path) if path.is_absolute() && path.is_file() => Ok(Some(path)),
        Some(_) => Err(io::Error::other("expected an absolute browser executable")),
    }
}

fn installed(chromium: bool) -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    let choices: Vec<PathBuf> = if chromium {
        vec![
            "/usr/bin/chromium".into(),
            "/usr/bin/chromium-browser".into(),
        ]
    } else {
        vec![
            "/usr/bin/google-chrome".into(),
            "/usr/bin/google-chrome-stable".into(),
        ]
    };
    #[cfg(target_os = "macos")]
    let choices: Vec<PathBuf> = {
        let app = if chromium {
            "Applications/Chromium.app/Contents/MacOS/Chromium"
        } else {
            "Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
        };
        let mut list = vec![Path::new("/").join(app)];
        if let Some(home) = env::var_os("HOME") {
            list.push(Path::new(&home).join(app));
        }
        list
    };
    #[cfg(windows)]
    let choices: Vec<_> = ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"]
        .into_iter()
        .filter_map(env::var_os)
        .map(|dir| {
            PathBuf::from(dir).join(if chromium {
                r"Chromium\Application\chrome.exe"
            } else {
                r"Google\Chrome\Application\chrome.exe"
            })
        })
        .collect();
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    let choices: Vec<PathBuf> = vec![];
    choices.into_iter().find(|p| p.is_absolute() && p.is_file())
}

fn bundled() -> Option<PathBuf> {
    let bin = env::current_exe().ok()?;
    let dir = bin.parent()?.join("chromium");
    let program = if cfg!(windows) {
        dir.join("chrome.exe")
    } else if cfg!(target_os = "macos") {
        dir.join("Chromium.app/Contents/MacOS/Chromium")
    } else {
        dir.join("chromium")
    };
    program.is_file().then_some(program)
}

impl Engine {
    pub(super) fn select(dir: &Path) -> io::Result<Self> {
        let marker = dir.join(".media-engine");
        let prior = read_marker(&marker)?;
        let custom = if prior == Some(true) {
            None
        } else {
            configured("MEDIA_DESKTOP_CHROME")?
        };
        let chrome = custom.clone().or_else(|| installed(false));
        let chromium = || -> io::Result<Option<PathBuf>> {
            Ok(configured("MEDIA_DESKTOP_CHROMIUM")?
                .or_else(bundled)
                .or_else(|| installed(true)))
        };
        let use_chromium = match prior {
            Some(saved) => saved,
            None => {
                let existing =
                    dir.join("Local State").try_exists()? || dir.join("Default").try_exists()?;
                // Legacy installation preferred system Chrome, or Chromium on
                // machines where it was the only installed browser.
                if existing {
                    chrome.is_none()
                } else {
                    (custom.is_none() || env::var_os("MEDIA_DESKTOP_CHROMIUM").is_some())
                        && chromium()?.is_some()
                }
            }
        };
        let program = if use_chromium { chromium()? } else { chrome }
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "profile engine unavailable"))?;
        if prior.is_none() {
            let mut file = fs::File::create_new(marker)?;
            file.write_all(if use_chromium {
                b"chromium\n"
            } else {
                b"chrome\n"
            })?;
            file.sync_all()?;
        }
        Ok(Self {
            program,
            chromium: use_chromium,
        })
    }
}

pub(super) fn read_marker(marker: &Path) -> io::Result<Option<bool>> {
    match marker.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
        Ok(m) if !m.is_file() || m.len() > 16 => {
            return Err(io::Error::other("invalid engine marker"));
        }
        Ok(_) => (),
    }
    match fs::read(marker)?.as_slice() {
        b"chromium\n" => Ok(Some(true)),
        b"chrome\n" => Ok(Some(false)),
        _ => Err(io::Error::other("unknown profile engine")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_marker_is_a_closed_choice_not_a_launch_path() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(".media-engine");
        assert_eq!(read_marker(&path)?, None);
        fs::write(&path, "chrome\n")?;
        assert_eq!(read_marker(&path)?, Some(false));
        fs::write(&path, "chromium\n")?;
        assert_eq!(read_marker(&path)?, Some(true));
        fs::write(&path, "/untrusted")?;
        assert!(read_marker(&path).is_err());
        Ok(())
    }
}
