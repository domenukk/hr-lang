//! HR-Lang auto-rename engine.
//!
//! Maps boring Rust function names to suggestive HR-Lang equivalents.
//! Supports a built-in dictionary, configurable overrides from `hookups.toml`,
//! and bidirectional lookup (HR → Rust for exports).

use rustc_hash::FxHashMap as HashMap;

/// The rename engine: maps original Rust names ↔ HR-Lang names.
pub struct RenameEngine {
    /// original_name → hr_name
    forward: HashMap<String, String>,
    /// hr_name → original_name (reverse index, built lazily)
    reverse: HashMap<String, String>,
}

impl RenameEngine {
    /// Creates a new engine with the built-in HR-Lang rename dictionary.
    pub fn new() -> Self {
        let forward = Self::builtin_dictionary();
        let reverse = forward
            .iter()
            .map(|(k, v)| (v.clone(), k.clone()))
            .collect();
        Self { forward, reverse }
    }

    /// Applies overrides from a parsed `[rename]` table.
    /// Overrides replace existing mappings and add new ones.
    pub fn apply_overrides<'a>(
        &mut self,
        overrides: impl IntoIterator<Item = (&'a String, &'a String)>,
    ) {
        for (original, hr_name) in overrides {
            // Remove old reverse mapping if the original was already mapped
            if let Some(old_hr) = self.forward.get(original) {
                self.reverse.remove(old_hr);
            }
            self.forward.insert(original.clone(), hr_name.clone());
            self.reverse.insert(hr_name.clone(), original.clone());
        }
    }

    /// Renames a Rust identifier to its HR-Lang equivalent.
    /// Returns the original name unchanged if no mapping exists.
    pub fn to_hr(&self, original: &str) -> String {
        self.forward
            .get(original)
            .cloned()
            .unwrap_or_else(|| original.to_string())
    }

    /// Reverse-renames an HR-Lang identifier back to its Rust equivalent.
    /// Returns the HR name unchanged if no reverse mapping exists.
    pub fn to_rust(&self, hr_name: &str) -> String {
        self.reverse
            .get(hr_name)
            .cloned()
            .unwrap_or_else(|| hr_name.to_string())
    }

    /// Checks whether a given name (HR or original) is known.
    pub fn is_known(&self, name: &str) -> bool {
        self.forward.contains_key(name) || self.reverse.contains_key(name)
    }

    /// Returns all forward mappings (original → HR).
    pub fn all_mappings(&self) -> &HashMap<String, String> {
        &self.forward
    }

    /// The built-in HR-Lang rename dictionary.
    fn builtin_dictionary() -> HashMap<String, String> {
        let pairs: &[(&str, &str)] = &[
            // Construction & destruction
            ("new", "ayo"),
            ("default", "stock"),
            ("from_str", "yoink"),
            ("to_string", "thread"),
            ("clone", "rebound"),
            ("drop", "dump"),
            // Data access
            ("get", "peek_at"),
            ("set", "put_on"),
            ("insert", "crash"),
            ("remove", "ghost"),
            ("contains", "vibes_with"),
            ("is_empty", "big_sad"),
            ("len", "size"),
            // Search & transform
            ("find", "sus"),
            ("find_iter", "mega_sus"),
            ("replace", "makeover"),
            ("replace_all", "full_makeover"),
            ("split", "break_up"),
            ("join", "link_up"),
            ("trim", "clean_up"),
            ("parse", "digest"),
            // Collections
            ("push", "yeet"),
            ("pop", "withdraw"),
            ("sort", "lineup"),
            ("filter", "screen"),
            ("map", "transform"),
            ("iter", "scroll_through"),
            ("collect", "loot"),
            ("count", "tally"),
            ("sum", "tldr"),
            ("min", "lowest"),
            ("max", "peak"),
            ("fold", "wrap_up"),
            // I/O & networking
            ("read", "binge"),
            ("write", "rant"),
            ("close", "ghost"),
            ("open", "open_up"),
            ("send", "spill"),
            ("recv", "vibe_check"),
            ("connect", "tap_in"),
            ("listen", "eavesdrop"),
            ("accept", "let_in"),
            ("bind", "commit"),
            // Concurrency
            ("lock", "lock_down"),
            ("unlock", "release"),
            ("sleep", "nap"),
            // Formatting & display
            ("format", "dress_up"),
            ("display", "flex"),
            ("debug", "expose"),
            // Error handling
            ("unwrap", "full_send"),
            ("expect", "demand"),
            ("error", "oops"),
            // Regex-specific
            ("is_match", "vibes_with"),
            ("captures", "busted"),
        ];

        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }
}

impl Default for RenameEngine {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_builtin_renames() {
        let engine = RenameEngine::new();
        assert_eq!(engine.to_hr("new"), "ayo");
        assert_eq!(engine.to_hr("push"), "yeet");
        assert_eq!(engine.to_hr("is_match"), "vibes_with");
    }

    #[test]
    fn test_unknown_passthrough() {
        let engine = RenameEngine::new();
        assert_eq!(engine.to_hr("some_custom_func"), "some_custom_func");
    }

    #[test]
    fn test_reverse_lookup() {
        let engine = RenameEngine::new();
        assert_eq!(engine.to_rust("ayo"), "new");
        assert_eq!(engine.to_rust("yeet"), "push");
    }

    #[test]
    fn test_overrides() {
        let mut engine = RenameEngine::new();
        let mut overrides = HashMap::default();
        overrides.insert("new".to_string(), "birth".to_string());
        overrides.insert("custom".to_string(), "bespoke".to_string());
        engine.apply_overrides(&overrides);

        assert_eq!(engine.to_hr("new"), "birth");
        assert_eq!(engine.to_hr("custom"), "bespoke");
        assert_eq!(engine.to_rust("birth"), "new");
        assert_eq!(engine.to_rust("bespoke"), "custom");
        // Old HR name for "new" no longer reverse-maps
        assert_eq!(engine.to_rust("ayo"), "ayo");
    }
}
