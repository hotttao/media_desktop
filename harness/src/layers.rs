use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    Entry,
    Ui,
    Handler,
    Workflow,
    Service,
    Policy,
    Domain,
    Dal,
    Shared,
    Client,
    Generated,
    Harness,
}

use Layer::*;

impl Layer {
    pub fn at(path: &Path) -> Option<Self> {
        let parts = path
            .iter()
            .map(|p| p.to_str())
            .collect::<Option<Vec<_>>>()?;
        Some(match parts.as_slice() {
            ["desktop"] => Entry,
            ["desktop", "ui"] => Ui,
            ["desktop", "biz", "handler", _] => Handler,
            ["desktop", "biz", "workflow", _] => Workflow,
            ["desktop", "biz", "service", _] => Service,
            ["desktop", "biz", "policy", _] => Policy,
            ["desktop", "biz", "domain", _] => Domain,
            ["desktop", "biz", "dal", "repo", _] => Dal,
            ["desktop", "biz", "shared", "client", _] => Client,
            ["desktop", "biz", "shared", _] => Shared,
            ["internal", "volo_gen"] => Generated,
            ["harness"] => Harness,
            _ => return None,
        })
    }

    pub fn allows(self, target: Self) -> bool {
        match self {
            Entry => matches!(
                target,
                Ui | Handler | Workflow | Service | Dal | Client | Shared
            ),
            Ui => matches!(target, Client | Shared),
            Handler => matches!(target, Service | Workflow | Generated | Shared),
            Workflow => matches!(target, Service | Domain | Policy | Shared),
            Service => matches!(target, Domain | Policy | Shared),
            Policy | Dal => matches!(target, Domain | Shared),
            Client => matches!(target, Generated | Shared),
            Domain | Shared | Generated | Harness => false,
        }
    }

    pub fn allows_external(self, name: &str, kind: Option<&str>) -> bool {
        if self == Workflow
            && kind == Some("dev")
            && matches!(name, "serde" | "serde_json" | "tempfile")
        {
            return true;
        }
        if kind == Some("dev") && name == "tempfile" {
            return matches!(self, Entry | Dal);
        }
        match self {
            Entry => matches!(
                name,
                "tokio"
                    | "getrandom"
                    | "serde"
                    | "serde_json"
                    | "serde_yaml"
                    | "ring"
                    | "base64"
                    | "chrono"
                    | "uuid"
                    | "image"
                    | "url"
            ),
            Ui => name == "iced",
            Client | Workflow if name == "uuid" => true,
            Handler | Client => matches!(name, "tokio" | "volo" | "volo-grpc" | "thiserror"),
            Generated => matches!(name, "volo" | "volo-grpc" | "volo-build" | "pilota"),
            Workflow | Service => name == "thiserror",
            Dal => matches!(name, "thiserror" | "rusqlite"),
            Domain | Policy | Shared => false,
            Harness => matches!(name, "syn" | "proc-macro2" | "serde" | "serde_json"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_are_isolated() {
        for layer in [
            Ui, Handler, Workflow, Service, Policy, Domain, Dal, Client, Shared,
        ] {
            assert!(!layer.allows(layer));
        }
        for layer in [Service, Workflow, Policy, Domain, Ui] {
            assert!(!layer.allows(Generated));
            assert!(!layer.allows(Dal));
            assert!(!layer.allows_external("volo-grpc", None));
        }
        assert!(Handler.allows(Generated) && Client.allows(Generated));
        assert!(Service.allows(Domain) && Workflow.allows(Service));
        assert!(Workflow.allows_external("uuid", None));
        assert!(!Domain.allows_external("uuid", None));
        assert!(!Service.allows_external("uuid", None));
        assert!(Entry.allows_external("ring", None));
        assert!(!Domain.allows_external("ring", None));
        for name in ["base64", "chrono", "uuid", "image", "serde_yaml", "url"] {
            assert!(Entry.allows_external(name, None));
            assert!(!Ui.allows_external(name, None));
        }
        assert!(!Domain.allows(Shared) && !Ui.allows(Service));
    }

    #[test]
    fn sqlite_is_confined_to_storage_and_tempfiles_to_tests() {
        assert!(Dal.allows_external("rusqlite", None));
        for layer in [
            Entry, Ui, Handler, Workflow, Service, Policy, Domain, Client, Shared, Generated,
            Harness,
        ] {
            for kind in [None, Some("dev"), Some("build")] {
                assert!(!layer.allows_external("rusqlite", kind));
            }
        }
        assert!(Dal.allows_external("tempfile", Some("dev")));
        assert!(!Dal.allows_external("tempfile", None));
        assert!(!Domain.allows_external("tempfile", Some("dev")));
        assert!(!Entry.allows_external("tempfile", Some("build")));
        for name in ["serde", "serde_json", "tempfile"] {
            assert!(Workflow.allows_external(name, Some("dev")));
            assert!(!Workflow.allows_external(name, None));
        }
    }

    #[test]
    fn rejects_unclassified_packages() {
        assert_eq!(
            Layer::at(Path::new("desktop/biz/shared/client/health")),
            Some(Client)
        );
        assert_eq!(Layer::at(Path::new("desktop/biz/utils")), None);
        assert_eq!(Layer::at(Path::new("desktop/biz/service/a/side")), None);
    }
}
