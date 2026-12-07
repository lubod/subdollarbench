//! R102-10: the harness's own writes into a candidate's workspace.
//!
//! The workspace belongs to the candidate, so a file it left can be a
//! symlink to a host file. A harness write must never follow one:
//! - the parent (the workspace root) must not be a symlink;
//! - a link at the target is removed and a fresh regular file is created
//!   with `O_NOFOLLOW`;
//! - a directory, FIFO or device at the target is refused;
//! - a path the model chose (`write_inside`) may have no link, `..` or
//!   `.git` in any component;
//! - reading one of these files treats a link as absent (the candidate
//!   cannot feed the harness a host file's text).

use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path};

/// R108 S2: read a candidate-writable file as the harness. A symlink is
/// never followed (`O_NOFOLLOW`), only a regular file is opened (a FIFO
/// must not block; `O_NONBLOCK` covers a swap between the metadata check
/// and the open), and at most `cap` bytes are read.
pub fn read_regular(path: &Path, cap: usize) -> Option<String> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() {
        return None;
    }
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut buf = Vec::new();
    file.take(cap as u64).read_to_end(&mut buf).ok()?;
    String::from_utf8(buf).ok()
}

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
        }
    }
    let mut f = open_regular(&path)?;
    f.write_all(text.as_bytes())?;
    if let Some(mode) = mode {
        f.set_permissions(std::fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}

/// R102-14: write a file whose relative path the model chose (the code
/// blocks of its own text). Every component is plain, none is `.git`, no
/// existing component is a link, and the file itself is never a link.
pub fn write_inside(dir: &Path, rel: &str, text: &str) -> std::io::Result<()> {
    let refuse = |why: &str| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("workspace path {rel:?}: {why}"),
        )
    };
    if rel.ends_with('/') {
        return Err(refuse("a directory"));
    }
    let mut parts = Vec::new();
    for c in Path::new(rel).components() {
        match c {
            Component::Normal(p) if !p.eq_ignore_ascii_case(".git") => parts.push(p),
            Component::CurDir => {}
            _ => return Err(refuse("not a plain relative path")),
        }
    }
    let Some(file) = parts.pop() else {
        return Err(refuse("empty"));
    };
    if !std::fs::symlink_metadata(dir)?.is_dir() {
        return Err(refuse("the workspace is not a directory"));
    }
    // Links are refused, not replaced: `lstat` every directory on the way.
    let mut at = dir.to_path_buf();
    for p in parts {
        at.push(p);
        match std::fs::symlink_metadata(&at) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Err(refuse("a component is a link or not a directory")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => std::fs::create_dir(&at)?,
            Err(e) => return Err(e),
        }
    }
    open_regular(&at.join(file))?.write_all(text.as_bytes())
}

/// Open for writing: never a link (`O_NOFOLLOW`), only a regular file. A
/// FIFO would block the open and a device would take the text, so the type
/// is checked first and `O_NONBLOCK` covers a swap after the check; the
/// file is truncated only once the descriptor is known to be regular.
fn open_regular(path: &Path) -> std::io::Result<std::fs::File> {
    let not_regular = || {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("{} is not a regular file", path.display()),
        )
    };
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if !meta.is_file() {
            return Err(not_regular());
        }
    }
    let f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if !f.metadata()?.is_file() {
        return Err(not_regular());
    }
    f.set_len(0)?;
    Ok(f)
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
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&path)
        .ok()?;
    if !f.metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    f.read_to_string(&mut text).ok()?;
    Some(text)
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
