use profile_service::{Error, ErrorKind};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

pub(super) struct Claim {
    pub dir: PathBuf,
    lock: File,
}

impl Drop for Claim {
    fn drop(&mut self) {
        // During a concurrent process launch a duplicated file descriptor can
        // survive until exec. Release the claim on owner drop, not last close.
        if self.lock.unlock().is_err() {
            eprintln!("浏览器目录锁释放失败，后续启动将重新检查占用");
        }
    }
}

fn unavailable(e: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> Error {
    Error::with_source(ErrorKind::Unavailable, e)
}

fn private(path: &Path) -> Result<bool, Error> {
    let mut create = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        create.mode(0o700);
    }
    match create.create(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let meta = path.symlink_metadata().map_err(unavailable)?;
            if !meta.is_dir() {
                return Err(ErrorKind::Precondition.into());
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if meta.permissions().mode() & 0o077 != 0 {
                    return Err(ErrorKind::Precondition.into());
                }
            }
            Ok(false)
        }
        Err(e) => Err(unavailable(e)),
    }
}

impl Claim {
    pub fn acquire(root: &Path, id: &str) -> Result<Self, Error> {
        if id.len() != 32 || !id.bytes().all(|c| matches!(c,b'0'..=b'9'|b'a'..=b'f')) {
            return Err(ErrorKind::Precondition.into());
        }
        let profiles = root.join("profiles");
        private(&profiles)?;
        let dir = profiles.join(id);
        let marker = dir.join(".media-desktop");
        let expected = format!("media-desktop/v1 {id}\n");
        if private(&dir)? {
            let mut file = File::create_new(&marker).map_err(unavailable)?;
            file.write_all(expected.as_bytes()).map_err(unavailable)?;
            file.sync_all().map_err(unavailable)?;
        }
        if !marker
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() == expected.len() as u64)
        {
            return Err(ErrorKind::Precondition.into());
        }
        let mut lock = File::open(&marker).map_err(unavailable)?;
        let mut content = String::new();
        lock.read_to_string(&mut content).map_err(unavailable)?;
        if content != expected {
            return Err(ErrorKind::Precondition.into());
        }
        lock.try_lock().map_err(unavailable)?;
        Ok(Self { dir, lock })
    }

    /// On Linux Chrome's directory lock is a symlink, often dangling even while
    /// Chrome is alive. Path::exists would follow the link and give a false free.
    pub fn free(&self) -> bool {
        let path = self.dir.join(if cfg!(windows) {
            "lockfile"
        } else {
            "SingletonLock"
        });
        if path
            .symlink_metadata()
            .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
        {
            return true;
        }
        #[cfg(target_os = "linux")]
        if let (Ok(target), Ok(hostname)) = (
            fs::read_link(path),
            fs::read_to_string("/proc/sys/kernel/hostname"),
        ) && let Some((host, pid)) = target.to_str().and_then(|s| s.rsplit_once('-'))
            && host == hostname.trim()
            && let Ok(pid) = pid.parse::<u32>()
            && pid != 0
        {
            return fs::metadata(format!("/proc/{pid}"))
                .is_err_and(|e| e.kind() == io::ErrorKind::NotFound);
        }
        false
    }
}

#[cfg(all(test, unix))]
#[test]
fn a_duplicate_descriptor_cannot_extend_a_released_claim() -> Result<(), crate::AppError> {
    let tmp = tempfile::tempdir()?;
    let id = profile_client::new_id();
    let owner = Claim::acquire(tmp.path(), &id)?;
    let duplicate = owner.lock.try_clone()?;
    assert!(Claim::acquire(tmp.path(), &id).is_err());
    drop(owner);
    let next = Claim::acquire(tmp.path(), &id)?;
    drop(duplicate);
    assert!(Claim::acquire(tmp.path(), &id).is_err());
    drop(next);
    Ok(())
}
