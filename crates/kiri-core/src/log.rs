//! Kiri's log: JSON lines in `~/.kiri/logs/kiri.jsonl`, rotated at 10 MiB.

use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::sync::Mutex;

use thiserror::Error;

use crate::home::{self, HomeError};

const ROTATION_BYTES: u64 = 10 * 1024 * 1024;

/// A log failure that leaves Kiri running; the message is the user's.
#[derive(Debug, Error)]
pub enum LogWarning {
    /// The full log could not be moved aside.
    #[error("Could not rotate the Kiri log: {0}")]
    NotRotated(io::Error),
    /// The log could not be opened, so this run is not logged.
    #[error("Could not open the Kiri log: {0}")]
    NotOpened(io::Error),
}

/// Secures `~/.kiri`, rotates a full log, and sends this process's events to the log.
pub fn start() -> Result<Vec<LogWarning>, HomeError> {
    let log_path = home::kiri_directory()?.join("logs").join("kiri.jsonl");
    let mut warnings = Vec::new();
    if let Err(cause) = rotate(&log_path, ROTATION_BYTES) {
        warnings.push(LogWarning::NotRotated(cause));
    }
    match open(&log_path) {
        Ok(log) => {
            tracing_subscriber::fmt()
                .json()
                .with_writer(Mutex::new(log))
                .init();
            tracing::info!("kiri started");
        }
        Err(cause) => warnings.push(LogWarning::NotOpened(cause)),
    }
    Ok(warnings)
}

fn open(log_path: &Path) -> io::Result<File> {
    if let Some(logs) = log_path.parent() {
        fs::create_dir_all(logs)?;
    }
    let log = File::options().create(true).append(true).open(log_path)?;
    home::restrict_file(&log)?;
    Ok(log)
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
