//! In-process workbench adapter. No command line contains user instructions, files or credentials.
mod files;
use crate::{
    browsers::{Browsers, images::Pages},
    catalog::images as queue,
};
use browser_lifecycle::Lifecycle;
use files::Files;
use image_repo::Local;
use image_view::{Command, Photo, Port, Result};
pub(crate) use image_workflow::Assignment;
use image_workflow::{Device, Flow};
use std::{path::PathBuf, sync::Arc};

struct Host {
    pages: Pages,
    files: Files,
}
struct Controller(Arc<Flow<Local, Host>>);
impl Port for Controller {
    fn run(&self, profile: String, command: Command) -> image_view::Pending {
        let flow = self.0.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                if !flow.device.pages.available(&profile) {
                    return Err("浏览器不存在或已退役。");
                }
                flow.handle(&profile, command)
            })
            .await
            .map_err(|_| "生图操作已中断，请重新核对。")?
        })
    }
}

pub fn client(
    root: PathBuf,
    browsers: Arc<Browsers>,
    lifecycle: Arc<Lifecycle>,
) -> Result<image_view::Client> {
    let repo = Local::open(&root.join("image-drafts.sqlite3"))?;
    let device = Host {
        pages: Pages::new(browsers, lifecycle),
        files: Files(root),
    };
    Ok(Arc::new(Controller(Arc::new(Flow { repo, device }))))
}

impl Device for Host {
    fn active(&self, p: &str, o: &str) -> bool {
        queue::active(p, o)
    }
    fn resume(&self, p: &str, origin: &str) -> Result<Option<Assignment>> {
        queue::resume(p, origin)
    }
    fn claim(&self, p: &str) -> Result<Option<Assignment>> {
        queue::claim(p)
    }
    fn deliver(&self, p: &str, o: &str, key: &str) -> Result<String> {
        queue::deliver(p, o, &self.files.load(p, key, true)?)
    }
    fn abandon(&self, p: &str, o: &str) -> Result<()> {
        queue::abandon(p, o)
    }
    fn page(&self, p: &str, revision: i64, draft: &str, new_page: bool) -> Result<()> {
        self.pages.open(p, revision, draft, new_page)
    }
    fn store(&self, p: &str, bytes: &[u8]) -> Result<Photo> {
        self.files.store(p, bytes)
    }
    fn read(&self, p: &str, key: &str, for_delivery: bool) -> Result<Photo> {
        self.files.preview(p, key, for_delivery)
    }
    fn import(&self, p: &str, path: Option<PathBuf>) -> Result<Option<Photo>> {
        self.files.import(p, path)
    }
}

#[cfg(test)]
mod tests;
