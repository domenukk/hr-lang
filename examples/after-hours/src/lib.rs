//! After Hours — HR-Lang native bindings
//!
//! Functions from `.hr` source files are compiled to native code at build time
//! and exposed here as safe Rust wrappers around `extern "C"` declarations.

/// Performance review functions — compiled from `performance_review.hr`.
pub mod performance {
    extern "C" {
        fn rate_employee(years: i64) -> i64;
        fn calculate_raise(rating: i64) -> i64;
    }

    /// Rate an employee based on years of service (1-10 scale).
    pub fn rate_employee_safe(years: i64) -> i64 {
        unsafe { rate_employee(years) }
    }

    /// Calculate raise percentage from a performance rating.
    pub fn calculate_raise_safe(rating: i64) -> i64 {
        unsafe { calculate_raise(rating) }
    }
}

/// Team synergy functions — compiled from `team_synergy.hr`.
pub mod synergy {
    extern "C" {
        fn compatibility_score(emp_a: i64, emp_b: i64) -> i64;
        fn date_night_plan(budget: i64) -> i64;
    }

    /// Calculate compatibility score between two employees (0-100).
    pub fn compatibility_score_safe(emp_a: i64, emp_b: i64) -> i64 {
        unsafe { compatibility_score(emp_a, emp_b) }
    }

    /// Plan a team offsite and get the fun factor for a given budget.
    pub fn date_night_plan_safe(budget: i64) -> i64 {
        unsafe { date_night_plan(budget) }
    }
}

/// Happy hour functions — compiled from `happy_hour.hr`.
pub mod drinks {
    extern "C" {
        fn drinks_needed(team_size: i64) -> i64;
        fn bar_tab(num_drinks: i64) -> i64;
    }

    /// Calculate drinks needed for a team outing.
    pub fn drinks_needed_safe(team_size: i64) -> i64 {
        unsafe { drinks_needed(team_size) }
    }

    /// Calculate the total bar tab including tip.
    pub fn bar_tab_safe(num_drinks: i64) -> i64 {
        unsafe { bar_tab(num_drinks) }
    }
}
