use super::pipe::Chrome;
use account_verification::Observation;
use ring::digest::{SHA256, digest};
use serde_json::json;

#[derive(Clone, Copy)]
pub(super) struct Site {
    pub key: &'static str,
    pub host: &'static str,
    pub origin: &'static str,
    pub home: &'static str,
}

impl Site {
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "chatgpt" => Some(Self {
                key: "chatgpt",
                host: "chatgpt.com",
                origin: "https://chatgpt.com",
                home: "https://chatgpt.com/",
            }),
            "doubao" => Some(Self {
                key: "doubao",
                host: "www.doubao.com",
                origin: "https://www.doubao.com",
                home: "https://www.doubao.com/chat/",
            }),
            "extensions" => Some(Self {
                key: "extensions",
                host: "extensions",
                origin: "chrome://extensions",
                home: "chrome://extensions/",
            }),
            "douyin" => Some(Self {
                key: "douyin",
                host: "www.douyin.com",
                origin: "https://www.douyin.com",
                home: "https://www.douyin.com/",
            }),
            "xiaohongshu" => Some(Self {
                key: "xiaohongshu",
                host: "www.xiaohongshu.com",
                origin: "https://www.xiaohongshu.com",
                home: "https://www.xiaohongshu.com/explore",
            }),
            "kuaishou" => Some(Self {
                key: "kuaishou",
                host: "www.kuaishou.com",
                origin: "https://www.kuaishou.com",
                home: "https://www.kuaishou.com/",
            }),
            "bilibili" => Some(Self {
                key: "bilibili",
                host: "www.bilibili.com",
                origin: "https://www.bilibili.com",
                home: "https://www.bilibili.com/",
            }),
            "weibo" => Some(Self {
                key: "weibo",
                host: "weibo.com",
                origin: "https://weibo.com",
                home: "https://weibo.com/",
            }),
            "tieba" => Some(Self {
                key: "tieba",
                host: "tieba.baidu.com",
                origin: "https://tieba.baidu.com",
                home: "https://tieba.baidu.com/",
            }),
            "zhihu" => Some(Self {
                key: "zhihu",
                host: "www.zhihu.com",
                origin: "https://www.zhihu.com",
                home: "https://www.zhihu.com/",
            }),
            "muse" => Some(Self {
                key: "muse",
                host: "muse.ai",
                origin: "https://muse.ai",
                home: "https://muse.ai/",
            }),
            _ => None,
        }
    }

    pub fn url(self) -> &'static str {
        self.home
    }

    pub fn contains(self, url: &str) -> bool {
        url.strip_prefix(self.origin)
            .is_some_and(|tail| tail.starts_with('/') || tail.is_empty())
    }

    // A display name, an avatar or absence of a login button is never proof.
    // Check the top-level origin again inside an isolated execution world to
    // guard against navigation between enumeration and evaluation.
    pub fn observe(self, chrome: &mut Chrome) -> Option<Observation> {
        if !matches!(self.key, "doubao" | "muse") {
            return None;
        }
        let pages = chrome.pages(self)?;
        let [id] = pages.as_slice() else { return None };
        let target = chrome.request(
            "Target.attachToTarget",
            json!({"targetId":id,"flatten":true}),
            None,
        )?;
        let sid = target["sessionId"].as_str()?;
        let result = self.read(chrome, sid);
        let _ = chrome.request("Target.detachFromTarget", json!({"sessionId":sid}), None);
        result
    }

    fn read(self, chrome: &mut Chrome, sid: &str) -> Option<Observation> {
        let session = Some(sid);
        let tree = chrome.request("Page.getFrameTree", json!({}), session)?;
        let frame = &tree["frameTree"]["frame"];
        if !self.contains(frame["url"].as_str()?) {
            return None;
        }
        let world = chrome.request(
            "Page.createIsolatedWorld",
            json!({"frameId":frame["id"],"worldName":"media-desktop-readonly"}),
            session,
        )?;
        let expression = include_str!("identity.js").replace("__TRUSTED_ORIGIN__", self.origin);
        let observed=chrome.request("Runtime.evaluate",json!({"contextId":world["executionContextId"],"expression":expression,"returnByValue":true,"timeout":500}),session)?;
        let value = observed["result"]["value"].as_str()?;
        if value == "signed_out" {
            return Some(Observation::SignedOut);
        }
        let subject = value.strip_prefix("id:")?;
        if !(5..=96).contains(&subject.len())
            || !subject
                .bytes()
                .all(|x| x.is_ascii_alphanumeric() || matches!(x, b'_' | b'-'))
        {
            return None;
        }
        let hash = digest(&SHA256, format!("{}\0{}", self.key, subject).as_bytes());
        let subject_ref = hash.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        Some(Observation::Matched {
            subject_ref,
            masked_label: format!("账号 ID ····{}", &subject[subject.len() - 4..]),
        })
    }
}
