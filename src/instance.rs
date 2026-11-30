use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Keeps a second Vespera from running against the same session.
///
/// The lock lives in a file and is released by the kernel when the process exits,
/// so a crashed instance never leaves a stale lock behind.
pub struct SingleInstance {
    _file: File,
}

impl SingleInstance {
    /// Take the instance lock, or return `None` when another process already holds it.
    pub fn acquire() -> io::Result<Option<Self>> {
        Self::acquire_at(&lock_path())
    }

    /// Process id of the instance that currently holds the lock, when it is readable.
    pub fn holder_pid() -> Option<u32> {
        holder_pid_at(&lock_path())
    }

    fn acquire_at(path: &Path) -> io::Result<Option<Self>> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(path)?;

        match file.try_lock() {
            Ok(()) => {
                file.set_len(0)?;
                file.seek(SeekFrom::Start(0))?;
                writeln!(file, "{}", std::process::id())?;
                file.flush()?;
                Ok(Some(Self { _file: file }))
            }
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }
}

fn holder_pid_at(path: &Path) -> Option<u32> {
    let mut contents = String::new();
    File::open(path).ok()?.read_to_string(&mut contents).ok()?;
    contents.trim().parse().ok()
}

fn lock_path() -> PathBuf {
    if let Some(dir) = non_empty_env("XDG_RUNTIME_DIR") {
        return dir.join("vespera.lock");
    }
    if let Some(dir) = non_empty_env("XDG_CACHE_HOME") {
        return dir.join("vespera").join("instance.lock");
    }
    if let Some(home) = non_empty_env("HOME") {
        return home.join(".cache").join("vespera").join("instance.lock");
    }
    std::env::temp_dir().join("vespera.lock")
}

fn non_empty_env(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    fn temp_path() -> PathBuf {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "vespera-instance-test-{}-{id}.lock",
            std::process::id()
        ))
    }

    #[test]
    fn second_instance_is_refused_until_the_first_exits() {
        let path = temp_path();

        let first = SingleInstance::acquire_at(&path).unwrap();
        assert!(first.is_some());
        assert_eq!(holder_pid_at(&path), Some(std::process::id()));
        assert!(SingleInstance::acquire_at(&path).unwrap().is_none());

        drop(first);
        // A child forked by a parallel test can briefly inherit the lock descriptor
        // between fork and exec. Retry until it has closed.
        let mut reacquired = None;
        for _ in 0..100 {
            match SingleInstance::acquire_at(&path).unwrap() {
                Some(instance) => {
                    reacquired = Some(instance);
                    break;
                }
                None => std::thread::sleep(std::time::Duration::from_millis(2)),
            }
        }
        assert!(reacquired.is_some());

        let _ = std::fs::remove_file(&path);
    }
}
