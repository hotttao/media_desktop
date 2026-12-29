use std::sync::Arc;

use profile_domain::{Change, Dependencies};
use profile_service::{Error, ErrorKind, Phase, Profile, ProfileService, Proxy, Repository};

const ID: &str = "0123456789abcdef0123456789abcdef";

// A snapshot supplied by the store, independent of today's local node catalog.
struct Snapshot(Profile);

impl Repository for Snapshot {
    fn insert(&self, _: &Profile) -> Result<(), Error> {
        Err(ErrorKind::AlreadyExists.into())
    }

    fn get(&self, id: &str) -> Result<Profile, Error> {
        if self.0.profile_id != id {
            return Err(ErrorKind::NotFound.into());
        }
        Ok(self.0.clone())
    }

    fn list(&self) -> Result<Vec<Profile>, Error> {
        Ok(vec![self.0.clone()])
    }

    fn change(&self, id: &str, expected: i64, change: Change) -> Result<Profile, Error> {
        self.get(id)?.apply(
            expected,
            change,
            Dependencies {
                active_binding: false,
                pending_operation: false,
            },
        )
    }
}

fn service(nodes: Vec<String>) -> ProfileService {
    ProfileService::new(
        Arc::new(Snapshot(Profile {
            profile_id: ID.to_owned(),
            display_name: "A".to_owned(),
            proxy: Proxy::Clash("old".to_owned()),
            extensions: Default::default(),
            shortcuts: Default::default(),
            revision: 3,
            phase: Phase::Stopped,
            session_id: None,
        })),
        nodes,
    )
}

#[test]
fn node_removal_allows_inspection_repair_and_retirement() -> Result<(), Error> {
    let api = service(vec![]);
    let profile = api.get(ID)?;
    assert_eq!(api.list()?.as_slice(), std::slice::from_ref(&profile));
    assert_eq!(
        api.create(ID, "A", profile.proxy.clone())
            .map_err(|e| e.kind()),
        Err(ErrorKind::Precondition)
    );
    assert_eq!(
        api.update(ID, 3, "B", profile.proxy).map_err(|e| e.kind()),
        Err(ErrorKind::Precondition)
    );
    let repaired = api.update(ID, 3, " B ", Proxy::Direct)?;
    assert_eq!(repaired.display_name, "B");
    assert_eq!(repaired.proxy, Proxy::Direct);
    assert_eq!(api.delete(ID, 3)?.phase, Phase::Retired);
    let api = service(vec!["new".into()]);
    let updated = api.update(ID, 3, "A", Proxy::Clash("new".into()))?;
    assert_eq!(updated.proxy, Proxy::Clash("new".into()));
    Ok(())
}

#[test]
fn rejects_invalid_targets_before_storage_and_preserves_store_failures() {
    let api = service(vec![]);
    for result in [
        api.create("", "A", Proxy::Direct),
        api.get("x"),
        api.update(ID, 0, "B", Proxy::Direct),
        api.delete(ID, -1),
        api.delete("", 3),
    ] {
        assert_eq!(result.map_err(|e| e.kind()), Err(ErrorKind::Invalid));
    }
    assert_eq!(
        api.create(ID, "A", Proxy::Direct).map_err(|e| e.kind()),
        Err(ErrorKind::AlreadyExists)
    );
    assert_eq!(
        api.delete(ID, 2).map_err(|e| e.kind()),
        Err(ErrorKind::Conflict)
    );
}

#[test]
fn unavailable_nodes_block_reservation_but_allow_repair() -> Result<(), Error> {
    let without_node = service(vec![]);
    assert_eq!(
        without_node.begin_start(ID, 3, ID).map_err(|e| e.kind()),
        Err(ErrorKind::Precondition)
    );
    let api = service(vec!["old".into()]);
    assert_eq!(
        api.begin_start(ID, 3, "untrusted").map_err(|e| e.kind()),
        Err(ErrorKind::Invalid)
    );
    let starting = api.begin_start(ID, 3, ID)?;
    assert_eq!(starting.phase, Phase::Starting);
    assert_eq!(starting.session_id.as_deref(), Some(ID));
    Ok(())
}
