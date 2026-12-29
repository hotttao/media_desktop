use super::*;
use iced::widget::column;
use infra_view::{Action as Request, Link};

impl App {
    pub(super) fn infra_controls(&self) -> Ui<'static> {
        let state = &self.platform;
        let mut bar = row![].spacing(10).align_y(Center);
        if !self.workspace.compact {
            bar = bar.push(text(cut(&state.origin, 40)).size(13).color(MUTED));
        }
        if let Some(name) = &state.username {
            bar.push(dot(GREEN))
                .push(text(cut(name, 16)).font(MEDIUM).size(14).color(INK))
                .push(control(
                    "退出 Infra",
                    Some(Message::Infra(Request::Logout)),
                    INK,
                    false,
                ))
                .into()
        } else if state.revoking {
            bar.push(text("正在退出 Infra…").size(13).color(MUTED))
                .into()
        } else if state.authorizing {
            bar.push(control(
                "取消授权",
                Some(Message::Infra(Request::Cancel)),
                INK,
                false,
            ))
            .into()
        } else {
            bar.push(control(
                "登录 Infra",
                Some(Message::Infra(Request::Login)),
                GREEN,
                true,
            ))
            .into()
        }
    }

    pub(super) fn infra_banner(&self) -> Option<Ui<'static>> {
        self.infra.as_ref()?;
        let state = &self.platform;
        let title = |s: String| text(s).size(14).font(MEDIUM).color(INK).width(Fill);
        let note = |s: String| text(s).size(13).color(MUTED);
        let mut bar = row![].spacing(12).align_y(Center);
        if state.authorizing {
            bar = bar
                .push(title("请在系统浏览器中完成 Infra 授权".into()))
                .push(note("3 分钟内有效".into()));
        } else if self
            .current()
            .is_some_and(|p| p.engine == profile_client::BrowserEngine::Chrome)
        {
            // A system Chrome profile cannot start the bridge. Keep any actual platform error.
            bar = bar.push(title(state.notice?.into()));
        } else if let Some((p, connection)) = self
            .current()
            .filter(|p| p.extensions.cookie_bridge && p.phase == Phase::Running)
            .and_then(|p| Some((p, state.connections.get(&p.profile_id)?)))
        {
            let id = p.profile_id.clone();
            let name = cut(&p.display_name, 16);
            let user = state.username.as_deref().unwrap_or_default();
            bar = match &connection.link {
                Link::Pending { code, .. } => {
                    let info = column![
                        title(format!("允许 {name} 以后自动连接到 {user}？")),
                        note("请先核对 CookieBridge 中的配对码".into())
                    ]
                    .spacing(4)
                    .width(Fill);
                    let actions = row![
                        text(code.clone()).font(BOLD).size(21).color(ACCENT),
                        control(
                            "拒绝",
                            Some(Message::Infra(Request::Reject(
                                id.clone(),
                                connection.clone()
                            ))),
                            INK,
                            false
                        ),
                        control(
                            "确认配对",
                            Some(Message::Infra(Request::Approve(id, connection.clone()))),
                            GREEN,
                            true
                        )
                    ]
                    .spacing(10)
                    .align_y(Center);
                    if self.workspace.compact {
                        bar.push(column![info, actions].spacing(8))
                    } else {
                        bar.push(info).push(actions)
                    }
                }
                Link::Connected => bar
                    .push(dot(GREEN))
                    .push(title(format!("CookieBridge 已连接 {user} · {name}")))
                    .push(control(
                        "解除绑定",
                        Some(Message::Infra(Request::Unbind(id, connection.clone()))),
                        INK,
                        false,
                    )),
                Link::Offline(reason) => bar.push(title(reason.to_string())),
                Link::Waiting => bar.push(title(format!("正在等待 {name} 的 CookieBridge 连接…"))),
            };
        } else if let Some(notice) = state.notice {
            bar = bar.push(title(notice.into()));
        } else if state.username.is_some() && self.workspace.page == Page::Browser {
            let label = match self.current() {
                Some(p) if p.extensions.cookie_bridge && p.phase == Phase::Running => {
                    "已登录 Infra，请重启该浏览器以连接 CookieBridge。"
                }
                Some(p)
                    if p.extensions.cookie_bridge && p.proxy != profile_client::Proxy::Direct =>
                {
                    "已登录 Infra，请先打开站点核对代理，再从拼图菜单打开 CookieBridge。"
                }
                Some(p) if p.extensions.cookie_bridge => {
                    "已登录 Infra，点「查看扩展」启动 CookieBridge。"
                }
                _ => "已登录 Infra，创建或编辑浏览器时可开启 CookieBridge。",
            };
            bar = bar.push(title(label.into()));
        } else {
            return None;
        }
        Some(
            container(bar)
                .width(Fill)
                .padding([12, 20])
                .style(|_| panel(MINT, 0.))
                .into(),
        )
    }
}
