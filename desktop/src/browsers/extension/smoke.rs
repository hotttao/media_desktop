//! Optional real-browser test. All targets are blank pages or our own bundle.
use super::*;
use browser_lifecycle::ExtensionState;
use profile_service::{Phase, Profile, Proxy};

fn fixture(browser: &mut Chrome, url: &str, expected: &str, seed: bool) -> Option<Value> {
    let tab = browser.request("Target.createTarget", json!({"url":url}), None)?;
    let target = tab["targetId"].as_str()?;
    let session = browser.request(
        "Target.attachToTarget",
        json!({"targetId":target,"flatten":true}),
        None,
    )?;
    let sid = session["sessionId"].as_str()?;
    let script = format!(
        r#"
        (async () => {{
          if (location.href !== '{url}' || globalThis.chrome?.runtime?.id !== '{expected}'
              || document.readyState !== 'complete') return null;
          if ('{expected}' !== '{ID}') return [document.title];
          const flags = [!document.getElementById('task').hidden];
          if ({seed}) await chrome.storage.local.set({{testMarker:'A'}});
          const data = await chrome.storage.local.get('testMarker');
          return [...flags, data.testMarker ?? null];
        }})()"#
    );
    for _ in 0..35 {
        if let Some(reply) = browser.request(
            "Runtime.evaluate",
            json!({"expression":script,"returnByValue":true,"awaitPromise":true,"timeout":700}),
            Some(sid),
        ) {
            let result = &reply["result"]["value"];
            if result.is_array() {
                return Some(result.clone());
            }
        }
        thread::sleep(Duration::from_millis(60));
    }
    None
}

#[test]
#[ignore = "needs a graphical session and MEDIA_DESKTOP_CHROMIUM"]
fn chromium_profile_modes() -> crate::AppResult {
    let a = tempfile::tempdir()?;
    let b = tempfile::tempdir()?;
    let source = bridge::fixture()?;
    let bridge_id = bridge::prepare(a.path(), Some(source.path()), None)?.id;
    let popup_url = format!("chrome-extension://{bridge_id}/popup.html");
    let panel_url = format!("chrome-extension://{ID}/panel.html");
    for (dir, side_panel, cookie_bridge, seed, marker) in [
        (&a, true, true, true, Some("A")),
        (&b, true, true, false, None),
        (&a, false, true, false, None),
        (&a, false, false, false, None),
        (&a, true, false, false, Some("A")),
    ] {
        let extensions = Extensions {
            side_panel,
            cookie_bridge,
        };
        let profile = Profile {
            profile_id: profile_client::new_id(),
            display_name: "测试 Studio".to_owned(),
            phase: Phase::Starting,
            proxy: Proxy::Direct,
            revision: 2,
            session_id: Some(profile_client::new_id()),
            extensions,
            shortcuts: Default::default(),
        };
        let mut chrome = Chrome::launch_with_source(
            dir.path(),
            None,
            "about:blank",
            &profile,
            Some(source.path()),
            None,
            None,
        )?;
        let ready = chrome.ready();
        let state = chrome.extension_state();
        let management =
            crate::browsers::site::Site::from_key("extensions").ok_or("missing extensions page")?;
        let opened = chrome.open(management);
        let visible = fixture(&mut chrome, &panel_url, ID, seed);
        let popup = fixture(&mut chrome, &popup_url, &bridge_id, false);
        let found = chrome.pages(management).is_some_and(|tabs| tabs.len() == 1);
        chrome.close();
        assert!(opened && found);
        assert!(chrome.exited());
        assert!(ready);
        assert_eq!(popup, cookie_bridge.then(|| json!(["Fixture"])));
        if extensions.enabled() {
            assert_eq!(state, ExtensionState::Ready, "{extensions:?} {visible:?}");
            assert_eq!(visible, side_panel.then(|| json!([true, marker])));
        } else {
            assert_eq!(state, ExtensionState::Off);
            assert_eq!(visible, None);
        }
    }
    Ok(())
}
