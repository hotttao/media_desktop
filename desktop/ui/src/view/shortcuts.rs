use super::*;
use Destination::*;
use iced::widget::column;

pub(super) fn label(site: Destination) -> &'static str {
    match site {
        Account(s) => s.label(),
        Douyin => "抖音",
        Xiaohongshu => "小红书",
        Kuaishou => "快手",
        Bilibili => "哔哩哔哩",
        Weibo => "微博",
        Tieba => "百度贴吧",
        Zhihu => "知乎",
        Extensions => "扩展",
    }
}

pub(super) fn host(site: Destination) -> &'static str {
    match site {
        Account(Site::Doubao) => "www.doubao.com",
        Account(Site::Muse) => "muse.ai · 侧边栏 → Muse 视频",
        Douyin => "www.douyin.com",
        Xiaohongshu => "www.xiaohongshu.com",
        Kuaishou => "www.kuaishou.com",
        Bilibili => "www.bilibili.com",
        Weibo => "weibo.com",
        Tieba => "tieba.baidu.com",
        Zhihu => "www.zhihu.com",
        Extensions => "",
    }
}

pub(super) fn icon<M: 'static>(site: Destination, size: u32) -> Element<'static, M> {
    let (mark, tone) = match site {
        Account(s) => return site_icon(s, size),
        Douyin => ("抖", color!(0x202124)),
        Xiaohongshu => ("书", color!(0xe52846)),
        Kuaishou => ("快", color!(0xf06019)),
        Bilibili => ("哔", color!(0xe44e87)),
        Weibo => ("微", color!(0xd6472c)),
        Tieba => ("贴", color!(0x3066ed)),
        Zhihu => ("知", color!(0x1172ec)),
        Extensions => ("+", GREEN),
    };
    container(text(mark).font(BOLD).size(size as f32 * 0.51).color(WHITE))
        .center(size)
        .style(move |_| panel(tone, size as f32 * 0.29))
        .into()
}

pub(super) fn visible(p: &Profile) -> Vec<Destination> {
    Destination::SITES
        .into_iter()
        .filter(|s| s.visible(&p.shortcuts, p.extensions))
        .collect()
}

pub(super) fn summary(p: &Profile) -> String {
    let list = visible(p);
    if list.is_empty() {
        "无".to_string()
    } else {
        list.into_iter().map(label).collect::<Vec<_>>().join("、")
    }
}

pub(super) fn tabs(form: &Form, editable: bool) -> Element<'static, Action> {
    let tab = |show, title: &'static str| {
        let active = show == form.sites_tab;
        button(
            container(
                text(title)
                    .font(MEDIUM)
                    .size(14)
                    .color(if active { GREEN } else { MUTED }),
            )
            .center_x(Fill),
        )
        .width(Fill)
        .padding([8, 12])
        .on_press_maybe(editable.then_some(Action::SitesTab(show)))
        .style(move |_, _| button::Style {
            background: Some(if active { WHITE } else { SUBTLE }.into()),
            border: border::rounded(7),
            ..Default::default()
        })
    };
    container(row![tab(false, "基本设置"), tab(true, "关联网站")].spacing(4))
        .style(|_| panel(SUBTLE, 9.))
        .padding(4)
        .into()
}

pub(super) fn choices(form: &Form, editable: bool) -> Element<'static, Action> {
    let count = Destination::SITES
        .iter()
        .filter(|s| s.visible(&form.shortcuts, form.extensions))
        .count();
    let mut body = column![
        row![
            text("首页快捷访问").size(15).font(MEDIUM).color(INK),
            space::horizontal(),
            text(format!("已启用 {count} 个")).size(13).color(GREEN)
        ]
        .align_y(Center),
        text("取消勾选只会隐藏当前浏览器的入口，保留登录和绑定。")
            .size(13)
            .color(MUTED),
    ]
    .spacing(11);
    let tile = |site: Destination| {
        let selected = form.shortcuts.contains(site.key());
        let tick = if selected {
            glyph(Glyph::Check, 14, WHITE)
        } else {
            Space::new().width(14).height(14).into()
        };
        let marker = container(tick).center(19).style(move |_| container::Style {
            border: border::rounded(6).width(1).color(if selected {
                GREEN
            } else {
                color!(0xc6ceca)
            }),
            ..panel(if selected { GREEN } else { WHITE }, 6.)
        });
        button(
            row![
                icon(site, 26),
                text(label(site)).size(14).color(INK).width(Fill),
                marker
            ]
            .align_y(Center)
            .spacing(10),
        )
        .width(Fill)
        .padding([11, 12])
        .on_press_maybe(editable.then_some(Action::ToggleSite(site)))
        .style(move |_, status| {
            let over = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                border: border::rounded(10).width(1).color(if over {
                    GREEN
                } else if selected {
                    color!(0x81c5a7)
                } else {
                    LINE
                }),
                background: Some(
                    if selected {
                        color!(0xeffaf4)
                    } else if over {
                        SUBTLE
                    } else {
                        WHITE
                    }
                    .into(),
                ),
                ..Default::default()
            }
        })
    };
    body = body.push(row![tile(Account(Site::Doubao)), tile(Account(Site::Muse))].spacing(10));
    let bridge = form.extensions.cookie_bridge;
    let toggle = iced::widget::toggler(bridge)
        .size(20)
        .on_toggle_maybe(editable.then_some(Action::CookieBridge))
        .style(extensions::switch_style(bridge));
    body = body.push(Space::new().height(2)).push(line()).push(
        row![
            text("CookieBridge 扩展").size(14).font(MEDIUM).color(INK),
            space::horizontal(),
            toggle
        ]
        .align_y(Center),
    );
    if bridge {
        for pair in Destination::SITES[2..].chunks(2) {
            let mut choices = row![tile(pair[0])].spacing(10);
            if let Some(site) = pair.get(1) {
                choices = choices.push(tile(*site));
            } else {
                choices = choices.push(Space::new().width(Fill));
            }
            body = body.push(choices);
        }
    } else {
        body = body.push(
            text("开启扩展可选抖音、小红书等 7 个网站。关闭扩展会保留勾选。")
                .size(13)
                .color(MUTED),
        );
    }
    body.into()
}

#[test]
fn home_shows_only_selected_and_available_sites() {
    let mut p = Profile {
        profile_id: "a".into(),
        display_name: "A".into(),
        proxy: Proxy::Direct,
        revision: 1,
        phase: Phase::Stopped,
        session_id: None,
        extensions: Default::default(),
        shortcuts: profile_client::default_shortcuts(),
        engine: profile_client::BrowserEngine::Unknown,
        proxy_failure: None,
        extension_state: profile_client::ExtensionState::Off,
    };
    assert_eq!(visible(&p), [Account(Site::Doubao), Account(Site::Muse)]);
    p.extensions.cookie_bridge = true;
    assert_eq!(
        visible(&p),
        [
            Account(Site::Doubao),
            Account(Site::Muse),
            Douyin,
            Xiaohongshu
        ]
    );
    p.shortcuts = Destination::SITES
        .into_iter()
        .map(|site| site.key().to_owned())
        .collect();
    assert_eq!(p.shortcuts.len(), 9);
    assert_eq!(visible(&p), Destination::SITES);
    p.shortcuts = ["zhihu".to_owned(), "weibo".to_owned()].into();
    assert_eq!(visible(&p), [Weibo, Zhihu]);
    p.extensions.cookie_bridge = false;
    assert!(visible(&p).is_empty());
    p.extensions.cookie_bridge = true;
    assert_eq!(visible(&p), [Weibo, Zhihu]);
    p.shortcuts.clear();
    assert!(visible(&p).is_empty());
}
