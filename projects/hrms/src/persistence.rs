//! 📁 JSON file persistence for the HRMS.
//!
//! Save and load the complete HRMS state to/from disk as JSON.

use crate::models::HrmsState;

/// Default path for the HRMS data file.
pub fn default_data_path() -> String {
    "hrms_data.json".to_string()
}

/// Saves the HRMS state to a JSON file on disk.
pub fn save_state(state: &HrmsState, path: &str) -> Result<(), String> {
    let json = serde_json::to_string_pretty(state)
        .map_err(|e| format!("📋 Failed to serialize employee records: {}", e))?;
    std::fs::write(path, json)
        .map_err(|e| format!("📋 Failed to file employee records at '{}': {}", path, e))?;
    Ok(())
}

/// Loads the HRMS state from a JSON file on disk.
pub fn load_state(path: &str) -> Result<HrmsState, String> {
    let json = std::fs::read_to_string(path).map_err(|e| {
        format!(
            "📋 Failed to retrieve employee records from '{}': {}",
            path, e
        )
    })?;
    let state: HrmsState = serde_json::from_str(&json)
        .map_err(|e| format!("📋 Failed to decode employee records: {}", e))?;
    Ok(state)
}
