//! Sub-Linear Operations Budget (`slob(N)`) runtime state machine for compiled HR-Lang binaries.

use std::{
    cell::Cell,
    os::raw::c_char,
    sync::{Mutex, OnceLock},
};

use rustc_hash::FxHashMap;

use crate::from_c_str;

const SLOB_MAX_STRIKES: usize = 3;
const SLOB_GRADUATION_PASSES: usize = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
enum SlobEntry {
    Satisfactory,
    OnSlob {
        strikes: usize,
        limit_steps: u64,
        consecutive_passes: usize,
    },
    Fired,
}

thread_local! {
    static SLOB_STEPS: Cell<u64> = const { Cell::new(0) };
}
static SLOB_STATES: OnceLock<Mutex<FxHashMap<String, SlobEntry>>> = OnceLock::new();

fn slob_states() -> &'static Mutex<FxHashMap<String, SlobEntry>> {
    SLOB_STATES.get_or_init(|| Mutex::new(FxHashMap::default()))
}

/// Resets the calling thread's SLOB step counter and global per-function state table.
#[no_mangle]
pub extern "C" fn hr_slob_reset() {
    SLOB_STEPS.with(|steps| steps.set(0));
    crate::lock_recover(slob_states()).clear();
}

/// Increments the calling thread's SLOB statement step counter by 1.
#[no_mangle]
pub extern "C" fn hr_slob_step() {
    SLOB_STEPS.with(|steps| steps.set(steps.get().wrapping_add(1)));
}

/// Checks whether the function is `Fired` upon entry, and returns the thread's current step counter.
///
/// # Safety
/// `name_ptr` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_slob_enter(name_ptr: *const c_char) -> i64 {
    let name = unsafe { from_c_str(name_ptr) };
    let is_fired = crate::lock_recover(slob_states())
        .get(name)
        .is_some_and(|st| *st == SlobEntry::Fired);
    if is_fired {
        eprintln!(
            "💥 HR DISMISSAL: Function '{}' was fired for persistent underperformance under its SLOB. Access denied! 🚪",
            name
        );
        std::process::exit(1);
    }
    SLOB_STEPS.with(Cell::get) as i64
}

/// Evaluates the elapsed steps at function exit and updates the SLOB state machine.
///
/// # Safety
/// `name_ptr` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_slob_exit(name_ptr: *const c_char, limit_steps: i64, start_steps: i64) {
    let name = unsafe { from_c_str(name_ptr) };
    let limit = limit_steps.max(0) as u64;
    let current_steps = SLOB_STEPS.with(Cell::get);
    let elapsed_steps = current_steps.saturating_sub(start_steps.max(0) as u64);

    let mut messages = Vec::new();
    {
        let mut map = crate::lock_recover(slob_states());
        let current_state = match map.get(name) {
            Some(state) => state.clone(),
            None => SlobEntry::Satisfactory,
        };
        let mut new_state = current_state.clone();

        match current_state {
            SlobEntry::Satisfactory => {
                if elapsed_steps > limit {
                    new_state = SlobEntry::OnSlob {
                        strikes: 1,
                        limit_steps: limit,
                        consecutive_passes: 0,
                    };
                    messages.push(format!(
                        "⚠️  [HR] SLOB WARNING: Function '{}' exceeded its {} step limit (took {} steps). It has been placed on a Sub-Linear Operations Budget (SLOB). Strike 1/3! 📊",
                        name, limit, elapsed_steps
                    ));
                }
            }
            SlobEntry::OnSlob {
                mut strikes,
                limit_steps: stored_limit,
                mut consecutive_passes,
            } => {
                if elapsed_steps > stored_limit {
                    strikes += 1;
                    consecutive_passes = 0;
                    messages.push(format!(
                        "⚠️  [HR] SLOB WARNING: Function '{}' underperformed again under its SLOB (took {} steps, limit {} steps). Strike {}/3! 📊",
                        name, elapsed_steps, stored_limit, strikes
                    ));
                    if strikes >= SLOB_MAX_STRIKES {
                        new_state = SlobEntry::Fired;
                        messages.push(format!(
                            "💥 [HR] DISMISSAL: Function '{}' has failed its SLOB and is officially FIRED. Effective immediately. 📄",
                            name
                        ));
                    } else {
                        new_state = SlobEntry::OnSlob {
                            strikes,
                            limit_steps: stored_limit,
                            consecutive_passes,
                        };
                    }
                } else {
                    consecutive_passes += 1;
                    if consecutive_passes >= SLOB_GRADUATION_PASSES {
                        new_state = SlobEntry::Satisfactory;
                        messages.push(format!(
                            "✅ [HR] SLOB GRADUATION: Function '{}' has shown sustained improvement and successfully graduated from its SLOB! 🎉",
                            name
                        ));
                    } else {
                        new_state = SlobEntry::OnSlob {
                            strikes,
                            limit_steps: stored_limit,
                            consecutive_passes,
                        };
                        messages.push(format!(
                            "ℹ️  [HR] SLOB PROGRESS: Function '{}' met its performance target (took {} steps). Needs {} more consecutive passing run(s) to graduate. 📈",
                            name, elapsed_steps, SLOB_GRADUATION_PASSES - consecutive_passes
                        ));
                    }
                }
            }
            SlobEntry::Fired => {}
        }

        if new_state != current_state {
            map.insert(name.to_string(), new_state);
        }
    }

    for msg in messages {
        eprintln!("{msg}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_slob_steps_are_thread_local() {
        hr_slob_reset();
        hr_slob_step();
        hr_slob_step();
        let before = SLOB_STEPS.with(Cell::get);
        assert_eq!(before, 2);

        let worker_steps = std::thread::spawn(|| {
            assert_eq!(SLOB_STEPS.with(Cell::get), 0);
            for _ in 0..5 {
                hr_slob_step();
            }
            SLOB_STEPS.with(Cell::get)
        })
        .join()
        .expect("join worker");
        assert_eq!(worker_steps, 5);
        assert_eq!(SLOB_STEPS.with(Cell::get), 2);
        hr_slob_reset();
        assert_eq!(SLOB_STEPS.with(Cell::get), 0);
    }
}
