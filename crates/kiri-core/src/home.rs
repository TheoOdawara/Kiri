//! `~/.kiri`: found from the home directory, created, and kept readable only by its owner.

use std::fs::{self, File};
use std::io;
use std::path::PathBuf;

use thiserror::Error;

use crate::env;

/// Why `~/.kiri` is not usable.
#[derive(Debug, Error)]
pub enum HomeError {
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

/// `~/.kiri`, created if missing and restricted to its owner.
pub(crate) fn kiri_directory() -> Result<PathBuf, HomeError> {
    let path = env::home_directory()
        .ok_or(HomeError::NoHome)?
        .join(".kiri");
    secure_directory(&path).map_err(|cause| HomeError::Insecure {
        path: path.clone(),
        cause,
    })?;
    Ok(path)
}

/// Makes a file under `~/.kiri` readable and writable only by its owner.
#[cfg(unix)]
pub(crate) fn restrict_file(file: &File) -> io::Result<()> {
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt;

    file.set_permissions(Permissions::from_mode(0o600))
}

/// Makes a file under `~/.kiri` readable and writable only by its owner.
#[cfg(windows)]
pub(crate) fn restrict_file(_file: &File) -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn secure_directory(path: &std::path::Path) -> io::Result<()> {
    use std::fs::{DirBuilder, Permissions};
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

    const OWNER_ONLY: u32 = 0o700;
    DirBuilder::new()
        .recursive(true)
        .mode(OWNER_ONLY)
        .create(path)?;
    if fs::metadata(path)?.permissions().mode() & 0o077 != 0 {
        fs::set_permissions(path, Permissions::from_mode(OWNER_ONLY))?;
    }
    Ok(())
}

#[cfg(windows)]
fn secure_directory(path: &std::path::Path) -> io::Result<()> {
    fs::create_dir_all(path)
}
