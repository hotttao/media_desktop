use super::*;
use profile_client::ExtensionState;

fn item(id: &str, name: &str, revision: i64) -> Profile {
    Profile {
        profile_id: id.into(),
        display_name: name.into(),
        proxy: Proxy::Direct,
        revision,
        phase: Phase::Stopped,
        session_id: None,
        extensions: Extensions::default(),
        shortcuts: profile_client::default_shortcuts(),
        engine: profile_client::BrowserEngine::Unknown,
        proxy_failure: None,
        extension_state: ExtensionState::Off,
    }
}

fn loaded(items: Vec<Profile>) -> Profiles {
    let mut state = Profiles::new(vec![("demo".into(), "演示节点".into())]);
    let request = dispatch(&mut state, Action::Reload);
    local(&mut state, Action::Listed(request.serial, Ok(items)));
    state
}

fn dispatch(state: &mut Profiles, action: Action) -> Request {
    let Some(request) = state.update(action) else {
        panic!("expected RPC")
    };
    request
}

fn local(state: &mut Profiles, action: Action) {
    assert!(state.update(action).is_none(), "unexpected RPC");
}

fn draft(state: &Profiles) -> &Form {
    let Some(form) = state.form.as_ref() else {
        panic!("no draft")
    };
    form
}

#[test]
fn failure_is_not_an_empty_list_and_retry_preserves_the_last_good_list() {
    let mut state = Profiles::new(vec![]);
    let req = dispatch(&mut state, Action::Reload);
    local(&mut state, Action::Reload);
    local(
        &mut state,
        Action::Listed(req.serial, Err(ClientError::Unavailable)),
    );
    local(&mut state, Action::New);
    assert!(!state.loaded && state.form.is_none());
    let req = dispatch(&mut state, Action::Reload);
    let a = item("a", "原配置", 1);
    local(&mut state, Action::Listed(req.serial, Ok(vec![a.clone()])));
    let req = dispatch(&mut state, Action::Reload);
    local(
        &mut state,
        Action::Listed(req.serial, Err(ClientError::Timeout)),
    );
    assert!(state.loaded);
    assert_eq!(state.items, [a]);
    assert_eq!(state.list_error, Some(ClientError::Timeout));
}

#[test]
fn empty_list_create_validates_unicode_and_repeated_clicks_cannot_duplicate_a_write() {
    let mut state = loaded(vec![]);
    assert!(state.loaded && state.items.is_empty());
    local(&mut state, Action::New);
    let id = draft(&state).id.clone();
    local(&mut state, Action::New);
    for invalid in ["  ".into(), "a\0b".into(), "甲".repeat(81)] {
        local(&mut state, Action::Rename(invalid));
        local(&mut state, Action::Submit);
    }
    let name = "新".repeat(80);
    local(&mut state, Action::Rename(format!(" {name} ")));
    let req = dispatch(&mut state, Action::Submit);
    assert!(matches!(req.call, Call::Write(f) if f.id == id && f.mode == Mode::Create));
    for ignored in [
        Action::Submit,
        Action::Cancel,
        Action::Rename("B".into()),
        Action::New,
        Action::Reload,
    ] {
        local(&mut state, ignored);
    }
    assert_eq!(draft(&state).name.trim(), name);
    let saved = item(&id, &name, 1);
    local(&mut state, Action::Snapshot(req.serial, Ok(saved.clone())));
    local(&mut state, Action::Submit);
    assert_eq!(state.items, [saved]);
    assert!(state.form.is_none());
    local(&mut state, Action::New);
    assert_ne!(draft(&state).id, id);
}

#[test]
fn extension_switches_are_independent_and_scoped_to_the_saved_browser() {
    let mut state = loaded(vec![item("old", "旧配置", 1)]);
    local(&mut state, Action::New);
    let id = draft(&state).id.clone();
    assert_eq!(draft(&state).extensions, Extensions::default());
    local(&mut state, Action::Rename("A".into()));
    local(&mut state, Action::CookieBridge(true));
    assert!(!draft(&state).extensions.side_panel);
    local(&mut state, Action::SidePanel(true));
    let both = Extensions {
        side_panel: true,
        cookie_bridge: true,
    };
    let create = dispatch(&mut state, Action::Submit);
    assert!(matches!(create.call, Call::Write(f) if f.extensions == both));
    local(&mut state, Action::SidePanel(false));
    local(&mut state, Action::CookieBridge(false));
    assert_eq!(draft(&state).extensions, both);
    let mut saved = item(&id, "A", 1);
    saved.extensions = both;
    saved.extension_state = ExtensionState::Pending;
    local(&mut state, Action::Snapshot(create.serial, Ok(saved)));
    assert!(state.form.is_none());
    local(&mut state, Action::Edit(id.clone()));
    assert_eq!(draft(&state).extensions, both);
    local(&mut state, Action::CookieBridge(false));
    local(&mut state, Action::Cancel);
    local(&mut state, Action::Edit(id.clone()));
    assert_eq!(draft(&state).extensions, both);
    local(&mut state, Action::CookieBridge(false));
    let edit = dispatch(&mut state, Action::Submit);
    assert!(
        matches!(edit.call, Call::Write(f) if f.mode == Mode::Edit(1)
        && f.extensions.side_panel && !f.extensions.cookie_bridge)
    );
    let mut changed = item(&id, "A", 2);
    changed.extensions.side_panel = true;
    changed.extension_state = ExtensionState::Pending;
    local(&mut state, Action::Snapshot(edit.serial, Ok(changed)));
    local(&mut state, Action::Edit("old".into()));
    assert_eq!(draft(&state).extensions, Extensions::default());
    local(&mut state, Action::Cancel);
    local(&mut state, Action::New);
    assert_eq!(draft(&state).extensions, Extensions::default());
}

#[test]
fn lost_reply_with_different_extensions_requires_review_before_rebase() {
    let mut state = loaded(vec![item("a", "A", 1)]);
    local(&mut state, Action::Edit("a".into()));
    local(&mut state, Action::CookieBridge(true));
    let write = dispatch(&mut state, Action::Submit);
    let read = dispatch(
        &mut state,
        Action::Snapshot(write.serial, Err(ClientError::Timeout)),
    );
    local(
        &mut state,
        Action::Snapshot(read.serial, Ok(item("a", "A", 2))),
    );
    assert_eq!(draft(&state).issue, Some(Issue::Review));
    assert!(draft(&state).extensions.cookie_bridge);
    local(&mut state, Action::Submit);
    local(&mut state, Action::UseLatest);
    let retry = dispatch(&mut state, Action::Submit);
    assert!(
        matches!(retry.call, Call::Write(f) if f.mode == Mode::Edit(2)
        && f.extensions.cookie_bridge)
    );
}

#[test]
fn login_shortcuts_require_cookie_bridge_and_allow_manual_use_if_loading_failed() {
    let mut p = item("a", "A", 1);
    p.extensions.side_panel = true;
    p.extension_state = ExtensionState::Pending;
    let mut state = loaded(vec![p]);
    for (site, key) in [
        (Destination::Douyin, "douyin"),
        (Destination::Xiaohongshu, "xiaohongshu"),
        (Destination::Kuaishou, "kuaishou"),
        (Destination::Bilibili, "bilibili"),
        (Destination::Weibo, "weibo"),
        (Destination::Tieba, "tieba"),
        (Destination::Zhihu, "zhihu"),
    ] {
        let open = Action::Browser("a".into(), 1, Some(site));
        local(&mut state, open);
        let mut running = active("b", Phase::Running, 3);
        running.extensions.cookie_bridge = true;
        running.extension_state = ExtensionState::Unavailable;
        let mut enabled = loaded(vec![running.clone()]);
        let open = Action::Browser("b".into(), 3, Some(site));
        let request = dispatch(&mut enabled, open.clone());
        assert!(matches!(request.call, Call::Browser(p, Some(destination))
            if p == running && destination.key() == key));
        local(&mut enabled, open);
    }
}

#[test]
fn stale_node_reference_requires_explicit_repair() {
    let mut a = item("a", "A", 1);
    a.proxy = Proxy::Clash("gone".into());
    let mut state = loaded(vec![a.clone()]);
    state.nodes.clear();
    local(&mut state, Action::Edit("a".into()));
    assert_eq!(draft(&state).proxy, a.proxy);
    local(&mut state, Action::Submit);
    local(&mut state, Action::Select(Proxy::Direct));
    let req = dispatch(&mut state, Action::Submit);
    assert!(
        matches!(req.call, Call::Write(f) if f.proxy == Proxy::Direct && f.mode == Mode::Edit(1))
    );
}

#[test]
fn conflict_requires_reread_and_explicit_acceptance_before_writing_a_new_revision() {
    let mut state = loaded(vec![item("a", "旧", 1)]);
    let node = Proxy::Clash("demo".into());
    local(&mut state, Action::Edit("a".into()));
    local(&mut state, Action::Rename("草稿".into()));
    local(&mut state, Action::Select(node.clone()));
    let req = dispatch(&mut state, Action::Submit);
    local(
        &mut state,
        Action::Snapshot(req.serial, Err(ClientError::Conflict)),
    );
    local(&mut state, Action::Submit);
    let first = dispatch(&mut state, Action::Read);
    local(&mut state, Action::Read);
    local(
        &mut state,
        Action::Snapshot(first.serial, Err(ClientError::Timeout)),
    );
    local(&mut state, Action::Submit);
    let read = dispatch(&mut state, Action::Read);
    local(
        &mut state,
        Action::Snapshot(first.serial, Ok(item("a", "迟到", 7))),
    );
    assert!(state.reading());
    let newer = item("a", "其他窗口", 2);
    local(&mut state, Action::Snapshot(read.serial, Ok(newer.clone())));
    assert_eq!(state.items, [newer]);
    assert_eq!(draft(&state).name, "草稿");
    assert_eq!(draft(&state).proxy, node);
    assert_eq!(draft(&state).mode, Mode::Edit(1));
    assert_eq!(draft(&state).issue, Some(Issue::Review));
    local(&mut state, Action::Submit);
    local(&mut state, Action::UseLatest);
    let write = dispatch(&mut state, Action::Submit);
    assert!(
        matches!(write.call, Call::Write(f) if f.mode == Mode::Edit(2) && f.name == "草稿" && f.proxy == node)
    );
}

#[test]
fn old_list_and_write_results_cannot_overwrite_a_draft_or_a_newer_save() {
    let mut state = loaded(vec![item("a", "A", 1)]);
    let list = dispatch(&mut state, Action::Reload);
    local(&mut state, Action::Edit("a".into()));
    local(&mut state, Action::Rename("B".into()));
    local(&mut state, Action::Listed(list.serial, Ok(vec![])));
    assert_eq!(draft(&state).name, "B");
    let old = dispatch(&mut state, Action::Submit);
    local(
        &mut state,
        Action::Snapshot(old.serial, Err(ClientError::Unavailable)),
    );
    let req = dispatch(&mut state, Action::Submit);
    local(
        &mut state,
        Action::Snapshot(old.serial, Ok(item("a", "旧提交", 2))),
    );
    assert!(state.busy());
    let saved = item("a", "B", 2);
    local(&mut state, Action::Snapshot(req.serial, Ok(saved.clone())));
    let next = dispatch(&mut state, Action::Reload);
    local(&mut state, Action::Listed(list.serial, Ok(vec![])));
    assert!(state.busy());
    local(
        &mut state,
        Action::Listed(next.serial, Ok(vec![item("a", "A", 1)])),
    );
    assert_eq!(state.items, [saved]);
}

#[test]
fn wrong_id_or_older_version_cannot_replace_a_snapshot() {
    let a = item("a", "A", 5);
    let mut state = loaded(vec![a.clone()]);
    local(&mut state, Action::Edit("a".into()));
    let req = dispatch(&mut state, Action::Submit);
    local(
        &mut state,
        Action::Snapshot(req.serial, Ok(item("b", "A", 6))),
    );
    let req = dispatch(&mut state, Action::Read);
    local(
        &mut state,
        Action::Snapshot(req.serial, Ok(item("a", "A", 3))),
    );
    assert_eq!(state.items, [a]);
    assert_eq!(draft(&state).mode, Mode::Edit(5));
    local(&mut state, Action::Submit);
}

#[test]
fn timeout_and_duplicate_id_check_the_original_id_before_any_manual_retry() {
    let mut state = loaded(vec![]);
    local(&mut state, Action::New);
    local(&mut state, Action::Rename("A".into()));
    let id = draft(&state).id.clone();
    let write = dispatch(&mut state, Action::Submit);
    let read = dispatch(
        &mut state,
        Action::Snapshot(write.serial, Err(ClientError::Timeout)),
    );
    assert!(matches!(read.call, Call::Get(key) if key == id));
    local(&mut state, Action::Submit);
    local(
        &mut state,
        Action::Snapshot(read.serial, Err(ClientError::NotFound)),
    );
    let retry = dispatch(&mut state, Action::Submit);
    assert!(matches!(retry.call, Call::Write(f) if f.id == id));
    let check = dispatch(
        &mut state,
        Action::Snapshot(retry.serial, Err(ClientError::AlreadyExists)),
    );
    assert!(matches!(check.call, Call::Get(key) if key == id));
    let saved = item(&id, "A", 1);
    local(
        &mut state,
        Action::Snapshot(check.serial, Ok(saved.clone())),
    );
    assert_eq!(state.items, [saved]);
    assert!(state.form.is_none());
}

#[test]
fn lost_update_reply_does_not_implicitly_rebase() {
    let mut state = loaded(vec![item("a", "A", 1)]);
    local(&mut state, Action::Edit("a".into()));
    local(&mut state, Action::Rename("B".into()));
    let write = dispatch(&mut state, Action::Submit);
    let read = dispatch(
        &mut state,
        Action::Snapshot(write.serial, Err(ClientError::Timeout)),
    );
    assert!(matches!(read.call, Call::Get(key) if key == "a"));
    local(
        &mut state,
        Action::Snapshot(read.serial, Ok(item("a", "C", 2))),
    );
    local(&mut state, Action::Submit);
    assert_eq!(draft(&state).name, "B");
    assert_eq!(draft(&state).mode, Mode::Edit(1));
}

#[test]
fn retiring_requires_confirmation_and_only_removes_the_matching_id() {
    let mut state = loaded(vec![item("a", "重名", 1), item("b", "重名", 1)]);
    local(&mut state, Action::Retire("a".into()));
    local(&mut state, Action::Cancel);
    assert_eq!(state.items.len(), 2);
    local(&mut state, Action::Retire("a".into()));
    let write = dispatch(&mut state, Action::Submit);
    assert!(matches!(write.call, Call::Write(f) if f.mode == Mode::Retire(1) && f.id == "a"));
    local(
        &mut state,
        Action::Snapshot(write.serial, Err(ClientError::Precondition)),
    );
    assert_eq!(state.items.len(), 2);
    let retry = dispatch(&mut state, Action::Submit);
    let read = dispatch(
        &mut state,
        Action::Snapshot(retry.serial, Err(ClientError::Timeout)),
    );
    let mut retired = item("a", "重名", 2);
    retired.phase = Phase::Retired;
    local(&mut state, Action::Snapshot(read.serial, Ok(retired)));
    assert_eq!(state.items, [item("b", "重名", 1)]);
    assert!(state.form.is_none());
}

#[test]
fn running_profiles_cannot_be_modified_or_retired() {
    let mut running = item("a", "A", 2);
    running.phase = Phase::Running;
    running.session_id = Some("s".to_owned());
    let mut state = loaded(vec![running]);
    local(&mut state, Action::Edit("a".into()));
    local(&mut state, Action::Retire("a".into()));
    assert!(state.form.is_none());
}

#[test]
fn identical_changes_by_another_window_still_leave_the_conflicting_draft_open() {
    let mut state = loaded(vec![item("a", "A", 1)]);
    local(&mut state, Action::Edit("a".into()));
    local(&mut state, Action::Rename("B".into()));
    let write = dispatch(&mut state, Action::Submit);
    local(
        &mut state,
        Action::Snapshot(write.serial, Err(ClientError::Conflict)),
    );
    let read = dispatch(&mut state, Action::Read);
    local(
        &mut state,
        Action::Snapshot(read.serial, Ok(item("a", "B", 2))),
    );
    assert_eq!(draft(&state).mode, Mode::Edit(1));
    assert_eq!(draft(&state).issue, Some(Issue::Review));
    local(&mut state, Action::Submit);
}

#[test]
fn verification_failure_only_allows_another_read_or_cancel() {
    let mut state = loaded(vec![item("a", "A", 1)]);
    local(&mut state, Action::Edit("a".into()));
    local(&mut state, Action::Rename("B".into()));
    let write = dispatch(&mut state, Action::Submit);
    let read = dispatch(
        &mut state,
        Action::Snapshot(write.serial, Err(ClientError::Timeout)),
    );
    local(
        &mut state,
        Action::Snapshot(read.serial, Err(ClientError::Unavailable)),
    );
    local(&mut state, Action::Rename("C".into()));
    local(&mut state, Action::Submit);
    assert_eq!(draft(&state).name, "B");
    let retry = dispatch(&mut state, Action::Read);
    assert!(matches!(retry.call, Call::Get(id) if id == "a"));
    local(
        &mut state,
        Action::Snapshot(retry.serial, Ok(item("a", "B", 2))),
    );
    assert!(state.form.is_none());
    assert_eq!(state.items, [item("a", "B", 2)]);
}

fn active(id: &str, phase: Phase, revision: i64) -> Profile {
    let mut p = item(id, id, revision);
    p.phase = phase;
    p.session_id = Some(format!("session-{id}"));
    p
}

#[test]
fn lifecycle_uses_the_current_session_and_does_not_mark_starting_as_ready() {
    let mut state = loaded(vec![item("a", "A", 1)]);
    let open = Action::Browser("a".into(), 1, Some(Destination::Account(Site::Doubao)));
    let start = dispatch(&mut state, open.clone());
    assert!(
        matches!(start.call,Call::Browser(p,Some(Destination::Account(Site::Doubao))) if p.session_id.is_none())
    );
    local(&mut state, open);
    local(&mut state, Action::Edit("a".into()));
    assert!(state.form.is_none());
    local(
        &mut state,
        Action::Outcome(
            "a".into(),
            start.serial,
            Ok(active("a", Phase::Starting, 2)),
        ),
    );
    assert_eq!(state.poll_seconds(), Some(1));
    assert!(!state.can_open(&state.items[0]));
    let poll = dispatch(&mut state, Action::Poll);
    let running = active("a", Phase::Running, 3);
    local(
        &mut state,
        Action::Listed(poll.serial, Ok(vec![running.clone()])),
    );
    assert_eq!(state.poll_seconds(), Some(4));
    let site = dispatch(
        &mut state,
        Action::Browser("a".into(), 3, Some(Destination::Account(Site::Muse))),
    );
    assert!(
        matches!(site.call,Call::Browser(p,Some(Destination::Account(Site::Muse))) if p==running)
    );
    local(
        &mut state,
        Action::Outcome("a".into(), site.serial, Ok(running.clone())),
    );
    local(&mut state, Action::Browser("a".into(), 2, None));
    let stop = dispatch(&mut state, Action::Browser("a".into(), 3, None));
    assert!(matches!(stop.call,Call::Browser(p,None) if p==running));
    local(
        &mut state,
        Action::Outcome("a".into(), stop.serial, Ok(active("a", Phase::Stopping, 4))),
    );
    assert_eq!(state.poll_seconds(), Some(1));
    assert!(!state.can_open(&state.items[0]));
    assert!(!state.can_close(&state.items[0]));
    let poll = dispatch(&mut state, Action::Poll);
    local(
        &mut state,
        Action::Listed(poll.serial, Ok(vec![item("a", "A", 5)])),
    );
    assert_eq!(state.poll_seconds(), None);
    assert!(state.can_open(&state.items[0]));
}

#[test]
fn stale_list_and_duplicate_browser_result_do_not_replace_the_latest_phase() {
    let mut state = loaded(vec![active("a", Phase::Running, 4)]);
    let poll = dispatch(&mut state, Action::Poll);
    let stop = dispatch(&mut state, Action::Browser("a".into(), 4, None));
    let check = dispatch(
        &mut state,
        Action::Outcome("a".into(), stop.serial, Err(ClientError::Timeout)),
    );
    assert!(matches!(check.call,Call::Check(id) if id=="a"));
    local(&mut state, Action::Listed(poll.serial, Ok(vec![])));
    local(
        &mut state,
        Action::Outcome("a".into(), stop.serial, Ok(active("a", Phase::Running, 4))),
    );
    assert!(state.in_flight("a"));
    local(
        &mut state,
        Action::Outcome("a".into(), check.serial, Ok(item("a", "A", 6))),
    );
    assert_eq!(state.items[0].phase, Phase::Stopped);
    assert!(!state.in_flight("a"));
}

#[test]
fn one_browser_timeout_cannot_discard_another_profiles_edit() {
    let mut state = loaded(vec![item("a", "A", 1), item("b", "B", 1)]);
    let open = dispatch(
        &mut state,
        Action::Browser("a".into(), 1, Some(Destination::Account(Site::Doubao))),
    );
    local(&mut state, Action::Edit("b".into()));
    local(&mut state, Action::Rename("草稿".into()));
    let write = dispatch(&mut state, Action::Submit);
    let check = dispatch(
        &mut state,
        Action::Outcome("a".into(), open.serial, Err(ClientError::Timeout)),
    );
    local(
        &mut state,
        Action::Outcome("a".into(), check.serial, Ok(active("a", Phase::Running, 3))),
    );
    local(&mut state, Action::Poll);
    assert_eq!(draft(&state).name, "草稿");
    local(
        &mut state,
        Action::Snapshot(write.serial, Ok(item("b", "草稿", 2))),
    );
    assert!(state.form.is_none());
    assert_eq!(state.poll_seconds(), Some(4));
}

#[test]
fn failure_and_unconfirmed_occupation_are_visible_and_do_not_fall_back_to_direct() {
    let mut broken = item("b", "B", 1);
    broken.proxy = Proxy::Clash("absent".into());
    let mut state = loaded(vec![
        active("a", Phase::Starting, 2),
        broken.clone(),
        active("c", Phase::Uncertain, 3),
    ]);
    let poll = dispatch(&mut state, Action::Poll);
    local(
        &mut state,
        Action::Listed(
            poll.serial,
            Ok(vec![
                item("a", "A", 3),
                broken,
                active("c", Phase::Uncertain, 3),
            ]),
        ),
    );
    assert!(state.browser_error(&state.items[0]).is_some());
    assert!(state.browser_error(&state.items[2]).is_some());
    for id in ["b", "c"] {
        local(
            &mut state,
            Action::Browser(
                id.into(),
                if id == "c" { 3 } else { 1 },
                Some(Destination::Account(Site::Doubao)),
            ),
        );
    }
    local(&mut state, Action::Retire("c".into()));
    assert!(state.form.is_none());
}
#[test]
fn new_extension_browser_is_a_separate_opt_in_draft() {
    let mut old = item("legacy", "旧浏览器", 3);
    old.phase = Phase::Running;
    old.session_id = Some(new_id());
    let mut state = loaded(vec![old.clone()]);
    local(
        &mut state,
        Action::Browser(
            old.profile_id.clone(),
            old.revision,
            Some(Destination::Extensions),
        ),
    );
    local(&mut state, Action::NewExtensions);
    let f = draft(&state);
    assert!(f.valid_name());
    assert!(f.extensions.side_panel && f.extensions.cookie_bridge);
    assert_ne!(f.id, old.profile_id);
    local(&mut state, Action::Cancel);
    assert_eq!(state.items, [old]);
    local(&mut state, Action::New);
    assert_eq!(draft(&state).extensions, Extensions::default());
}

fn refreshed(nodes: Vec<(String, String)>) -> Result<NodeReport, ClientError> {
    Ok(NodeReport {
        nodes,
        ..NodeReport::default()
    })
}

#[test]
fn node_refresh_coalesces_and_retains_last_success_until_a_real_empty_result() {
    let mut state = Profiles::new(vec![]);
    let profiles = dispatch(&mut state, Action::Reload);
    let initial = dispatch(&mut state, Action::RefreshNodes);
    assert!(matches!(
        initial.call,
        Call::RefreshNodes(SubscriptionAction::Check)
    ));
    local(&mut state, Action::RefreshNodes);
    assert_eq!(state.node_status, NodeStatus::Refreshing);
    let nodes = vec![("a".into(), "甲".into()), ("b".into(), "乙".into())];
    local(
        &mut state,
        Action::Nodes(initial.serial, refreshed(nodes.clone())),
    );
    local(&mut state, Action::Listed(profiles.serial, Ok(vec![])));
    assert!(state.loaded);
    let second = dispatch(&mut state, Action::RefreshNodes);
    local(&mut state, Action::Nodes(initial.serial, refreshed(vec![])));
    assert_eq!(state.node_status, NodeStatus::Refreshing);
    local(
        &mut state,
        Action::Nodes(second.serial, Err(ClientError::Timeout)),
    );
    assert_eq!(state.node_status, NodeStatus::Failed);
    assert_eq!(state.nodes, nodes);
    assert!(state.list_error.is_none());
    let third = dispatch(&mut state, Action::RefreshNodes);
    local(&mut state, Action::Nodes(third.serial, refreshed(vec![])));
    assert_eq!(state.node_status, NodeStatus::Updated);
    assert!(state.nodes.is_empty());
}

#[test]
fn refresh_during_edit_keeps_unknown_reference_and_does_not_cancel_writes() {
    let mut profile = item("a", "A", 4);
    profile.proxy = Proxy::Clash("demo".into());
    let mut state = loaded(vec![profile.clone()]);
    local(&mut state, Action::Edit("a".into()));
    local(&mut state, Action::Rename("草稿".into()));
    let first = dispatch(&mut state, Action::RefreshNodes);
    assert!(state.can_submit(draft(&state)));
    local(
        &mut state,
        Action::Nodes(
            first.serial,
            refreshed(vec![("other".into(), "演示节点".into())]),
        ),
    );
    assert_eq!(draft(&state).proxy, profile.proxy);
    assert_eq!(draft(&state).name, "草稿");
    local(&mut state, Action::Submit);
    assert!(!state.can_open(&profile));
    let second = dispatch(&mut state, Action::RefreshNodes);
    local(
        &mut state,
        Action::Nodes(
            second.serial,
            refreshed(vec![
                ("other".into(), "演示节点".into()),
                ("demo".into(), "新名称".into()),
            ]),
        ),
    );
    let write = dispatch(&mut state, Action::Submit);
    assert!(matches!(write.call, Call::Write(f) if f.proxy == profile.proxy));
    let third = dispatch(&mut state, Action::RefreshNodes);
    local(&mut state, Action::Nodes(third.serial, refreshed(vec![])));
    assert!(state.busy());
    profile.display_name = "草稿".into();
    profile.revision += 1;
    local(
        &mut state,
        Action::Snapshot(write.serial, Ok(profile.clone())),
    );
    assert!(state.form.is_none());
    assert_eq!(state.items, [profile]);
}

#[test]
fn removal_from_catalog_leaves_the_running_browser_and_session_alone() {
    let mut running = active("a", Phase::Running, 6);
    running.proxy = Proxy::Clash("demo".into());
    let mut state = loaded(vec![running.clone()]);
    let refresh = dispatch(&mut state, Action::RefreshNodes);
    local(&mut state, Action::Nodes(refresh.serial, refreshed(vec![])));
    assert!(!state.known(&running.proxy));
    assert!(state.can_open(&running));
    assert!(state.can_close(&running));
    assert_eq!(state.items, [running]);
}

#[test]
fn failed_proxy_diagnostics_are_specific_and_hidden_on_retry() {
    use profile_client::ProxyFailure;
    for (failure, label) in [
        (ProxyFailure::Timeout, "超时"),
        (ProxyFailure::Unavailable, "不可用"),
        (ProxyFailure::TunnelClosed, "隧道"),
        (ProxyFailure::Mismatch, "不一致"),
        (ProxyFailure::Controller, "控制器"),
    ] {
        let mut p = item("a", "A", 3);
        p.proxy = Proxy::Clash("demo".into());
        p.proxy_failure = Some(failure);
        let mut state = loaded(vec![p.clone()]);
        assert!(
            state
                .browser_error(&p)
                .is_some_and(|err| err.contains(label))
        );
        dispatch(
            &mut state,
            Action::Browser("a".into(), 3, Some(Destination::Account(Site::Doubao))),
        );
        assert_eq!(state.browser_error(&p), None);
    }
}

#[test]
fn subscription_actions_share_the_refresh_gate_and_retain_drafts() {
    let mut state = loaded(vec![]);
    local(&mut state, Action::New);
    local(&mut state, Action::Rename("我的浏览器".into()));
    state.subscription.available = true;
    let request = dispatch(&mut state, Action::Subscription(SubscriptionAction::Hourly));
    assert!(matches!(
        request.call,
        Call::RefreshNodes(SubscriptionAction::Hourly)
    ));
    local(&mut state, Action::RefreshNodes);
    local(&mut state, Action::Subscription(SubscriptionAction::Now));
    let subscription = SubscriptionStatus {
        available: true,
        interval_minutes: 60,
        updated_at: 123,
        subscription_failed: false,
    };
    local(
        &mut state,
        Action::Nodes(
            request.serial,
            Ok(NodeReport {
                nodes: vec![("a".into(), "A".into())],
                subscription,
            }),
        ),
    );
    assert_eq!(state.subscription, subscription);
    assert_eq!(draft(&state).name, "我的浏览器");
}

#[test]
fn manage_sites_only_changes_the_selected_draft_until_saved() {
    let a = item("a", "A", 1);
    let b = item("b", "B", 1);
    let mut state = loaded(vec![a.clone(), b.clone()]);
    local(&mut state, Action::ManageSites("a".into()));
    assert!(draft(&state).sites_tab);
    let zhihu = Destination::Zhihu;
    local(&mut state, Action::ToggleSite(zhihu));
    assert!(!draft(&state).shortcuts.contains("zhihu"));
    local(&mut state, Action::CookieBridge(true));
    local(&mut state, Action::ToggleSite(zhihu));
    local(
        &mut state,
        Action::ToggleSite(Destination::Account(Site::Muse)),
    );
    local(&mut state, Action::SitesTab(false));
    assert!(draft(&state).shortcuts.contains("zhihu"));
    assert!(!draft(&state).shortcuts.contains("muse"));
    local(&mut state, Action::Cancel);
    assert_eq!(state.items, [a, b.clone()]);
    local(&mut state, Action::ManageSites("a".into()));
    local(
        &mut state,
        Action::ToggleSite(Destination::Account(Site::Doubao)),
    );
    local(
        &mut state,
        Action::ToggleSite(Destination::Account(Site::Muse)),
    );
    let write = dispatch(&mut state, Action::Submit);
    let Call::Write(saved) = write.call else {
        panic!("missing write")
    };
    let mut response = item("a", "A", 2);
    assert!(!saved.matches_result(&response));
    response.shortcuts = saved.shortcuts;
    local(
        &mut state,
        Action::Snapshot(write.serial, Ok(response.clone())),
    );
    assert!(state.form.is_none());
    assert_eq!(state.items, [response, b]);
    local(&mut state, Action::New);
    assert_eq!(draft(&state).shortcuts, profile_client::default_shortcuts());
    assert!(!draft(&state).sites_tab);
}

#[test]
fn running_profiles_do_not_open_the_site_editor() {
    let mut running = item("a", "A", 2);
    running.phase = Phase::Running;
    let mut state = loaded(vec![running]);
    local(&mut state, Action::ManageSites("a".into()));
    assert!(state.form.is_none());
}

#[test]
fn chrome_can_prepare_a_separate_draft_without_copying_identity() {
    let mut p = item("a", &"好".repeat(80), 3);
    p.engine = profile_client::BrowserEngine::Chrome;
    p.extensions.cookie_bridge = true;
    p.shortcuts = ["zhihu".to_owned()].into();
    p.proxy = Proxy::Clash("demo".into());
    p.phase = Phase::Running;
    p.session_id = Some(new_id());
    let mut state = loaded(vec![p.clone()]);
    local(&mut state, Action::NewFromChrome("unknown".into()));
    assert!(state.form.is_none());
    local(&mut state, Action::NewFromChrome(p.profile_id.clone()));
    let f = draft(&state);
    assert!(f.valid_name() && f.name.ends_with(" · Chromium"));
    assert_ne!(f.id, p.profile_id);
    assert_eq!(f.mode, Mode::Create);
    assert_eq!(f.proxy, p.proxy);
    assert_eq!(f.shortcuts, p.shortcuts);
    assert_eq!(f.extensions, p.extensions);
    local(&mut state, Action::Cancel);
    assert_eq!(state.items, [p]);
}
