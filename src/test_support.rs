//! Process-wide isolation for unit tests that write Vespera's state directory.
//! Tests that inspect discovery data use the explicit-ignored entry points, so
//! they never read `XDG_STATE_HOME` while another test overrides it.

use std::cell::Cell;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

/// Environment changes are process-global, so `TempHome` holds this lock for
/// as long as its override is active.
static ENV_LOCK: Mutex<()> = Mutex::new(());

thread_local! {
    /// A second `TempHome` on the same thread would deadlock on `ENV_LOCK`.
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
}

struct ActiveGuard;

impl ActiveGuard {
    fn acquire() -> Self {
        ACTIVE.with(|active| {
            assert!(!active.replace(true), "TempHome is not reentrant");
        });
        ActiveGuard
    }
}

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        ACTIVE.with(|active| active.set(false));
    }
}

/// Owns a per-test temp directory plus a temporary `XDG_STATE_HOME`, restoring
/// the previous value on drop. The guard serializes tests using this harness so
/// their environment overrides never interleave. One instance per test: a
/// second instance on the same thread fails with a clear panic.
pub(crate) struct TempHome {
    path: PathBuf,
    state: PathBuf,
    previous_state: Option<OsString>,
    _active: ActiveGuard,
    _guard: MutexGuard<'static, ()>,
}

impl TempHome {
    pub(crate) fn new(name: &str) -> Self {
        let active = ActiveGuard::acquire();
        let guard = ENV_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let home = std::env::var_os("HOME").expect("HOME");
        let path = PathBuf::from(home)
            .join(".cache")
            .join(format!("vespera-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        let state = path.join("state");
        fs::create_dir_all(&state).unwrap();
        let previous_state = std::env::var_os("XDG_STATE_HOME");
        // SAFETY: `TempHome` is the only test code that mutates the environment,
        // and this lock keeps every one of those overrides serialized. Drop
        // restores the value while the lock is still held.
        unsafe {
            std::env::set_var("XDG_STATE_HOME", &state);
        }
        TempHome {
            path,
            state,
            previous_state,
            _active: active,
            _guard: guard,
        }
    }

    pub(crate) fn path(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }

    pub(crate) fn root(&self) -> &Path {
        &self.path
    }

    pub(crate) fn state(&self) -> &Path {
        &self.state
    }
}

impl Drop for TempHome {
    fn drop(&mut self) {
        // SAFETY: see `new`; the guard field is dropped after this body runs.
        unsafe {
            match self.previous_state.take() {
                Some(value) => std::env::set_var("XDG_STATE_HOME", value),
                None => std::env::remove_var("XDG_STATE_HOME"),
            }
        }
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::TempHome;

    #[test]
    #[should_panic(expected = "TempHome is not reentrant")]
    fn a_second_temp_home_on_one_thread_fails_clearly() {
        let _home = TempHome::new("reentrant-check");
        let _second = TempHome::new("reentrant-check");
    }
}
