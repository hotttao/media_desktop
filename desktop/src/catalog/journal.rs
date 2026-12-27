//! One private directory per test identity and queue. Persist before outbound
//! writes and sync both the file and the directory entry before proceeding.
use super::{Config, Result, hash};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File, OpenOptions},
    io,
    path::PathBuf,
};
use uuid::Uuid;

pub(super) const PENDING: &str = "pending.json";

pub(super) struct Journal {
    dir: PathBuf,
    lock: File,
}

impl Journal {
    pub fn open(config: &Config) -> Result<Self> {
        let dir = &config.dir;
        if !dir.is_absolute() || dir.file_name().is_none() {
            return Err("expected a private absolute Catalog state directory".into());
        }
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.recursive(true).create(dir)?;
        if !dir.symlink_metadata()?.is_dir() || dir.canonicalize()? != *dir {
            return Err("Catalog directory cannot contain links".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if dir.metadata()?.permissions().mode() & 0o077 != 0 {
                return Err("Catalog state directory must be private (0700)".into());
            }
        }
        let lock = File::open(dir)?;
        lock.try_lock()
            .map_err(|_| "Catalog state directory already in use")?;
        let journal = Self {
            dir: dir.clone(),
            lock,
        };
        let identity = hash(&serde_json::to_vec(&[
            &config.subject,
            &config.url,
            &config.device,
            &config.token,
        ])?);
        match journal.read::<String>("scope.json")? {
            Some(saved) if saved == identity => {}
            Some(_) => {
                return Err("Catalog credentials or queue changed; refusing to replay".into());
            }
            None if dir.read_dir()?.next().is_none() => journal.write("scope.json", &identity)?,
            None => return Err("expected an empty dedicated Catalog directory".into()),
        }
        Ok(journal)
    }

    pub fn read<T: DeserializeOwned>(&self, name: &str) -> Result<Option<T>> {
        let path = self.dir.join(name);
        match path.symlink_metadata() {
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
            Ok(meta) if meta.is_file() && meta.len() <= 2 * 1024 * 1024 => {}
            _ => return Err("invalid Catalog journal file".into()),
        }
        Ok(Some(
            serde_json::from_slice(&fs::read(path)?).map_err(|_| "invalid Catalog journal")?,
        ))
    }

    pub fn write(&self, name: &str, value: &impl Serialize) -> Result<()> {
        let tmp = self.dir.join(format!(".{}.tmp", Uuid::new_v4()));
        let mut options = OpenOptions::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.create_new(true).write(true).open(&tmp)?;
        serde_json::to_writer(&file, value)?;
        file.sync_all()?;
        fs::rename(tmp, self.dir.join(name))?;
        self.lock.sync_all()?;
        Ok(())
    }

    pub fn finish(&self, outcome: Option<&str>) -> Result<()> {
        let pending = self.dir.join(PENDING);
        if let Some(label) = outcome {
            let archive = self.dir.join(format!("{label}-{}.json", Uuid::new_v4()));
            fs::rename(pending, archive)?;
        } else {
            fs::remove_file(pending)?;
        }
        self.lock.sync_all()?;
        Ok(())
    }
}
