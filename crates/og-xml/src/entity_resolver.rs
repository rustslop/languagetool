/// Java RuleEntityResolver.java:31-34: strip through the last "/resource/", then every "../".
pub fn path_from_lt_resource_folder(system_id: &str) -> String {
    let s = system_id.replace('\\', "/");
    let stripped = s
        .rfind("/resource/")
        .map_or(s.as_str(), |i| &s[i + "/resource/".len()..]);
    let cleaned = stripped.replace("../", "");
    std::path::Path::new(&cleaned)
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

#[derive(Clone, Debug, Default)]
pub struct RuleEntityResolver {
    resource_dirs: Vec<std::path::PathBuf>,
}

impl RuleEntityResolver {
    pub fn with_resource_dirs(resource_dirs: Vec<std::path::PathBuf>) -> Self {
        Self { resource_dirs }
    }

    /// `root` is a languagetool-language-modules dir; scans each module resource dir once.
    pub fn from_lt_modules_root(root: &std::path::Path) -> Self {
        let mut modules: Vec<std::path::PathBuf> = match std::fs::read_dir(root) {
            Ok(entries) => entries.flatten().map(|e| e.path()).collect(),
            Err(_) => Vec::new(),
        };
        modules.sort_unstable();
        let resource_dirs = modules
            .iter()
            .map(|m| m.join("src/main/resources/org/languagetool/resource"))
            .filter(|p| p.is_dir())
            .collect();
        Self { resource_dirs }
    }

    pub fn is_empty(&self) -> bool {
        self.resource_dirs.is_empty()
    }

    /// Only `.ent` systemIds resolve (Java RuleEntityResolver.java:25-27).
    pub fn resolve(&self, system_id: &str) -> Option<std::path::PathBuf> {
        if !system_id.ends_with(".ent") {
            return None;
        }
        let relative = path_from_lt_resource_folder(system_id);
        for dir in &self.resource_dirs {
            let candidate = dir.join(&relative);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::XmlRuleParser;
    use std::path::{Path, PathBuf};

    struct TempDir(PathBuf);

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    impl std::ops::Deref for TempDir {
        type Target = Path;

        fn deref(&self) -> &Path {
            &self.0
        }
    }

    fn temp_root(name: &str) -> TempDir {
        let root = std::env::temp_dir().join(format!(
            "og_xml_entity_resolver_{name}_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        TempDir(root)
    }

    fn write_ent(path: &Path, value: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, format!("<!ENTITY probe \"{value}\">")).unwrap();
    }

    #[test]
    fn path_normalization_matches_the_java_resolver() {
        assert_eq!(
            path_from_lt_resource_folder("../../resource/pt/entities/messages.ent"),
            "pt/entities/messages.ent"
        );
        assert_eq!(
            path_from_lt_resource_folder("pt/entities/messages.ent"),
            "pt/entities/messages.ent"
        );
        assert_eq!(
            path_from_lt_resource_folder("../resource/x/a.ent"),
            "x/a.ent"
        );
        assert_eq!(
            path_from_lt_resource_folder("..\\..\\resource\\pt\\entities\\messages.ent"),
            "pt/entities/messages.ent"
        );
    }

    #[test]
    fn path_normalization_never_escapes_resource_dir() {
        assert_eq!(path_from_lt_resource_folder("/abs/x.ent"), "abs/x.ent");
        assert_eq!(
            path_from_lt_resource_folder("/etc/passwd.ent"),
            "etc/passwd.ent"
        );
        assert_eq!(path_from_lt_resource_folder("....//evil.ent"), "evil.ent");
        assert_eq!(path_from_lt_resource_folder("a/b/../../c.ent"), "a/b/c.ent");
        for system_id in ["/abs/x.ent", "....//evil.ent", "../../etc/passwd.ent"] {
            let relative = path_from_lt_resource_folder(system_id);
            assert!(
                Path::new(&relative).is_relative(),
                "{system_id} -> {relative}"
            );
            assert!(
                !Path::new(&relative)
                    .components()
                    .any(|c| !matches!(c, std::path::Component::Normal(_))),
                "{system_id} -> {relative}"
            );
        }
        let root = temp_root("traversal");
        let resource = root.join("resource");
        write_ent(&root.join("secret.ent"), "secret");
        let resolver = RuleEntityResolver::with_resource_dirs(vec![resource.clone()]);
        assert_eq!(resolver.resolve("....//secret.ent"), None);
        assert_eq!(resolver.resolve("/abs/x.ent"), None);
        assert_ne!(
            resolver.resolve("../secret.ent"),
            Some(root.join("secret.ent"))
        );
    }

    #[test]
    fn nested_variant_ent_resolves_via_derived_resource_dir() {
        let root = temp_root("nested_variant");
        let base = root.join("org/languagetool/rules/pt/pt-PT");
        std::fs::create_dir_all(&base).unwrap();
        write_ent(
            &root.join("org/languagetool/resource/pt/entities/messages.ent"),
            "x",
        );
        let xml = "<!ENTITY % messages SYSTEM \"../../resource/pt/entities/messages.ent\">\n%messages;\n&probe;";
        assert!(
            !base
                .join("../../resource/pt/entities/messages.ent")
                .exists()
        );
        let expanded = XmlRuleParser::expand_entities_with_base(xml, Some(&base));
        assert!(expanded.contains("<!ENTITY probe \"x\">"), "{expanded:?}");
        assert!(!expanded.contains("%messages;"), "{expanded:?}");
        assert!(expanded.ends_with("x"), "{expanded:?}");
    }

    #[test]
    fn naive_path_wins_when_it_exists() {
        let root = temp_root("naive_wins");
        let base = root.join("org/languagetool/rules/pt/pt-PT");
        std::fs::create_dir_all(&base).unwrap();
        write_ent(
            &base.join("../../resource/pt/entities/messages.ent"),
            "naive",
        );
        write_ent(
            &root.join("org/languagetool/resource/pt/entities/messages.ent"),
            "derived",
        );
        let xml = "<!ENTITY % messages SYSTEM \"../../resource/pt/entities/messages.ent\">\n%messages;\n&probe;";
        let expanded = XmlRuleParser::expand_entities_with_base(xml, Some(&base));
        assert!(
            expanded.contains("<!ENTITY probe \"naive\">"),
            "{expanded:?}"
        );
        assert!(!expanded.contains("derived"), "{expanded:?}");
    }

    #[test]
    fn explicit_resolver_handles_foreign_base_dir() {
        let root = temp_root("foreign_base");
        let base = root.join("elsewhere");
        std::fs::create_dir_all(&base).unwrap();
        let resource = root.join("org/languagetool/resource");
        write_ent(&resource.join("pt/entities/messages.ent"), "x");
        let resolver = RuleEntityResolver::with_resource_dirs(vec![resource.clone()]);
        assert_eq!(
            resolver.resolve("../../resource/pt/entities/messages.ent"),
            Some(resource.join("pt/entities/messages.ent"))
        );
        let xml = "<!ENTITY % messages SYSTEM \"../../resource/pt/entities/messages.ent\">\n%messages;\n&probe;";
        let expanded =
            XmlRuleParser::expand_entities_with_resolver(xml, Some(&base), Some(&resolver));
        assert!(expanded.contains("<!ENTITY probe \"x\">"), "{expanded:?}");
        assert!(!expanded.contains("%messages;"), "{expanded:?}");
    }

    #[test]
    fn non_ent_system_id_ignores_resolver() {
        let root = temp_root("non_ent");
        let base = root.join("org/languagetool/rules/pt/pt-PT");
        std::fs::create_dir_all(&base).unwrap();
        write_ent(&root.join("org/languagetool/resource/ent.dtd"), "wrong");
        let resolver =
            RuleEntityResolver::with_resource_dirs(vec![root.join("org/languagetool/resource")]);
        assert_eq!(resolver.resolve("ent.dtd"), None);
        let xml = "<!ENTITY % ext SYSTEM \"ent.dtd\">\n%ext;\n&probe;";
        assert_eq!(
            XmlRuleParser::expand_entities_with_base(xml, Some(&base)),
            xml
        );
        assert_eq!(
            XmlRuleParser::expand_entities_with_resolver(xml, Some(&base), Some(&resolver)),
            xml
        );
    }

    #[test]
    fn from_lt_modules_root_scans_module_resource_dirs() {
        let root = temp_root("lt_modules_root");
        let resource = root.join("pt/src/main/resources/org/languagetool/resource");
        write_ent(&resource.join("pt/entities/messages.ent"), "x");
        let resolver = RuleEntityResolver::from_lt_modules_root(&root);
        assert!(!resolver.is_empty());
        assert_eq!(
            resolver.resolve("../../resource/pt/entities/messages.ent"),
            Some(resource.join("pt/entities/messages.ent"))
        );
        assert!(RuleEntityResolver::default().is_empty());
    }
}
