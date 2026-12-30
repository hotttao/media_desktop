//! Window-local navigation. Profile IDs, never list positions, identify a selection.
use profile_client::{Phase, Profile};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Page {
    #[default]
    Browser,
    Images,
    Accounts,
    Network,
    Help,
    Service,
}
impl Page {
    pub fn title(self) -> &'static str {
        match self {
            Self::Browser => "浏览器管理",
            Self::Images => "ChatGPT 生图",
            Self::Accounts => "站点账号",
            Self::Network => "网络代理",
            Self::Help => "使用帮助",
            Self::Service => "本机服务",
        }
    }
}

#[derive(Default)]
pub(super) struct Workspace {
    pub page: Page,
    pub images_origin: Page,
    pub selected: Option<String>,
    pub query: String,
    pub node_query: String,
    pub running_only: bool,
    pub collapsed: bool,
    pub info: bool,
    pub compact: bool,
    pub copied: bool,
}

impl Workspace {
    pub fn matches(&self, p: &Profile) -> bool {
        let q = self.query.trim().trim_start_matches('#').to_lowercase();
        (!self.running_only || p.phase == Phase::Running)
            && (q.is_empty()
                || p.display_name.to_lowercase().contains(&q)
                || p.profile_id.starts_with(&q))
    }

    pub fn focus(&mut self, id: String) {
        self.page = Page::Browser;
        self.query.clear();
        self.running_only = false;
        self.select(id);
    }

    pub fn select(&mut self, id: String) {
        self.selected = Some(id);
        self.info = false;
        self.copied = false;
    }

    pub fn reconcile(&mut self, items: &[Profile]) {
        if items
            .iter()
            .any(|p| self.selected.as_ref() == Some(&p.profile_id) && self.matches(p))
        {
            return;
        }
        self.selected = items
            .iter()
            .find(|p| self.matches(p))
            .map(|p| p.profile_id.clone());
        self.info = false;
        self.copied = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use profile_client::Proxy;
    fn profile(id: &str, name: &str) -> Profile {
        Profile {
            profile_id: id.into(),
            display_name: name.into(),
            revision: 1,
            phase: Phase::Stopped,
            proxy: Proxy::Direct,
            session_id: None,
            shortcuts: profile_client::default_shortcuts(),
            extensions: profile_client::Extensions::default(),
            engine: profile_client::BrowserEngine::Unknown,
            proxy_failure: None,
            extension_state: profile_client::ExtensionState::Off,
        }
    }
    #[test]
    fn selection_follows_identity_even_for_equal_names_and_reordering() {
        let mut ws = Workspace::default();
        let a = profile("a", "同名");
        let mut b = profile("b", "同名");
        ws.reconcile(&[a.clone(), b.clone()]);
        assert_eq!(ws.selected.as_deref(), Some("a"));
        ws.select("b".into());
        b.display_name = "新名称".into();
        ws.reconcile(&[b, a.clone()]);
        assert_eq!(ws.selected.as_deref(), Some("b"));
        ws.info = true;
        ws.reconcile(&[a]);
        assert!(!ws.info);
        assert_eq!(ws.selected.as_deref(), Some("a"));
        ws.reconcile(&[]);
        assert!(ws.selected.is_none());
    }
    #[test]
    fn filtering_never_exposes_an_unlisted_target_and_create_resets_filters() {
        let mut ws = Workspace::default();
        let mut items = [profile("a12", "A 甲"), profile("b12", "B 乙")];
        items[1].phase = Phase::Running;
        ws.query = "  b 乙 ".into();
        ws.reconcile(&items);
        assert_eq!(ws.selected.as_deref(), Some("b12"));
        ws.query = "#A1".into();
        ws.reconcile(&items);
        assert_eq!(ws.selected.as_deref(), Some("a12"));
        ws.running_only = true;
        ws.reconcile(&items);
        assert!(ws.selected.is_none());
        ws.focus("a12".into());
        ws.reconcile(&items);
        assert!(ws.query.is_empty() && !ws.running_only);
        assert_eq!(ws.selected.as_deref(), Some("a12"));
    }
}
