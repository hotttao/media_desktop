use image::{ImageFormat, ImageReader};
use image_view::{Photo, Result};
use ring::digest::{SHA256, digest};
use std::{
    fs,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
};

const MAX: u64 = 16 << 20;
const BAD: &str = "请选择有效的 PNG、JPEG 或 GIF，最多 16 MiB 和 1200 万像素。";
const IO: &str = "图片不可读或本机副本已变化，请核对原件。";
const DELIVERY: &str = "Workflow 只接收 1 MiB 以内的 PNG 或 JPEG，请保留原件并重新选择。";

pub(super) struct Files(pub(super) PathBuf);

fn read(path: &Path) -> Result<Vec<u8>> {
    let meta = path.symlink_metadata().map_err(|_| IO)?;
    if !path.is_absolute() || !meta.is_file() || meta.len() == 0 || meta.len() > MAX {
        return Err(BAD);
    }
    let mut data = Vec::new();
    fs::File::open(path)
        .map_err(|_| IO)?
        .take(MAX + 1)
        .read_to_end(&mut data)
        .map_err(|_| IO)?;
    if data.len() as u64 != meta.len() {
        return Err(IO);
    }
    Ok(data)
}
fn key(data: &[u8]) -> Result<String> {
    if data.is_empty() || data.len() as u64 > MAX {
        return Err(BAD);
    }
    let ext = match image::guess_format(data).map_err(|_| BAD)? {
        ImageFormat::Png => "png",
        ImageFormat::Jpeg => "jpg",
        ImageFormat::Gif => "gif",
        _ => return Err(BAD),
    };
    let hash: String = digest(&SHA256, data)
        .as_ref()
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect();
    Ok(format!("{hash}.{ext}"))
}
fn decode(bytes: &[u8], path: PathBuf, key: String) -> Result<Photo> {
    let input = || {
        ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|_| BAD)
    };
    let (w, h) = input()?.into_dimensions().map_err(|_| BAD)?;
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 12_000_000 {
        return Err(BAD);
    }
    let img = input()?.decode().map_err(|_| BAD)?;
    let thumb = img.thumbnail(380, 260).into_rgba8();
    let (width, height) = thumb.dimensions();
    let description = format!("{w} × {h} · {} KiB", bytes.len().div_ceil(1024));
    Ok(Photo {
        key,
        path,
        pixels: thumb.into_raw().into(),
        width,
        height,
        description,
    })
}
impl Files {
    fn path(&self, p: &str, k: &str) -> Result<PathBuf> {
        if p.len() != 32
            || !p.bytes().all(|c| c.is_ascii_hexdigit())
            || k.len() != 68
            || !k
                .get(0..64)
                .is_some_and(|h| h.bytes().all(|c| c.is_ascii_hexdigit()))
            || !matches!(&k[64..], ".png" | ".jpg" | ".gif")
        {
            return Err(IO);
        }
        let dir = self.0.join(format!("images-{p}"));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.recursive(true).create(&dir).map_err(|_| IO)?;
        if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Err(IO);
        }
        Ok(dir.join(k))
    }
    pub(super) fn load(&self, p: &str, k: &str, for_delivery: bool) -> Result<Vec<u8>> {
        let data = read(&self.path(p, k)?)?;
        if key(&data)? != k {
            return Err(IO);
        }
        if for_delivery && (data.len() > 1 << 20 || k.ends_with(".gif")) {
            return Err(DELIVERY);
        }
        Ok(data)
    }
    pub(super) fn preview(&self, p: &str, k: &str, for_delivery: bool) -> Result<Photo> {
        let data = self.load(p, k, for_delivery)?;
        decode(&data, self.path(p, k)?, k.into())
    }
    pub(super) fn store(&self, p: &str, data: &[u8]) -> Result<Photo> {
        let k = key(data)?;
        let path = self.path(p, &k)?;
        let photo = decode(data, path.clone(), k.clone())?;
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        match opts.open(&path) {
            Ok(mut file) => {
                file.write_all(data)
                    .and_then(|_| file.sync_all())
                    .map_err(|_| IO)?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                self.load(p, &k, false)?;
            }
            Err(_) => return Err(IO),
        }
        Ok(photo)
    }
    pub(super) fn import(&self, p: &str, path: Option<PathBuf>) -> Result<Option<Photo>> {
        let chosen = match path {
            Some(path) => Some(path),
            None => pick()?,
        };
        chosen.map(|path| self.store(p, &read(&path)?)).transpose()
    }
}
#[cfg(target_os = "linux")]
fn pick() -> Result<Option<PathBuf>> {
    use std::os::unix::ffi::OsStringExt;
    let mut cmd = std::process::Command::new("/usr/bin/zenity");
    cmd.env_clear().args([
        "--file-selection",
        "--title=选择图片",
        "--file-filter=图片 | *.jpg *.jpeg *.png *.gif *.JPG *.JPEG *.PNG *.GIF",
    ]);
    for k in [
        "HOME",
        "DISPLAY",
        "XAUTHORITY",
        "WAYLAND_DISPLAY",
        "XDG_RUNTIME_DIR",
        "DBUS_SESSION_BUS_ADDRESS",
        "LANG",
    ] {
        if let Some(val) = std::env::var_os(k) {
            cmd.env(k, val);
        }
    }
    let result = cmd
        .output()
        .map_err(|_| "无法打开选择器，请拖入图片或输入路径。")?;
    if result.status.code() == Some(1) {
        return Ok(None);
    }
    if !result.status.success() {
        return Err("请直接拖入图片或输入路径。");
    }
    let mut name = result.stdout;
    if name.last() == Some(&b'\n') {
        name.pop();
    }
    Ok(Some(PathBuf::from(std::ffi::OsString::from_vec(name))))
}
#[cfg(not(target_os = "linux"))]
fn pick() -> Result<Option<PathBuf>> {
    Err("请拖入图片或输入路径。")
}

#[test]
fn validate_and_recheck_original_bytes() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let files = Files(tmp.path().to_owned());
    let p = "a".repeat(32);
    let mut data = Cursor::new(vec![]);
    image::DynamicImage::new_rgb8(4, 4).write_to(&mut data, ImageFormat::Png)?;
    let photo = files.store(&p, data.get_ref())?;
    assert_eq!(&files.load(&p, &photo.key, true)?, data.get_ref());
    assert!(files.load(&"b".repeat(32), &photo.key, false).is_err());
    assert!(files.load(&p, "../outside", false).is_err());
    assert!(files.store(&p, b"not a picture").is_err());
    fs::write(&photo.path, b"corrupt")?;
    assert!(files.preview(&p, &photo.key, false).is_err());
    Ok(())
}
