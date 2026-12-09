//! After Hours — HR-Lang integration demo
//!
//! Demonstrates calling native-compiled HR-Lang functions from Rust.
//! All functions were compiled from `.hr` source at build time using LLVM.

/// Force-link the HR-Lang runtime library, which provides all extern "C" symbols
/// needed by compiled `.hr` object files (hr_memcpy, hr_oob_panic, hr_str_*, etc.).
extern crate hr_runtime;

fn main() {
    println!("╔══════════════════════════════════════════════════╗");
    println!("║  🔥 After Hours — HR-Lang Integration Demo       ║");
    println!("║  \"What happens after 5pm stays in the binary\"    ║");
    println!("╚══════════════════════════════════════════════════╝");
    println!();

    // ── Performance Reviews ──────────────────────────────────
    println!("📊 Performance Reviews:");
    println!("─────────────────────────────────────────────────");
    for years in [1, 3, 5, 10] {
        let rating = after_hours::performance::rate_employee_safe(years);
        let raise = after_hours::performance::calculate_raise_safe(rating);
        println!("  Employee ({years} yrs): rating = {rating}/10, raise = {raise}%");
    }
    println!();

    // ── Team Vibe Compatibility ──────────────────────────────
    println!("✨ Team Vibe Compatibility:");
    println!("─────────────────────────────────────────────────");
    let score = after_hours::synergy::compatibility_score_safe(42, 77);
    println!("  Employees #42 & #77: compatibility = {score}%");

    let fun = after_hours::synergy::date_night_plan_safe(200);
    println!("  Team offsite ($200 budget): fun factor = {fun}");
    println!();

    // ── Happy Hour ───────────────────────────────────────────
    println!("🍻 Happy Hour Planning:");
    println!("─────────────────────────────────────────────────");
    let team_size = 8;
    let total_drinks = after_hours::drinks::drinks_needed_safe(team_size);
    let tab = after_hours::drinks::bar_tab_safe(total_drinks);
    println!("  Team of {team_size}: {total_drinks} drinks, tab = ${tab}");
    println!();

    println!("✅ All done — clock out and enjoy your evening! 🌙");
}
