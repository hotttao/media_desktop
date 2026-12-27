//! The only browser operations available to the queue are fixed at build time.
use super::{Browsers, Chrome, Directory, ProfileService, Site};
use base64::{Engine, engine::general_purpose::STANDARD};
use browser_lifecycle::Lifecycle;
use profile_service::{NodeCatalog, Phase};
use serde_json::{Value, json};
use std::{
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, &'static str>;
const UNAVAILABLE: &str = "browser_unavailable";
const UNKNOWN: &str = "result_unknown";
const SCRIPT: &str = concat!(
    include_str!("../../extension/muse-page.js"),
    "\n",
    include_str!("../../extension/muse.js"),
    "\n",
    include_str!("muse.js")
);

pub(crate) fn render(
    id: &str,
    token: &str,
    images: Vec<Value>,
    prompt: &str,
    mut guard: impl FnMut(bool) -> bool,
) -> Result<Vec<u8>> {
    let root = crate::config::data_root().map_err(|_| UNAVAILABLE)?;
    let db = crate::config::prepare(&root).map_err(|_| UNAVAILABLE)?;
    let nodes = Arc::new(Directory::new(root.clone()));
    let store = profile_repo::SqliteProfiles::open(&db).map_err(|_| UNAVAILABLE)?;
    let service = Arc::new(ProfileService::with_catalog(Arc::new(store), nodes.clone()));
    let current = service.get(id).map_err(|_| UNAVAILABLE)?;
    if current.phase != Phase::Stopped {
        return Err(UNAVAILABLE);
    }
    nodes.refresh().map_err(|_| UNAVAILABLE)?;
    if !guard(false) {
        return Err(UNAVAILABLE);
    }
    let driver = Arc::new(Browsers::new(root, nodes, service.clone()));
    let life = Lifecycle::new(service.clone(), driver.clone());
    let started = life
        .start(id, current.revision, "muse")
        .map_err(|_| UNAVAILABLE)?;
    let deadline = Instant::now() + Duration::from_secs(50);
    loop {
        if !guard(false) || Instant::now() >= deadline {
            return Err(UNAVAILABLE);
        }
        match service.get(id).map_err(|_| UNAVAILABLE)?.phase {
            Phase::Running => break,
            Phase::Starting => thread::sleep(Duration::from_millis(200)),
            _ => return Err(UNAVAILABLE),
        }
    }
    let owned = driver.owned(&started).ok_or(UNAVAILABLE)?;
    let mut lock = owned.browser.lock().map_err(|_| UNAVAILABLE)?;
    let chrome = lock.as_mut().ok_or(UNAVAILABLE)?;
    let mut page = Page::attach(chrome, &mut guard)?;
    let deadline = Instant::now() + Duration::from_secs(65);
    loop {
        if !guard(false) || Instant::now() >= deadline {
            return Err(UNAVAILABLE);
        }
        if page.evaluate("check", &Value::Null)?["ready"] == true {
            break;
        }
        thread::sleep(Duration::from_millis(600));
    }
    if !guard(true) {
        return Err(UNAVAILABLE);
    }
    let data = json!({"token":token,"images":images,"prompt":prompt});
    if page.evaluate("prepare", &data)?["ready"] != true {
        return Err("upload_unknown");
    }
    let limit = Instant::now() + Duration::from_secs(40);
    loop {
        if Instant::now() >= limit || !guard(true) {
            return Err("upload_unknown");
        }
        if page.evaluate("send", &Value::Null)?["sent"] == true {
            break;
        }
        thread::sleep(Duration::from_secs(2));
    }
    let until = Instant::now() + Duration::from_secs(600);
    loop {
        if Instant::now() >= until || !guard(false) {
            return Err(UNKNOWN);
        }
        thread::sleep(Duration::from_secs(3));
        let result = page.evaluate("poll", &Value::Null)?;
        if let Some(size) = result["bytes"]
            .as_u64()
            .filter(|n| (32..=33_554_432).contains(n))
        {
            let mut file = Vec::with_capacity(size as usize);
            while file.len() < size as usize {
                if !guard(false) {
                    return Err(UNKNOWN);
                }
                let part = page.evaluate("chunk", &json!({"start":file.len()}))?;
                let bytes = STANDARD
                    .decode(part["content"].as_str().ok_or(UNKNOWN)?)
                    .map_err(|_| UNKNOWN)?;
                if bytes.len() != (size as usize - file.len()).min(524288) {
                    return Err(UNKNOWN);
                }
                file.extend(bytes);
            }
            if &file[4..8] != b"ftyp" || result["sha256"] != crate::catalog::hash(&file) {
                return Err("delivery_unknown");
            }
            return Ok(file);
        }
    }
}

struct Page<'a> {
    browser: &'a mut Chrome,
    sid: String,
    context: Value,
}
impl<'a> Page<'a> {
    fn attach(browser: &'a mut Chrome, guard: &mut impl FnMut(bool) -> bool) -> Result<Self> {
        let site = Site::from_key("muse").ok_or(UNAVAILABLE)?;
        let until = Instant::now() + Duration::from_secs(70);
        loop {
            if Instant::now() >= until || browser.exited() || !guard(false) {
                return Err(UNAVAILABLE);
            }
            thread::sleep(Duration::from_millis(550));
            let Some(pages) = browser.pages(site) else {
                continue;
            };
            if pages.len() > 1 {
                return Err("confirmation_required");
            }
            let Some(page) = pages.first() else { continue };
            let Some(attached) = browser.request(
                "Target.attachToTarget",
                json!({"targetId":page,"flatten":true}),
                None,
            ) else {
                continue;
            };
            let sid = attached["sessionId"]
                .as_str()
                .ok_or(UNAVAILABLE)?
                .to_string();
            let tree = browser
                .request("Page.getFrameTree", json!({}), Some(&sid))
                .ok_or(UNAVAILABLE)?;
            let frame = &tree["frameTree"]["frame"];
            if !site.contains(frame["url"].as_str().unwrap_or_default()) {
                let _ = browser.request("Target.detachFromTarget", json!({"sessionId":sid}), None);
                continue;
            }
            let world = browser
                .request(
                    "Page.createIsolatedWorld",
                    json!({"frameId":frame["id"],"worldName":"media-workflow-muse"}),
                    Some(&sid),
                )
                .ok_or(UNAVAILABLE)?;
            let context = world["executionContextId"].clone();
            if !context.is_number() {
                return Err(UNAVAILABLE);
            }
            let init = browser
                .call(
                    "Runtime.evaluate",
                    json!({
                        "expression":format!("{SCRIPT}\ntrue"),
                        "contextId":context,
                        "returnByValue":true
                    }),
                    Some(&sid),
                    Duration::from_secs(4),
                )
                .ok_or(UNAVAILABLE)?;
            if init["result"]["value"] != true {
                return Err(UNAVAILABLE);
            }
            return Ok(Self {
                browser,
                sid,
                context,
            });
        }
    }
    fn evaluate(&mut self, action: &str, data: &Value) -> Result<Value> {
        let expr = format!("runMuse({}, {})", json!(action), data);
        let reply = self
            .browser
            .call(
                "Runtime.evaluate",
                json!({
                    "expression":expr,
                    "contextId":self.context,
                    "returnByValue":true,
                    "awaitPromise":true,
                    "timeout":12000
                }),
                Some(&self.sid),
                Duration::from_secs(15),
            )
            .ok_or(UNKNOWN)?;
        let result = &reply["result"]["value"];
        if !result.is_object() {
            return Err(UNKNOWN);
        }
        match result["pause"].as_str() {
            Some("payment_required") => Err("payment_required"),
            Some("login_required") => Err("login_required"),
            Some("confirmation_required") => Err("confirmation_required"),
            Some("upload_unknown") => Err("upload_unknown"),
            Some("delivery_unknown") => Err("delivery_unknown"),
            Some(_) => Err(UNKNOWN),
            None => Ok(result.clone()),
        }
    }
}
