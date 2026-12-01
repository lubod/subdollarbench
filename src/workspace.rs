//! R102-10: the harness's own writes into a candidate's workspace.
//!
//! The workspace belongs to the candidate, so a file it left can be a
//! symlink to a host file. A harness write must never follow one:
//! - the parent (the workspace root) must not be a symlink;
//! - a link at the target is removed and a fresh regular file is created
//!   with `O_NOFOLLOW`;
//! - a directory at the target is refused;
//! - reading one of these files treats a link as absent (the candidate
//!   cannot feed the harness a host file's text).

use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path};

/// Write a harness-owned file at the workspace root. `mode`, when given,
/// is applied through the open descriptor (fchmod), never by following a
/// path.
pub fn write_owned(dir: &Path, name: &str, text: &str, mode: Option<u32>) -> std::io::Result<()> {
    plain_name(name)?;
    let parent = std::fs::symlink_metadata(dir)?;
    if parent.file_type().is_symlink() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("workspace {} is a symlink", dir.display()),
        ));
    }
    if !parent.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("workspace {} is not a directory", dir.display()),
        ));
    }
    let path = dir.join(name);
    if let Ok(meta) = std::fs::symlink_metadata(&path) {
        if meta.file_type().is_symlink() {
            // The candidate's link: remove it, never write through it.
            std::fs::remove_file(&path)?;
        } else if meta.is_dir() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("{} is a directory", path.display()),
            ));
        }
    }
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&path)?;
    f.write_all(text.as_bytes())?;
    if let Some(mode) = mode {
        f.set_permissions(std::fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}

/// Read a harness-owned file. A link, a directory or a missing file reads
/// as `None`; only a regular file's text is returned.
pub fn read_owned(dir: &Path, name: &str) -> Option<String> {
    plain_name(name).ok()?;
    if std::fs::symlink_metadata(dir)
        .ok()?
        .file_type()
        .is_symlink()
    {
        return None;
    }
    let path = dir.join(name);
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

fn plain_name(name: &str) -> std::io::Result<()> {
    let mut comps = Path::new(name).components();
    let normal = matches!(comps.next(), Some(Component::Normal(_))) && comps.next().is_none();
    if normal && name != ".git" && name != "." && name != ".." {
        Ok(())
    } else {
        Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("not a harness-owned workspace file name: {name}"),
        ))
    }
}

#[cfg(test)]
mod tests;
