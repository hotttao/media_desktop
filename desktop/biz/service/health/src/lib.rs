//! The status describes this process only, never website or worker readiness.

pub const SERVICE: &str = "media-desktop";

#[derive(Debug, PartialEq, Eq)]
pub struct UnknownService;

pub fn check(service: &str) -> Result<&'static str, UnknownService> {
    match service {
        "" | SERVICE => Ok(env!("CARGO_PKG_VERSION")),
        _ => Err(UnknownService),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_claims_an_external_service_is_ready() {
        assert_eq!(check(""), Ok(env!("CARGO_PKG_VERSION")));
        assert_eq!(check(SERVICE), check(""));
        assert_eq!(check("doubao"), Err(UnknownService));
    }
}
