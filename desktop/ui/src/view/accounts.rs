use super::{
    ACCENT, AccountAction as Action, BOLD, Center, Element, Fill, INK, MUTED, Phase, Profiles, RED,
    Site, card, column, container, control, ident, line, row, scrollable, space, text,
};
use crate::accounts::Step;
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) fn observed_at(ms: i64) -> String {
    let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH) else {
        return "时间未知".into();
    };
    let seconds = (now.as_secs() as i64 - ms / 1000).max(0);
    match seconds {
        0..60 => "刚刚".into(),
        60..3600 => format!("{} 分钟前", seconds / 60),
        3600..86400 => format!("{} 小时前", seconds / 3600),
        _ => format!("{} 天前", seconds / 86400),
    }
}

impl Profiles {
    pub(super) fn account_panel(&self) -> Option<Element<'_, Action>> {
        let accounts = self.accounts.as_ref()?;
        let dialog = accounts.dialog.as_ref()?;
        let p = self.find(&dialog.profile)?;
        let list = accounts.lists.get(&p.profile_id)?;
        let busy = list.busy();
        let running = p.phase == Phase::Running && self.list_error.is_none();
        let guide = if self.list_error.is_some() {
            "无法确认当前运行状态，请返回配置列表并刷新。"
        } else if running {
            "请在浏览器中登录，再回来识别或核验。解除绑定前需关闭该浏览器。"
        } else if p.phase == Phase::Stopped {
            "打开豆包或 Muse，登录后再核验。解除绑定会保留站点登录资料。"
        } else {
            "浏览器状态尚未确认，请等待或完成检查运行状态。"
        };
        let mut panel = column![
            row![
                text("站点账号").size(19).color(INK).font(BOLD),
                space::horizontal(),
                super::glyph(super::Glyph::Users, 22, MUTED)
            ]
            .align_y(Center),
            text(&p.display_name).size(17).color(INK).font(BOLD),
            text(guide).size(14).color(MUTED),
        ]
        .spacing(14)
        .padding(24);
        if list.failed {
            panel = panel.push(text("账号列表读取失败，请刷新后重试。").size(14).color(RED));
        } else {
            let available = !busy
                && self.list_error.is_none()
                && matches!(dialog.step, Step::Idle | Step::Warning(_));
            for site in [Site::Doubao, Site::Muse] {
                let mut info = column![
                    text(format!("{}   ·   {}", site.label(), list.status(p, site)))
                        .size(16)
                        .color(INK)
                ]
                .spacing(5)
                .width(Fill);
                let action = if let Some(item) = list.find(site) {
                    let detail = format!(
                        "绑定 {}   ·   运行 {}\n上次核验   {}",
                        ident(&item.account_id),
                        ident(&item.observed_session_id),
                        observed_at(item.observed_at_ms)
                    );
                    info = info.push(text(detail).size(13).color(MUTED));
                    if p.phase == Phase::Stopped {
                        control(
                            "解除绑定",
                            available.then_some(Action::Remove(site)),
                            RED,
                            false,
                        )
                    } else {
                        control(
                            "重新核验",
                            (available && running).then_some(Action::Verify(site)),
                            ACCENT,
                            false,
                        )
                    }
                } else {
                    control(
                        "识别账号",
                        (available && running).then_some(Action::Inspect(site)),
                        ACCENT,
                        false,
                    )
                };
                panel = panel.push(line()).push(
                    row![super::site_icon(site, 32), info, action]
                        .spacing(12)
                        .align_y(Center),
                );
            }
        }
        panel = panel.push(line());
        let mut actions = row![space::horizontal()].spacing(10);
        match &dialog.step {
            Step::Candidate(site, _, candidate) => {
                panel = panel.push(
                    text(format!(
                        "请确认将 {} 账号「{}」绑定到当前配置。",
                        site.label(),
                        candidate.masked_label
                    ))
                    .size(15)
                    .color(ACCENT),
                );
                actions = actions
                    .push(control("取消", Some(Action::Cancel), INK, false))
                    .push(control(
                        "确认绑定",
                        self.list_error.is_none().then_some(Action::Confirm),
                        ACCENT,
                        true,
                    ));
            }
            Step::Remove(target) => {
                panel = panel.push(
                    text(format!(
                        "解除 {} 的本机绑定？浏览器中的登录和其他站点的绑定都会保留。",
                        target.site.label()
                    ))
                    .size(15)
                    .color(RED),
                );
                actions = actions
                    .push(control("取消", Some(Action::Cancel), INK, false))
                    .push(control(
                        "确认解除",
                        self.list_error.is_none().then_some(Action::Confirm),
                        RED,
                        true,
                    ));
            }
            step => {
                let refresh = match step {
                    Step::Warning(message) => {
                        panel = panel.push(text(*message).size(14).color(RED));
                        "刷新账号"
                    }
                    Step::Check(_) => {
                        panel = panel.push(
                            text("上次操作结果待确认，请按原绑定标识复查。")
                                .size(14)
                                .color(RED),
                        );
                        "重新核对"
                    }
                    _ => "刷新账号",
                };
                actions = actions
                    .push(control(
                        refresh,
                        (!busy).then_some(Action::Reload),
                        INK,
                        false,
                    ))
                    .push(control(
                        "完成",
                        (!busy).then_some(Action::Close),
                        ACCENT,
                        true,
                    ));
            }
        }
        Some(
            container(scrollable(panel.push(actions)))
                .width(534)
                .style(card)
                .into(),
        )
    }
}
