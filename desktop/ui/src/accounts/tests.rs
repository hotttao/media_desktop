use super::*;
use Site::{Doubao, Muse};
use profile_client::Proxy;

fn profile() -> Profile {
    Profile {
        profile_id: "p".into(),
        display_name: "A".into(),
        revision: 3,
        proxy: Proxy::Direct,
        phase: Phase::Running,
        session_id: Some("now".into()),
        extensions: profile_client::Extensions::default(),
        shortcuts: profile_client::default_shortcuts(),
        engine: profile_client::BrowserEngine::Unknown,
        proxy_failure: None,
        extension_state: profile_client::ExtensionState::Off,
    }
}

fn account(site: Site) -> SiteAccount {
    SiteAccount {
        profile_id: "p".into(),
        account_id: site.key().into(),
        site_key: site.key().into(),
        revision: 1,
        revoked: false,
        observed_session_id: "now".into(),
        last_observation: Observation::Matched,
        observed_at_ms: 1,
    }
}

fn candidate() -> Reply {
    Reply::Inspected(
        Doubao,
        "now".into(),
        Ok(Candidate {
            observation_ref: "ref".into(),
            masked_label: "甲***".into(),
        }),
    )
}

struct Window {
    ui: Accounts,
    p: Profile,
}

impl Window {
    fn new(items: Vec<SiteAccount>) -> Self {
        let mut w = Self {
            ui: Accounts::default(),
            p: profile(),
        };
        let show = w.request(Action::Show("p".into()));
        w.reply(show.serial, Reply::Listed(Ok(items)));
        w
    }
    fn send(&mut self, action: Action) -> Option<Request> {
        self.ui.update(action, std::slice::from_ref(&self.p))
    }
    fn request(&mut self, action: Action) -> Request {
        let Some(req) = self.send(action) else {
            panic!("missing account request")
        };
        req
    }
    fn reply(&mut self, serial: u64, reply: Reply) {
        assert!(
            self.send(Action::Received("p".into(), serial, reply))
                .is_none()
        );
    }
    fn list(&self) -> &AccountList {
        &self.ui.lists["p"]
    }
    fn step(&self) -> &Step {
        let Some(dialog) = self.ui.dialog.as_ref() else {
            panic!("missing dialog")
        };
        &dialog.step
    }
}

#[test]
fn inspect_confirmation_and_timeout_reconciliation_keep_the_original_identity() {
    let mut w = Window::new(vec![]);
    assert!(w.send(Action::Confirm).is_none());
    let inspect = w.request(Action::Inspect(Doubao));
    assert!(matches!(inspect.call,Call::Inspect(Doubao,session) if session=="now"));
    assert!(w.send(Action::Inspect(Doubao)).is_none());
    w.reply(inspect.serial, candidate());
    assert!(matches!(w.step(), Step::Candidate(Doubao, _, _)));
    assert!(w.list().find(Doubao).is_none());
    let bind = w.request(Action::Confirm);
    let Call::Bind(target, reference) = bind.call else {
        panic!("expected bind")
    };
    assert_eq!(reference, "ref");
    let id = target.id.clone();
    assert!(w.send(Action::Confirm).is_none());
    let read = w.request(Action::Received(
        "p".into(),
        bind.serial,
        Reply::Changed(target, Err(ClientError::Timeout)),
    ));
    let Call::Get(lookup) = read.call else {
        panic!("expected binding lookup")
    };
    assert_eq!(lookup.id, id);
    w.reply(
        read.serial,
        Reply::Changed(lookup, Err(ClientError::Unavailable)),
    );
    assert!(w.send(Action::Inspect(Doubao)).is_none());
    let retry = w.request(Action::Reload);
    let Call::Get(lookup) = retry.call else {
        panic!("must retry read, never bind")
    };
    assert_eq!(lookup.id, id);
    let mut saved = account(Doubao);
    saved.account_id = id;
    w.reply(retry.serial, Reply::Changed(lookup, Ok(saved.clone())));
    assert_eq!(w.list().find(Doubao), Some(&saved));
    assert!(w.send(Action::Inspect(Doubao)).is_none());
}

#[test]
fn cancelled_unavailable_or_previous_session_candidates_cannot_be_bound() {
    let mut w = Window::new(vec![]);
    let inspect = w.request(Action::Inspect(Doubao));
    w.reply(inspect.serial, candidate());
    assert!(w.send(Action::Cancel).is_none());
    assert!(w.send(Action::Confirm).is_none());
    let inspect = w.request(Action::Inspect(Doubao));
    w.reply(
        inspect.serial,
        Reply::Inspected(Doubao, "now".into(), Err(ClientError::Precondition)),
    );
    assert!(matches!(w.step(), Step::Warning(_)));
    assert!(w.send(Action::Confirm).is_none());
    let inspect = w.request(Action::Inspect(Doubao));
    w.reply(inspect.serial, candidate());
    w.p.session_id = Some("replacement".into());
    assert!(w.ui.sync(std::slice::from_ref(&w.p)).is_empty());
    assert!(matches!(w.step(), Step::Warning(_)));
    assert!(w.send(Action::Confirm).is_none());
}

#[test]
fn mismatch_unknown_and_signed_out_keep_the_bound_account_and_session_changes_require_review() {
    let mut original = account(Doubao);
    let mut w = Window::new(vec![original.clone()]);
    assert_eq!(w.list().status(&w.p, Doubao), "上次匹配");
    for (observation, label) in [
        (Observation::Mismatch, "身份不符"),
        (Observation::Unknown, "无法确认"),
        (Observation::SignedOut, "未登录"),
    ] {
        let req = w.request(Action::Verify(Doubao));
        let Call::Verify(target, session) = req.call else {
            panic!("expected verification")
        };
        assert_eq!(session, "now");
        assert_eq!(target.id, original.account_id);
        assert_eq!(target.revision, original.revision);
        original.revision += 1;
        original.last_observation = observation;
        w.reply(req.serial, Reply::Changed(target, Ok(original.clone())));
        assert_eq!(w.list().status(&w.p, Doubao), label);
        assert!(w.send(Action::Inspect(Doubao)).is_none());
    }
    w.p.session_id = Some("new".into());
    assert_eq!(w.list().status(&w.p, Doubao), "待复核");
}

#[test]
fn failed_verification_never_shows_the_previous_match_as_current() {
    let mut w = Window::new(vec![account(Doubao)]);
    let req = w.request(Action::Verify(Doubao));
    let Call::Verify(target, _) = req.call else {
        panic!("expected verification")
    };
    w.reply(
        req.serial,
        Reply::Changed(target, Err(ClientError::Internal)),
    );
    assert_eq!(w.list().status(&w.p, Doubao), "待复核");
    let req = w.request(Action::Reload);
    w.reply(req.serial, Reply::Listed(Ok(vec![account(Doubao)])));
    assert_eq!(w.list().status(&w.p, Doubao), "待复核");
}

#[test]
fn unbind_is_explicit_only_when_stopped_and_preserves_other_sites() {
    let mut w = Window::new(vec![account(Doubao), account(Muse)]);
    assert!(w.send(Action::Remove(Doubao)).is_none());
    assert!(w.send(Action::Confirm).is_none());
    w.p.session_id = None;
    w.p.phase = Phase::Stopped;
    assert!(w.send(Action::Verify(Doubao)).is_none());
    assert!(w.send(Action::Remove(Doubao)).is_none());
    assert!(matches!(w.step(), Step::Remove(_)));
    let req = w.request(Action::Confirm);
    let Call::Unbind(target) = req.call else {
        panic!("expected unbind")
    };
    let mut removed = account(Doubao);
    removed.revision += 1;
    removed.revoked = true;
    w.reply(req.serial, Reply::Changed(target, Ok(removed)));
    assert!(w.list().find(Doubao).is_none());
    assert_eq!(w.list().find(Muse), Some(&account(Muse)));
}

#[test]
fn old_summary_cannot_replace_reopened_details_and_failure_is_not_empty() {
    let mut w = Window {
        ui: Accounts::default(),
        p: profile(),
    };
    let requests = w.ui.sync(std::slice::from_ref(&w.p));
    let show = w.request(Action::Show("p".into()));
    w.reply(requests[0].serial, Reply::Listed(Ok(vec![account(Doubao)])));
    assert!(w.list().busy());
    w.reply(show.serial, Reply::Listed(Err(ClientError::Unavailable)));
    assert!(w.list().failed);
    assert!(w.send(Action::Inspect(Doubao)).is_none());
}
