//! Home-page preferences do not grant or revoke website access.
use super::{Error, ErrorKind};

// Stored bit positions are stable. Append new keys, never reorder them.
const KEYS: [&str; 9] = [
    "doubao",
    "muse",
    "douyin",
    "xiaohongshu",
    "kuaishou",
    "bilibili",
    "weibo",
    "tieba",
    "zhihu",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcuts(u16);

impl Default for Shortcuts {
    fn default() -> Self {
        Self(0b1111)
    }
}

impl Shortcuts {
    pub fn from_keys<'a>(keys: impl IntoIterator<Item = &'a str>) -> Result<Self, Error> {
        let mut mask = 0;
        for key in keys {
            let i = KEYS
                .iter()
                .position(|k| *k == key)
                .ok_or(ErrorKind::Invalid)?;
            let bit = 1 << i;
            if mask & bit != 0 {
                return Err(ErrorKind::Invalid.into());
            }
            mask |= bit;
        }
        Ok(Self(mask))
    }

    pub fn keys(self) -> impl Iterator<Item = &'static str> {
        KEYS.into_iter()
            .enumerate()
            .filter_map(move |(index, key)| (self.0 & (1 << index) != 0).then_some(key))
    }

    pub fn from_bits(bits: u16) -> Option<Self> {
        (bits < (1 << KEYS.len())).then_some(Self(bits))
    }

    pub fn bits(self) -> u16 {
        self.0
    }

    pub fn known(key: &str) -> Option<&'static str> {
        KEYS.into_iter().find(|k| *k == key)
    }
}

#[test]
fn stable_selection_rejects_unknown_or_repeated_sites() -> Result<(), Error> {
    assert_eq!(Shortcuts::default().keys().collect::<Vec<_>>(), &KEYS[..4]);
    for bits in 0..512 {
        let sites = Shortcuts::from_bits(bits).ok_or(ErrorKind::Invalid)?;
        assert_eq!(Shortcuts::from_keys(sites.keys())?, sites);
    }
    assert!(Shortcuts::from_bits(512).is_none());
    assert!(Shortcuts::from_keys(["muse", "muse"]).is_err());
    for key in ["", "extensions", "https://muse.ai/", "unknown"] {
        assert!(Shortcuts::from_keys([key]).is_err());
    }
    Ok(())
}
