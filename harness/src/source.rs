use crate::{Check, Layer};
use std::{fs, path::Path};
use syn::{
    ItemUse, Macro, Visibility,
    visit::{self, Visit},
};

pub fn check_dir(dir: &Path, layer: Layer) -> Check {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_symlink() {
            return Err(format!("source symlink: {}", path.display()).into());
        }
        if path.is_dir() {
            check_dir(&path, layer)?;
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let mut rules = Rules {
                layer,
                errors: Vec::new(),
            };
            let file = syn::parse_file(&fs::read_to_string(&path)?)
                .map_err(|e| format!("{}: {e}", path.display()))?;
            rules.visit_file(&file);
            if !rules.errors.is_empty() {
                return Err(format!("{}: {}", path.display(), rules.errors.join(", ")).into());
            }
        }
    }
    Ok(())
}

struct Rules {
    layer: Layer,
    errors: Vec<String>,
}

impl Rules {
    fn reject(&mut self, span: proc_macro2::Span, reason: &str) {
        self.errors
            .push(format!("line {}: {reason}", span.start().line));
    }
}

impl<'ast> Visit<'ast> for Rules {
    fn visit_item_use(&mut self, item: &'ast ItemUse) {
        if matches!(self.layer, Layer::Handler | Layer::Client)
            && matches!(item.vis, Visibility::Public(_))
        {
            self.reject(
                item.use_token.span,
                "adapters must expose their own types, no public re-exports",
            );
        }
        visit::visit_item_use(self, item);
    }

    fn visit_attribute(&mut self, attr: &'ast syn::Attribute) {
        if attr.path().is_ident("path") {
            self.reject(attr.pound_token.span, "keep modules inside their crate");
        }
        visit::visit_attribute(self, attr);
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        if mac
            .path
            .segments
            .last()
            .is_some_and(|seg| seg.ident == "include")
        {
            self.reject(
                mac.bang_token.span,
                "include! is reserved for generated code",
            );
        }
        visit::visit_macro(self, mac);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_source_inclusion_and_public_adapter_exports() -> syn::Result<()> {
        let mut rules = Rules {
            layer: Layer::Client,
            errors: Vec::new(),
        };
        let file = syn::parse_file(
            r#"
            use volo_gen::desktop::health as wire;
            pub use wire::{CheckResponse as Report};
            #[path="../other.rs"] mod other;
            include!("other.rs");
        "#,
        )?;
        rules.visit_file(&file);
        assert_eq!(rules.errors.len(), 3);
        Ok(())
    }
}
