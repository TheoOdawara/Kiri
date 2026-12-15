//! Kiri's log: JSON lines under `~/.kiri/logs`, readable only by their owner on Unix.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use thiserror::Error;

const LOG_ROTATION_BYTES: u64 = 10 * 1024 * 1024;

/// Why the log could not start.
#[derive(Debug, Error)]
pub enum LoggingError {
    /// The home directory is unset or empty.
    #[error("Kiri cannot find your home directory.")]
    NoHome,
    /// `~/.kiri` could not be created or restricted to its owner.
    #[error("Could not secure {}: {cause}", path.display())]
    Insecure {
        /// The directory.
        path: PathBuf,
        /// What the OS answered.
        cause: io::Error,
    },
}

/// Secures `~/.kiri`, rotates a full log, and sends this process's events to the log.
pub fn start() -> Result<(), LoggingError> {
    let home = crate::env::home_directory()
        .filter(|home| !home.as_os_str().is_empty())
        .ok_or(LoggingError::NoHome)?;
    let kiri_dir = home.join(".kiri");
    secure_directory(&kiri_dir).map_err(|cause| LoggingError::Insecure {
        path: kiri_dir.clone(),
        cause,
    })?;
    let log_path = kiri_dir.join("logs").join("kiri.jsonl");
    if let Err(cause) = rotate(&log_path, LOG_ROTATION_BYTES) {
        eprintln!("Could not rotate the Kiri log: {cause}");
    }
    let opened = log_path
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| File::options().create(true).append(true).open(&log_path))
        .and_then(|log| restrict_file(&log).map(|()| log));
    match opened {
        Ok(log) => tracing_subscriber::fmt()
            .json()
            .with_writer(Mutex::new(log))
            .init(),
        Err(cause) => eprintln!("Could not open the Kiri log: {cause}"),
    }
    tracing::info!("kiri started");
    Ok(())
}

fn rotate(log_path: &Path, rotation_bytes: u64) -> io::Result<()> {
    match fs::metadata(log_path) {
        Ok(metadata) if metadata.len() >= rotation_bytes => {
            fs::rename(log_path, log_path.with_extension("jsonl.1"))
        }
        Err(cause) if cause.kind() != io::ErrorKind::NotFound => Err(cause),
        _ => Ok(()),
    }
}

#[cfg(unix)]
fn secure_directory(path: &Path) -> io::Result<()> {
    use std::fs::{DirBuilder, Permissions};
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

    const OWNER_ONLY_DIRECTORY: u32 = 0o700;
    DirBuilder::new()
        .recursive(true)
        .mode(OWNER_ONLY_DIRECTORY)
        .create(path)?;
    if fs::metadata(path)?.permissions().mode() & 0o077 != 0 {
        fs::set_permissions(path, Permissions::from_mode(OWNER_ONLY_DIRECTORY))?;
    }
    Ok(())
}

#[cfg(windows)]
fn secure_directory(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)
}

#[cfg(unix)]
fn restrict_file(file: &File) -> io::Result<()> {
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt;

    file.set_permissions(Permissions::from_mode(0o600))
}

#[cfg(windows)]
fn restrict_file(_file: &File) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_log_at_the_limit_rotates_and_replaces_the_previous_one() {
        let dir = std::env::temp_dir().join(format!("kiri-rotate-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let log = dir.join("kiri.jsonl");
        let rotated = dir.join("kiri.jsonl.1");
        fs::write(&rotated, "previous").unwrap();

        fs::write(&log, "small").unwrap();
        rotate(&log, 6).unwrap();
        assert!(log.exists());

        fs::write(&log, "at max").unwrap();
        rotate(&log, 6).unwrap();
        assert!(!log.exists());
        assert_eq!(fs::read_to_string(&rotated).unwrap(), "at max");

        fs::remove_dir_all(&dir).unwrap();
    }
}
