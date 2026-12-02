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
    fn second_instance_is_refused_until_every_holder_exits() {
        let path = temp_path();

        let first = SingleInstance::acquire_at(&path).unwrap().unwrap();
        assert_eq!(holder_pid_at(&path), Some(std::process::id()));
        assert!(SingleInstance::acquire_at(&path).unwrap().is_none());

        // flock lives on the open file description, so a forked child that has
        // not execed yet keeps the lock after the parent drops it. Simulate that
        // copy deterministically instead of racing a scheduler.
        let inherited = first._file.try_clone().unwrap();
        drop(first);
        assert!(
            SingleInstance::acquire_at(&path).unwrap().is_none(),
            "the lock was released while a copy of its descriptor was still open"
        );

        drop(inherited);
        // The remaining wait only covers a descriptor inherited by a parallel
        // test's fork. The deadline is generous and reports the elapsed time
        // instead of silently sleeping a fixed number of rounds.
        let started = std::time::Instant::now();
        let deadline = started + std::time::Duration::from_secs(5);
        let reacquired = loop {
            if let Some(instance) = SingleInstance::acquire_at(&path).unwrap() {
                break instance;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the lock was still held {:?} after every holder exited",
                started.elapsed()
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        };
        assert_eq!(holder_pid_at(&path), Some(std::process::id()));
        drop(reacquired);

        let _ = std::fs::remove_file(&path);
    }
}
