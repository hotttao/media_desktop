//! Browser- and draft-bound navigation. No default browser, tab lookup by URL or page scraping.
use super::{Browsers, Chrome, Site};
use browser_lifecycle::Lifecycle;
use image_view::Result;
use profile_service::Phase;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const STALE: &str = "浏览器状态已变化，请刷新并重新核对。";
const LOST: &str = "原页已关闭、跳转或浏览器重启。请先核对原网页，再手动新开专用页。";
const WAIT: &str = "暂时无法打开专用页，请核对浏览器状态和网络。";

pub(crate) struct Pages {
    driver: Arc<Browsers>,
    lifecycle: Arc<Lifecycle>,
    pins: Mutex<HashMap<String, Pin>>,
}
struct Pin {
    draft: String,
    session: String,
    target: String,
}

impl Pages {
    pub(crate) fn new(driver: Arc<Browsers>, lifecycle: Arc<Lifecycle>) -> Self {
        Self {
            driver,
            lifecycle,
            pins: Mutex::new(HashMap::new()),
        }
    }
    pub(crate) fn available(&self, id: &str) -> bool {
        self.driver
            .service
            .get(id)
            .is_ok_and(|p| p.phase != Phase::Retired)
    }
    pub(crate) fn open(&self, id: &str, revision: i64, draft: &str, new_page: bool) -> Result<()> {
        let get = || self.driver.service.get(id).map_err(|_| STALE);
        let mut p = get()?;
        if p.revision != revision {
            return Err(STALE);
        }
        // Only an explicit fresh handoff may start a browser. Reconnection must never
        // silently substitute another session, including a restart of this same profile.
        if p.phase == Phase::Stopped && new_page {
            let start = self
                .lifecycle
                .start(id, revision, "chatgpt")
                .map_err(|_| WAIT)?;
            let deadline = Instant::now() + Duration::from_secs(45);
            loop {
                p = get()?;
                if p.session_id != start.session_id {
                    return Err(STALE);
                }
                if p.phase == Phase::Running {
                    break;
                }
                if p.phase != Phase::Starting || Instant::now() > deadline {
                    return Err(WAIT);
                }
                thread::sleep(Duration::from_millis(100));
            }
        }
        if p.phase != Phase::Running {
            return Err(LOST);
        }
        let owner = self.driver.owned(&p).ok_or(STALE)?;
        let mut slot = owner.browser.try_lock().map_err(|_| WAIT)?;
        if get()? != p
            || self
                .driver
                .infra
                .as_ref()
                .is_some_and(|infra| infra.check_owner(&owner.claim.dir, false).is_err())
        {
            return Err(STALE);
        }
        let chrome = slot.as_mut().ok_or(LOST)?;
        if chrome.exited() {
            return Err(LOST);
        }
        let mut pins = self.pins.lock().map_err(|_| WAIT)?;
        let pin = pin_page(chrome, pins.get(id), draft, &owner.id, new_page)?;
        pins.insert(id.to_owned(), pin);
        Ok(())
    }
}
trait PagePipe {
    fn command(&mut self, name: &str, args: Value) -> Option<Value>;
}
impl PagePipe for Chrome {
    fn command(&mut self, name: &str, args: Value) -> Option<Value> {
        self.request(name, args, None)
    }
}
fn pin_page(
    pipe: &mut impl PagePipe,
    previous: Option<&Pin>,
    draft: &str,
    session: &str,
    new_page: bool,
) -> Result<Pin> {
    let site = Site::from_key("chatgpt").ok_or(WAIT)?;
    let target = if new_page {
        let reply = pipe
            .command("Target.createTarget", json!({"url":site.url()}))
            .ok_or(WAIT)?;
        reply["targetId"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(WAIT)?
            .to_owned()
    } else {
        previous
            .filter(|p| p.draft == draft && p.session == session)
            .ok_or(LOST)?
            .target
            .clone()
    };
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        let reply = pipe
            .command("Target.getTargetInfo", json!({"targetId":target}))
            .ok_or(LOST)?;
        let t = &reply["targetInfo"];
        if t["targetId"] != target || t["type"] != "page" {
            return Err(LOST);
        }
        let url = t["url"].as_str().ok_or(LOST)?;
        if site.contains(url) {
            break;
        }
        if !new_page || !matches!(url, "" | "about:blank") || Instant::now() > deadline {
            return Err(LOST);
        }
        thread::sleep(Duration::from_millis(100));
    }
    pipe.command("Target.activateTarget", json!({"targetId":target}))
        .ok_or(LOST)?;
    Ok(Pin {
        draft: draft.into(),
        session: session.into(),
        target,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    struct Stub {
        url: &'static str,
        sent: Vec<String>,
    }
    impl PagePipe for Stub {
        fn command(&mut self, name: &str, args: Value) -> Option<Value> {
            self.sent.push(name.into());
            match name {
                "Target.createTarget" if args["url"] == "https://chatgpt.com/" => {
                    Some(json!({"targetId":"A1"}))
                }
                "Target.getTargetInfo" if args["targetId"] == "A1" => {
                    Some(json!({"targetInfo":{"type":"page","targetId":"A1","url":self.url}}))
                }
                "Target.activateTarget" if args["targetId"] == "A1" => Some(json!({})),
                _ => None,
            }
        }
    }
    #[test]
    fn never_switch_process_draft_or_origin() -> Result<()> {
        let mut pipe = Stub {
            url: "https://chatgpt.com/",
            sent: vec![],
        };
        let pin = pin_page(&mut pipe, None, "draft", "A", true)?;
        assert_eq!(
            pipe.sent,
            [
                "Target.createTarget",
                "Target.getTargetInfo",
                "Target.activateTarget"
            ]
        );
        pipe.sent.clear();
        for (draft, session) in [("draft", "B"), ("draft", "A2"), ("another", "A")] {
            assert!(pin_page(&mut pipe, Some(&pin), draft, session, false).is_err());
        }
        assert!(pipe.sent.is_empty());
        pipe.url = "https://chatgpt.com.evil.invalid/";
        assert!(pin_page(&mut pipe, Some(&pin), "draft", "A", false).is_err());
        assert_eq!(pipe.sent, ["Target.getTargetInfo"]);
        pipe.url = "https://chatgpt.com/c/123";
        pin_page(&mut pipe, Some(&pin), "draft", "A", false)?;
        assert_eq!(
            pipe.sent.last().map(String::as_str),
            Some("Target.activateTarget")
        );
        Ok(())
    }
}
