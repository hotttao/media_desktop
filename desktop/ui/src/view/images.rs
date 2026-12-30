use super::*;
use crate::images::{Action as Image, Intent};
use iced::widget::{column, image, text_editor};
use image_view::Photo;

fn preview(photo: &Photo, width: u32, height: u32) -> Ui<'static> {
    let handle = image::Handle::from_rgba(photo.width, photo.height, photo.pixels.to_vec());
    image(handle).width(width).height(height).into()
}

impl App {
    pub(super) fn images_page(&self, p: &Profile) -> Ui<'_> {
        let id = p.profile_id.clone();
        let Some(e) = self.images.editors.get(&id) else {
            return text("本机生图记录暂时不可用。请检查应用数据目录后重启。")
                .color(RED)
                .into();
        };
        let available = !e.busy;
        let msg = move |event| Message::Image(Image::Do(id.clone(), event));
        let button =
            |label, event, primary| control(label, available.then(|| msg(event)), ACCENT, primary);
        let editable = !e.assigned() && !e.handed_off();
        let assigned = e.assigned();
        let picked = e.selected();
        let delivered = e.draft.as_ref().and_then(|d| d.delivered.as_deref());
        let isolated = e.draft.as_ref().is_some_and(|d| d.isolated);
        let complete = picked && (!assigned || delivered.is_some() || isolated);
        let state = match (e.draft.as_ref(), assigned, picked, delivered) {
            (_, _, _, Some(_)) => "已交付",
            _ if isolated => "未交付，已隔离",
            (_, true, true, _) => "已选图，待交付",
            (_, false, true, _) => "已选图，本机保存",
            (Some(d), _, _, _) if d.handed_off => "已交接，请核对网页",
            (Some(_), _, _, _) if !e.dirty => "准备就绪",
            _ => "准备内容",
        };
        let header = row![
            text("ChatGPT 生图").size(19).font(BOLD).color(INK),
            space::horizontal(),
            text(state).size(13).color(ACCENT)
        ]
        .spacing(10)
        .align_y(Center);
        let mut intro = column![header].spacing(13);
        if !e.dirty && !complete && (assigned || e.draft.is_none()) {
            intro = intro.push(
                row![
                    text(if assigned {
                        "Workflow 任务 · 内容已锁定"
                    } else {
                        "本机创作或领取此浏览器的任务"
                    })
                    .size(13)
                    .color(MUTED),
                    space::horizontal(),
                    button(
                        if assigned {
                            "恢复接单"
                        } else {
                            "领取任务"
                        },
                        Intent::Claim,
                        false
                    )
                ]
                .align_y(Center)
                .spacing(8),
            )
        }
        if e.busy {
            intro = intro.push(text("正在处理…").size(14).color(ACCENT))
        } else if !e.notice.is_empty() {
            intro = intro.push(text(e.notice).size(14).color(INK))
        }
        // Keep the editor at a stable child index when the first edit hides the claim row.
        let mut body = column![intro].spacing(13);
        body = body.push(
            row![
                text("提示词").font(BOLD).size(15),
                space::horizontal(),
                button("复制提示词", Intent::CopyPrompt, false)
            ]
            .align_y(Center),
        );
        if editable {
            let mut input = text_editor(&e.prompt)
                .height(110)
                .size(15)
                .padding(10)
                .placeholder("例如，把参考图中的蓝色杯子放在木桌上");
            if available {
                let event = msg.clone();
                input = input.on_action(move |a| event(Intent::Edit(a)));
            }
            body = body.push(input);
        } else {
            body = body.push(text(e.prompt.text()).size(15).color(INK));
        }
        if editable || !e.refs.is_empty() {
            body = body.push(
                text(format!("参考图  {}/4", e.refs.len()))
                    .size(15)
                    .font(BOLD),
            );
            for (i, photo) in e.refs.iter().enumerate() {
                let mut actions = row![button(
                    "复制路径",
                    Intent::CopyPath(photo.path.clone()),
                    false
                )]
                .spacing(6);
                if editable {
                    if i > 0 {
                        actions = actions.push(button("上移", Intent::MoveUp(i), false))
                    }
                    actions = actions.push(button("移除", Intent::Remove(i), false));
                }
                body = body.push(
                    row![
                        preview(photo, 96, 72),
                        column![
                            text(format!("图 {} · {}", i + 1, photo.description))
                                .size(13)
                                .color(MUTED),
                            actions.wrap()
                        ]
                        .spacing(6)
                        .width(Fill)
                    ]
                    .spacing(14)
                    .align_y(Center),
                );
            }
        }
        if e.handed_off() && !picked {
            body=body.push(text("请在专用页自行发送并保存图片，随后在这里选择结果。恢复时请核对原会话，避免重复发送。").size(14).color(MUTED));
            let controls = row![
                button("返回专用页", Intent::Open(p.revision, false), false),
                button("另开专用页", Intent::Open(p.revision, true), false)
            ]
            .spacing(8)
            .wrap();
            body = body
                .push(controls)
                .push(line())
                .push(text("选一张结果图").font(BOLD).size(16));
        }
        if (editable && e.refs.len() < 4) || (e.handed_off() && !picked) {
            let mut picker = row![].spacing(7);
            if cfg!(target_os = "linux") {
                picker = picker.push(button(
                    if editable {
                        "添加参考图"
                    } else {
                        "选择结果"
                    },
                    Intent::Import(None),
                    false,
                ));
            }
            let mut field = text_input("拖入图片或输入完整路径", &e.path)
                .size(13)
                .padding(9)
                .width(Fill);
            if available {
                let event = msg.clone();
                field = field.on_input(move |s| event(Intent::Path(s)));
            }
            picker = picker.push(field).push(control(
                "载入",
                (available && !e.path.trim().is_empty())
                    .then(|| msg(Intent::Import(Some(e.path.trim().into())))),
                INK,
                false,
            ));
            body = body.push(picker.align_y(Center)).push(
                text(if assigned {
                    "请选用 PNG 或 JPEG，最多 1 MiB、1200 万像素。"
                } else {
                    "支持 PNG、JPEG、GIF。每张最多 16 MiB、1200 万像素。"
                })
                .size(12)
                .color(MUTED),
            );
        }
        if !e.handed_off() {
            body=body.push(text("请核对上方浏览器和网页账号。打开后由你粘贴提示词、按序上传参考图并发送给 ChatGPT。").size(13).color(MUTED));
            let mut controls = row![].spacing(8);
            if editable {
                controls = controls.push(control(
                    "保存草稿",
                    (available
                        && !e.prompt.text().trim().is_empty()
                        && (e.dirty || e.draft.is_none()))
                    .then(|| msg(Intent::Save)),
                    ACCENT,
                    true,
                ));
            }
            controls = controls.push(control(
                "确认并打开",
                (available
                    && e.draft.is_some()
                    && !e.dirty
                    && matches!(p.phase, Phase::Stopped | Phase::Running))
                .then(|| msg(Intent::Open(p.revision, true))),
                ACCENT,
                !e.dirty,
            ));
            body = body.push(controls.wrap());
        }
        if let Some(photo) = e
            .preview
            .as_ref()
            .or_else(|| e.draft.as_ref()?.selected.as_ref())
        {
            body = body
                .push(preview(photo, 290, 200))
                .push(text(&photo.description).size(14).color(MUTED));
            let mut actions = row![button(
                "复制路径",
                Intent::CopyPath(photo.path.clone()),
                false
            )]
            .spacing(8);
            if !picked {
                actions = actions.push(button("确认选图", Intent::Select, true))
            } else if assigned && delivered.is_none() && !isolated {
                actions = actions.push(button("交付结果", Intent::Deliver, true))
            }
            body = body.push(actions.wrap());
            if let Some(resource) = delivered {
                body = body.push(
                    text(format!("Workflow 资源  {resource}"))
                        .size(13)
                        .color(ACCENT),
                )
            }
        }
        let mut bottom = row![].spacing(8);
        if complete {
            bottom = bottom.push(button("新建草稿", Intent::New, true))
        } else if e.draft.is_some() {
            if e.confirming {
                bottom = bottom
                    .push(control(
                        if picked {
                            "确认隔离"
                        } else {
                            "确认放弃"
                        },
                        available.then(|| msg(Intent::Abandon)),
                        RED,
                        false,
                    ))
                    .push(button("取消", Intent::Confirm(false), false));
            } else {
                bottom = bottom.push(control(
                    if picked {
                        "隔离未交付结果"
                    } else {
                        "放弃草稿"
                    },
                    available.then(|| msg(Intent::Confirm(true))),
                    RED,
                    false,
                ))
            }
        }
        if !e.busy && !e.confirming {
            bottom = bottom.push(button(
                if e.dirty {
                    "撤销未保存内容"
                } else {
                    "重新读取"
                },
                Intent::Reload,
                false,
            ));
        }
        body = body.push(line()).push(bottom.wrap());
        container(body).width(Fill).padding(18).style(card).into()
    }
}
