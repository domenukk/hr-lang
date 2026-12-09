//! Parses `hookups.toml` — HR-Lang's dependency and export manifest.
//!
//! Supports both directions:
//! - `[flings]` — importing external Rust crates into HR-Lang
//! - `[exports]` — exporting HR-Lang modules as a Rust crate

use std::collections::HashMap;

use serde::Deserialize;

/// Top-level manifest structure.
#[derive(Debug, Deserialize, Default)]
pub struct HookupsManifest {
    /// Project metadata.
    pub project: Option<ProjectConfig>,
    /// External crate imports ("flings").
    #[serde(default)]
    pub flings: HashMap<String, FlingConfig>,
    /// HR-Lang → Rust crate exports.
    pub exports: Option<ExportConfig>,
    /// Global rename dictionary (original → HR name).
    #[serde(default)]
    pub rename: HashMap<String, String>,
}

/// Project metadata.
#[derive(Debug, Deserialize)]
pub struct ProjectConfig {
    pub name: Option<String>,
    pub edition: Option<String>,
}

/// Configuration for a single external crate import.
#[derive(Debug, Deserialize)]
pub struct FlingConfig {
    /// Crate version requirement.
    pub version: Option<String>,
    /// HR-Lang module alias (e.g., `regex` → `rx`).
    #[serde(rename = "as")]
    pub alias: Option<String>,
    /// Additional cargo features to enable.
    #[serde(default)]
    pub features: Vec<String>,
    /// Explicit function exposure list (e.g., `"new -> ayo"`).
    #[serde(default)]
    pub expose: Vec<String>,
}

/// Configuration for exporting HR-Lang modules as a Rust crate.
#[derive(Debug, Deserialize)]
pub struct ExportConfig {
    /// Crate name for the exported package.
    pub name: Option<String>,
    /// Crate version.
    pub version: Option<String>,
    /// Crate description.
    pub description: Option<String>,
    /// Source file → module export mappings.
    #[serde(default)]
    pub modules: HashMap<String, ExportModuleConfig>,
}

/// Configuration for a single exported module.
#[derive(Debug, Deserialize)]
pub struct ExportModuleConfig {
    /// Functions to export (empty or `["*"]` means all).
    #[serde(default)]
    pub functions: Vec<String>,
    /// Rust module name in the exported crate.
    #[serde(rename = "as")]
    pub alias: Option<String>,
}

impl HookupsManifest {
    /// Loads and parses a `hookups.toml` file.
    pub fn load(path: &str) -> Result<Self, String> {
        let content = std::fs::read_to_string(path)
            .map_err(|e| format!("📁 Failed to read '{path}': {e}"))?;
        Self::parse(&content)
    }

    /// Parses a TOML string into a manifest.
    pub fn parse(content: &str) -> Result<Self, String> {
        toml::from_str(content).map_err(|e| format!("💥 Failed to parse hookups.toml: {e}"))
    }

    /// Returns the HR-Lang module alias for a crate, falling back to the
    /// crate name with hyphens replaced by underscores.
    pub fn module_alias(&self, crate_name: &str) -> String {
        self.flings
            .get(crate_name)
            .and_then(|f| f.alias.clone())
            .unwrap_or_else(|| crate_name.replace('-', "_"))
    }

    /// Returns per-function renames declared in a fling's `expose` list.
    /// Parses entries like `"new -> ayo"` into `(original, hr_name)`.
    pub fn fling_renames(&self, crate_name: &str) -> HashMap<String, String> {
        let mut renames = HashMap::default();
        if let Some(fling) = self.flings.get(crate_name) {
            for entry in &fling.expose {
                if let Some((original, hr_name)) = parse_rename_entry(entry) {
                    renames.insert(original, hr_name);
                }
            }
        }
        renames
    }
}

/// Parses a rename entry like `"new -> ayo"` or `"Regex::new -> ayo"`.
/// Returns `(function_name, hr_name)`.
fn parse_rename_entry(entry: &str) -> Option<(String, String)> {
    let parts: Vec<&str> = entry.splitn(2, "->").collect();
    if parts.len() == 2 {
        let original = parts[0].trim();
        let hr_name = parts[1].trim();
        // Strip type prefix (e.g., "Regex::new" → "new")
        let func_name = match original.rsplit("::").next() {
            Some(short) => short,
            None => original,
        };
        Some((func_name.to_string(), hr_name.to_string()))
    } else {
        None // No rename, just an exposure (e.g., "Value::is_string")
    }
}

impl FlingConfig {
    /// Returns the list of explicitly out function names (without renames).
    pub fn exposed_functions(&self) -> Vec<String> {
        self.expose
            .iter()
            .map(|entry| {
                // Strip "-> hr_name" suffix if present
                let base = match entry.split("->").next() {
                    Some(lhs) => lhs.trim(),
                    None => entry.trim(),
                };
                // Strip type prefix
                match base.rsplit("::").next() {
                    Some(short) => short.to_string(),
                    None => base.to_string(),
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_TOML: &str = r#"
[project]
name = "test-project"
edition = "69"

[flings.regex]
version = "1"
as = "rx"
expose = ["new -> ayo", "is_match -> vibes_with"]

[flings.serde_json]
version = "1"
as = "json"

[exports]
name = "my-export"
version = "0.1.0"

[exports.modules]
"examples/factorial.hr" = { functions = ["factorial", "fibonacci"], as = "math" }

[rename]
"new" = "ayo"
"push" = "yeet"
"custom_fn" = "spicy_fn"
"#;

    #[test]
    fn test_parse_manifest() {
        let manifest = HookupsManifest::parse(SAMPLE_TOML).unwrap();
        assert_eq!(
            manifest.project.as_ref().unwrap().name.as_deref(),
            Some("test-project")
        );
        assert_eq!(
            manifest.project.as_ref().unwrap().edition.as_deref(),
            Some("69")
        );
    }

    #[test]
    fn test_fling_config() {
        let manifest = HookupsManifest::parse(SAMPLE_TOML).unwrap();
        assert_eq!(manifest.module_alias("regex"), "rx");
        assert_eq!(manifest.module_alias("serde_json"), "json");
        assert_eq!(manifest.module_alias("unknown_crate"), "unknown_crate");
    }

    #[test]
    fn test_fling_renames() {
        let manifest = HookupsManifest::parse(SAMPLE_TOML).unwrap();
        let renames = manifest.fling_renames("regex");
        assert_eq!(renames.get("new"), Some(&"ayo".to_string()));
        assert_eq!(renames.get("is_match"), Some(&"vibes_with".to_string()));
    }

    #[test]
    fn test_export_config() {
        let manifest = HookupsManifest::parse(SAMPLE_TOML).unwrap();
        let exports = manifest.exports.as_ref().unwrap();
        assert_eq!(exports.name.as_deref(), Some("my-export"));
        let math_module = exports.modules.get("examples/factorial.hr").unwrap();
        assert_eq!(math_module.alias.as_deref(), Some("math"));
        assert_eq!(math_module.functions, vec!["factorial", "fibonacci"]);
    }

    #[test]
    fn test_global_renames() {
        let manifest = HookupsManifest::parse(SAMPLE_TOML).unwrap();
        assert_eq!(manifest.rename.get("push"), Some(&"yeet".to_string()));
        assert_eq!(
            manifest.rename.get("custom_fn"),
            Some(&"spicy_fn".to_string())
        );
    }

    #[test]
    fn test_parse_rename_entry() {
        assert_eq!(
            parse_rename_entry("new -> ayo"),
            Some(("new".to_string(), "ayo".to_string()))
        );
        assert_eq!(
            parse_rename_entry("Regex::new -> ayo"),
            Some(("new".to_string(), "ayo".to_string()))
        );
        assert_eq!(parse_rename_entry("just_a_name"), None);
    }
}
