//! 📝 Audit logging for the HRMS.
//!
//! Tracks all significant actions performed in the system.

use crate::models::{format_timestamp, AuditEntry, HrmsState};

/// Logs an action to the HRMS audit trail.
pub fn log_action(state: &mut HrmsState, actor: &str, action: &str, details: &str) {
    let entry = AuditEntry {
        timestamp: format_timestamp(),
        actor: actor.to_string(),
        action: action.to_string(),
        details: details.to_string(),
    };
    state.audit_log.push(entry);
}

/// Formats the audit log as a human-readable text report.
pub fn format_audit_report(state: &HrmsState) -> String {
    let mut report = String::new();
    report.push_str("📝 Audit Trail Report\n");
    report.push_str("══════════════════════════════════════\n");
    if state.audit_log.is_empty() {
        report.push_str("  No audit entries recorded.\n");
    } else {
        for entry in &state.audit_log {
            report.push_str(&format!(
                "  [{}] {} | {} — {}\n",
                entry.timestamp, entry.actor, entry.action, entry.details
            ));
        }
    }
    report.push_str("══════════════════════════════════════\n");
    report.push_str(&format!("Total entries: {}\n", state.audit_log.len()));
    report
}
