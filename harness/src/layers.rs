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

    pub fn allows_external(self, name: &str) -> bool {
        match self {
            Entry => name == "tokio",
            Ui => name == "iced",
            Handler | Client => matches!(name, "tokio" | "volo" | "volo-grpc" | "thiserror"),
            Generated => matches!(name, "volo" | "volo-grpc" | "volo-build" | "pilota"),
            Workflow | Service | Dal => name == "thiserror",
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
            assert!(!layer.allows_external("volo-grpc"));
        }
        assert!(Handler.allows(Generated) && Client.allows(Generated));
        assert!(Service.allows(Domain) && Workflow.allows(Service));
        assert!(!Domain.allows(Shared) && !Ui.allows(Service));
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
