//! HR-Lang Crate Integration Example
//!
//! This crate demonstrates how to include `.hr` source files in a Rust crate
//! using a `build.rs` script. The build script validates HR-Lang source at
//! compile time and generates callable Rust bindings that interpret the
//! embedded HR code at runtime.

// Include the auto-generated HR-Lang bindings from the build script.
include!(concat!(env!("OUT_DIR"), "/hr_bindings.rs"));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_greetings_hr_runs_successfully() {
        let output = hr_run_greetings().expect("HR program failed to run");
        assert!(
            !output.is_empty(),
            "HR program produced no output — someone's slacking!"
        );
    }

    #[test]
    fn test_greetings_hr_welcome_message() {
        let output = hr_run_greetings().expect("HR program failed to run");
        assert!(
            output[0].contains("Welcome aboard"),
            "Expected welcome message, got: {}",
            output[0]
        );
    }

    #[test]
    fn test_greetings_hr_bonus_calculation() {
        let output = hr_run_greetings().expect("HR program failed to run");
        // The program calls calculate_bonus(5) which should return 5 * 100 = 500
        assert!(
            output.iter().any(|line| line == "500"),
            "Expected bonus of 500 in output, got: {output:?}"
        );
    }
}
