use profile_domain::{
    Change, Dependencies, Error, ErrorKind, Phase, Profile, Proxy, Settings, validate_id,
};

const ID: &str = "0123456789abcdef0123456789abcdef";

fn rejects<T>(result: Result<T, Error>, kind: ErrorKind) {
    assert_eq!(result.err().map(|e| e.kind()), Some(kind));
}

#[test]
fn validates_directory_keys_and_normalizes_unicode_names() -> Result<(), Error> {
    for id in [
        ID.to_uppercase(),
        ID[1..].to_owned(),
        "a".repeat(33),
        format!("../{}", &ID[3..]),
    ] {
        rejects(validate_id(&id), ErrorKind::Invalid);
    }
    for name in [" \t\u{3000}".to_owned(), "a\0b".to_owned(), "界".repeat(81)] {
        rejects(Settings::new(&name, Proxy::Direct, &[]), ErrorKind::Invalid);
    }
    let name = "界".repeat(80);
    let settings = Settings::new(&format!("\u{3000}{name}\t"), Proxy::Direct, &[])?;
    let profile = Profile::new(ID, settings)?;
    assert_eq!(profile.display_name, name);
    assert_eq!(
        (profile.revision, profile.phase, profile.session_id),
        (1, Phase::Stopped, None)
    );
    Ok(())
}

#[test]
fn separates_malformed_keys_from_unavailable_nodes() -> Result<(), Error> {
    let key = "A0_-".repeat(32);
    let nodes = [key.clone()];
    Settings::new("A", Proxy::Clash(key.clone()), &nodes)?;
    for value in ["", "x.y", "x ", "中文", &format!("{key}0")] {
        rejects(
            Settings::new("A", Proxy::Clash(value.into()), &nodes),
            ErrorKind::Invalid,
        );
    }
    rejects(
        Settings::new("A", Proxy::Clash(key), &[]),
        ErrorKind::Precondition,
    );
    Ok(())
}

#[test]
fn blocks_inactive_versions_occupied_profiles_and_unresolved_operations() -> Result<(), Error> {
    let profile = Profile::new(ID, Settings::new("A", Proxy::Direct, &[])?)?;
    for phase in [
        Phase::Starting,
        Phase::Running,
        Phase::Stopping,
        Phase::Uncertain,
        Phase::Retired,
    ] {
        let occupied = Profile {
            phase,
            ..profile.clone()
        };
        rejects(occupied.check_write(2), ErrorKind::Conflict);
        rejects(occupied.check_write(1), ErrorKind::Precondition);
    }
    let pending = || Dependencies {
        pending_operation: true,
        active_binding: false,
    };
    let change_proxy = Settings::new("B", Proxy::Clash("test".into()), &["test".into()])?;
    rejects(
        profile
            .clone()
            .apply(1, Change::Replace(change_proxy), pending()),
        ErrorKind::Precondition,
    );
    rejects(
        profile.clone().apply(1, Change::Retire, pending()),
        ErrorKind::Precondition,
    );
    let rename = Settings::new("B", Proxy::Direct, &[])?;
    let renamed = profile.apply(1, Change::Replace(rename), pending())?;
    assert_eq!(renamed.display_name, "B");
    assert_eq!(renamed.revision, 2);
    Ok(())
}
