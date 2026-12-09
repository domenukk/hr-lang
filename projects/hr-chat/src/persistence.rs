//! 📁 JSON file persistence for HR-Chat.
//!
//! Saves and loads the complete chat state to/from disk as JSON.

use crate::models::ChatState;

/// Default path for the chat data file.
pub const DEFAULT_DATA_PATH: &str = "hr_chat_data.json";

/// Saves the chat state to a JSON file on disk.
pub fn save_state(state: &ChatState, path: &str) -> Result<(), String> {
    let json = serde_json::to_string_pretty(state)
        .map_err(|e| format!("📋 Failed to serialize chat records: {}", e))?;
    std::fs::write(path, json)
        .map_err(|e| format!("📋 Failed to save chat data at '{}': {}", path, e))?;
    Ok(())
}

/// Loads the chat state from a JSON file on disk.
pub fn load_state(path: &str) -> Result<ChatState, String> {
    let json = std::fs::read_to_string(path)
        .map_err(|e| format!("📋 Failed to read chat data from '{}': {}", path, e))?;
    let state: ChatState =
        serde_json::from_str(&json).map_err(|e| format!("📋 Failed to decode chat data: {}", e))?;
    Ok(state)
}

/// Saves the chat state, creating parent directories if needed.
pub fn save_state_ensuring_dir(state: &ChatState, path: &str) -> Result<(), String> {
    if let Some(parent) = std::path::Path::new(path).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("📋 Failed to create directory for '{}': {}", path, e))?;
        }
    }
    save_state(state, path)
}
