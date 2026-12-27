//! Fail closed when any current fact is missing. Historical observations never grant approval.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Cost {
    #[default]
    Unknown,
    Paid,
    Free,
}

#[derive(Clone, Copy, Default)]
pub struct Facts {
    pub binding_authorized: bool,
    pub lease_valid: bool,
    pub cancelled: bool,
    pub profile_and_proxy_ready: bool,
    pub identity_matches_now: bool,
    pub version_accepted: bool,
    pub user_enabled: bool,
    pub input_authorized: bool,
    pub exclusive_slot: bool,
    pub cost: Cost,
}

impl Facts {
    /// Redeliver only a fixed receipt. No page is needed at this point.
    pub fn delivery_allowed(self) -> bool {
        self.binding_authorized && self.lease_valid && !self.cancelled
    }

    pub fn lookup_allowed(self) -> bool {
        self.delivery_allowed()
            && self.user_enabled
            && self.profile_and_proxy_ready
            && self.identity_matches_now
            && self.version_accepted
            && self.exclusive_slot
    }

    pub fn submission_allowed(self) -> bool {
        self.lookup_allowed() && self.input_authorized && self.cost == Cost::Free
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_delivery_grant_does_not_allow_upload_or_submission() {
        let mut facts = Facts {
            binding_authorized: true,
            lease_valid: true,
            ..Facts::default()
        };
        assert!(facts.delivery_allowed());
        assert!(!facts.lookup_allowed());
        assert!(!facts.submission_allowed());
        facts.cancelled = true;
        assert!(!facts.delivery_allowed());
    }
}
