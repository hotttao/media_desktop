//! One local operator's confirmed handoff. Selecting a file never proves a site generated it.
pub type Result<T> = std::result::Result<T, &'static str>;
pub const STALE: &str = "草稿已更新，请重新读取后核对。";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    Editing,
    HandedOff,
    Selected,
    Abandoned,
    Isolated,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Draft {
    pub id: String,
    pub profile: String,
    pub origin: Option<String>,
    pub prompt: String,
    /// Content-addressed private copies, in user-confirmed order, including repeated inputs.
    pub references: Vec<String>,
    pub revision: i64,
    pub state: State,
    pub selected: Option<String>,
    pub delivered: Option<String>,
}

impl Draft {
    pub fn new(
        id: String,
        profile: String,
        origin: Option<String>,
        prompt: String,
        references: Vec<String>,
    ) -> Result<Self> {
        let d = Self {
            id,
            profile,
            origin,
            prompt,
            references,
            revision: 1,
            state: State::Editing,
            selected: None,
            delivered: None,
        };
        d.validate()?;
        Ok(d)
    }
    pub fn validate(&self) -> Result<()> {
        if self.id.is_empty()
            || self.profile.is_empty()
            || self.revision < 1
            || self
                .origin
                .as_ref()
                .is_some_and(|s| s.is_empty() || s.len() > 512)
            || matches!(self.state, State::Selected | State::Isolated) != self.selected.is_some()
            || (self.state == State::Isolated && self.origin.is_none())
            || (self.delivered.is_some()
                && (self.state != State::Selected || self.origin.is_none()))
        {
            return Err(STALE);
        }
        if self.prompt.trim().is_empty()
            || self.prompt.contains('\0')
            || self.prompt.chars().count() > 48_000
        {
            return Err("请输入 1 至 48000 字的提示词。");
        }
        if self.references.len() > 4 {
            return Err("最多使用四张参考图。");
        }
        Ok(())
    }

    pub fn edit(&mut self, prompt: String, references: Vec<String>) -> Result<()> {
        if self.origin.is_some() || self.state != State::Editing {
            return Err(STALE);
        }
        let mut next = self.clone();
        next.prompt = prompt;
        next.references = references;
        next.validate()?;
        *self = next;
        Ok(())
    }
    pub fn handoff(&mut self) -> Result<()> {
        match self.state {
            State::Editing | State::HandedOff => {
                self.state = State::HandedOff;
                Ok(())
            }
            _ => Err(STALE),
        }
    }
    pub fn select(&mut self, key: String) -> Result<()> {
        if self.state == State::Selected && self.selected.as_ref() == Some(&key) {
            return Ok(());
        }
        if self.state != State::HandedOff {
            return Err(STALE);
        }
        self.state = State::Selected;
        self.selected = Some(key);
        Ok(())
    }
    pub fn abandon(&mut self) -> Result<()> {
        if self.state == State::Selected && self.origin.is_some() && self.delivered.is_none() {
            self.state = State::Isolated;
        } else if matches!(
            self.state,
            State::Editing | State::HandedOff | State::Abandoned
        ) {
            self.state = State::Abandoned;
        } else {
            return Err(STALE);
        }
        Ok(())
    }
    pub fn complete(&self) -> bool {
        matches!(self.state, State::Abandoned | State::Isolated)
            || self.delivered.is_some()
            || (self.origin.is_none() && self.state == State::Selected)
    }
}

pub trait Repository: Send + Sync {
    fn latest(&self, profile: &str) -> Result<Option<Draft>>;
    fn insert(&self, draft: &Draft) -> Result<()>;
    fn update(&self, draft: &mut Draft) -> Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frozen_inputs_and_selection() -> Result<()> {
        let mut d = Draft::new(
            "id".into(),
            "A".into(),
            None,
            "cup".into(),
            vec!["a".into(), "a".into()],
        )?;
        assert!(d.select("f".into()).is_err());
        assert!(d.edit("".into(), vec![]).is_err());
        assert!(d.edit("x".into(), vec![String::new(); 5]).is_err());
        assert_eq!(d.references, ["a", "a"]);
        d.handoff()?;
        d.handoff()?;
        assert!(d.edit("x".into(), vec![]).is_err());
        d.select("f".into())?;
        d.select("f".into())?;
        assert!(d.select("g".into()).is_err());
        assert!(d.abandon().is_err());
        assert!(d.complete());
        Ok(())
    }
    #[test]
    fn assigned_input_is_read_only() -> Result<()> {
        let mut d = Draft::new(
            "id".into(),
            "A".into(),
            Some("op".into()),
            "cup".into(),
            vec![],
        )?;
        assert!(d.edit("x".into(), vec![]).is_err());
        d.abandon()?;
        assert!(d.handoff().is_err());
        Ok(())
    }
}
