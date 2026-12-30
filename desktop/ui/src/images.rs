//! The selected browser may change while a dialog or worker is still running.
//! Pin both the initiating message and its reply to the original profile.
use crate::Message;
use iced::{Task, widget::text_editor};
use image_view::{Client, Command, Draft, Photo, Reply, Result};
use std::{collections::HashMap, fmt, path::PathBuf};

#[derive(Default)]
pub(super) struct Images {
    pub client: Option<Client>,
    pub editors: HashMap<String, Editor>,
}
#[derive(Default)]
pub(super) struct Editor {
    pub draft: Option<Draft>,
    pub prompt: text_editor::Content,
    pub refs: Vec<Photo>,
    pub preview: Option<Photo>,
    pub path: String,
    pub busy: bool,
    pub confirming: bool,
    pub dirty: bool,
    pub notice: &'static str,
    serial: u64,
}
impl Editor {
    pub fn assigned(&self) -> bool {
        self.draft.as_ref().is_some_and(|d| d.from_queue)
    }
    pub fn handed_off(&self) -> bool {
        self.draft.as_ref().is_some_and(|d| d.handed_off)
    }
    pub fn selected(&self) -> bool {
        self.draft.as_ref().is_some_and(|d| d.selected.is_some())
    }
    fn load(&mut self, draft: Option<Draft>, notice: &'static str) {
        self.prompt = text_editor::Content::with_text(draft.as_ref().map_or("", |d| &d.prompt));
        self.refs = draft
            .as_ref()
            .map(|d| d.references.clone())
            .unwrap_or_default();
        self.draft = draft;
        self.dirty = false;
        self.confirming = false;
        self.preview = None;
        self.notice = notice;
        self.path.clear();
    }
    fn finish(&mut self, reply: Result<Reply>) {
        self.busy = false;
        match reply {
            Err(e) => self.notice = e,
            Ok(Reply::Loaded(d, n)) => self.load(d, n),
            Ok(Reply::Imported(None)) => {}
            Ok(Reply::Imported(Some(f))) => {
                self.path.clear();
                if self.handed_off() {
                    self.preview = Some(f);
                    self.notice = "请核对下方预览，确认后不能换图。";
                } else {
                    self.refs.push(f);
                    self.dirty = true;
                }
            }
        }
    }
}

#[derive(Clone)]
pub(super) enum Action {
    Drop(PathBuf),
    Do(String, Intent),
    Done(String, u64, bool, Box<Result<Reply>>),
}
impl fmt::Debug for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ImageAction")
    }
}
#[derive(Clone)]
pub(super) enum Intent {
    Edit(text_editor::Action),
    Path(String),
    Import(Option<PathBuf>),
    MoveUp(usize),
    Remove(usize),
    Save,
    Claim,
    Open(i64, bool),
    Select,
    Deliver,
    CopyPrompt,
    CopyPath(PathBuf),
    New,
    Reload,
    Confirm(bool),
    Abandon,
}

impl Images {
    pub fn ensure(&mut self, id: String) -> Task<Message> {
        if self.client.is_some() && !self.editors.contains_key(&id) {
            self.editors.insert(id.clone(), Editor::default());
            return self.request(&id, Command::Load);
        }
        Task::none()
    }
    fn request(&mut self, id: &str, cmd: Command) -> Task<Message> {
        let (Some(c), Some(e)) = (self.client.as_ref(), self.editors.get_mut(id)) else {
            return Task::none();
        };
        if e.busy {
            return Task::none();
        }
        e.busy = true;
        e.notice = "";
        e.serial += 1;
        let serial = e.serial;
        let open = matches!(cmd, Command::Open { .. });
        let profile = id.to_owned();
        Task::perform(c.run(profile.clone(), cmd), move |reply| {
            Message::Image(Action::Done(profile.clone(), serial, open, Box::new(reply)))
        })
    }
    pub fn handle(&mut self, current: Option<&str>, event: Action) -> Task<Message> {
        let (id, intent) = match event {
            Action::Done(id, n, _, reply) => {
                if let Some(e) = self.editors.get_mut(&id)
                    && e.busy
                    && e.serial == n
                {
                    e.finish(*reply)
                }
                return Task::none();
            }
            Action::Do(id, event) if Some(id.as_str()) == current => (id, event),
            Action::Drop(path) if current.is_some() => (
                current.unwrap_or_default().to_owned(),
                Intent::Import(Some(path)),
            ),
            _ => return Task::none(),
        };
        let Some(e) = self.editors.get_mut(&id) else {
            return Task::none();
        };
        if e.busy {
            return Task::none();
        }
        let version = e.draft.as_ref().map(|d| d.version.clone());
        let editable = !e.assigned() && !e.handed_off();
        let command = match (intent, version) {
            (Intent::Edit(a), _) if editable => {
                e.dirty |= a.is_edit();
                e.prompt.perform(a);
                None
            }
            (Intent::Path(s), _) => {
                e.path = s;
                None
            }
            (Intent::MoveUp(i), _) if editable && i > 0 && i < e.refs.len() => {
                e.refs.swap(i, i - 1);
                e.dirty = true;
                None
            }
            (Intent::Remove(i), _) if editable && i < e.refs.len() => {
                e.refs.remove(i);
                e.dirty = true;
                None
            }
            (Intent::Import(path), _) if !e.selected() && (editable || e.handed_off()) => {
                if editable && e.refs.len() >= 4 {
                    e.notice = "最多使用四张参考图。";
                    None
                } else {
                    Some(Command::Import(path))
                }
            }
            (Intent::Save, v) if editable => Some(Command::Save {
                version: v,
                prompt: e.prompt.text(),
                references: e.refs.iter().map(|f| f.key.clone()).collect(),
            }),
            (Intent::Open(browser_revision, new_page), Some(version))
                if !e.dirty && !e.selected() =>
            {
                Some(Command::Open {
                    version,
                    browser_revision,
                    new_page,
                })
            }
            (Intent::Select, Some(version)) => e
                .preview
                .as_ref()
                .map(|f| Command::Select(version, f.key.clone())),
            (Intent::Claim, _) if !e.dirty => Some(Command::Claim),
            (Intent::Deliver, Some(v)) => Some(Command::Deliver(v)),
            (Intent::CopyPrompt, _) => return iced::clipboard::write(e.prompt.text()),
            (Intent::CopyPath(path), _) => {
                return iced::clipboard::write(path.to_string_lossy().into_owned());
            }
            (Intent::New, _) => {
                e.load(None, "");
                None
            }
            (Intent::Reload, _) => Some(Command::Load),
            (Intent::Confirm(c), _) => {
                e.confirming = c;
                None
            }
            (Intent::Abandon, Some(v)) if e.confirming => Some(Command::Abandon(v)),
            _ => None,
        };
        command.map_or_else(Task::none, |c| self.request(&id, c))
    }
}

#[test]
fn replies_and_actions_never_follow_the_current_selection() {
    let mut model = Images::default();
    for id in ["A", "B"] {
        model.editors.insert(
            id.into(),
            Editor {
                busy: true,
                serial: 2,
                ..Editor::default()
            },
        );
    }
    let _ = model.handle(
        Some("B"),
        Action::Done("A".into(), 1, false, Box::new(Err("late"))),
    );
    assert!(model.editors["A"].busy);
    let _ = model.handle(
        Some("B"),
        Action::Done("A".into(), 2, false, Box::new(Err("A"))),
    );
    assert_eq!(model.editors["A"].notice, "A");
    assert!(model.editors["B"].busy);
    let _ = model.handle(
        Some("B"),
        Action::Do("A".into(), Intent::Path("bad".into())),
    );
    assert!(model.editors["A"].path.is_empty());
}
