use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// A destination that never overwrites anything.
fn free_name(dir: &Path, src: &Path) -> PathBuf {
    let name = src.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut dest = dir.join(&name);
    let mut n = 1;
    while dest.symlink_metadata().is_ok() {
        dest = dir.join(format!("copy{n}-{name}"));
        n += 1;
    }
    dest
}

fn copy_all(src: &Path, dest: &Path) -> io::Result<()> {
    let kind = src.symlink_metadata()?.file_type();
    if kind.is_symlink() {
        std::os::unix::fs::symlink(fs::read_link(src)?, dest)?;
    } else if kind.is_dir() {
        fs::create_dir(dest)?;
        for e in fs::read_dir(src)? {
            let e = e?;
            copy_all(&e.path(), &dest.join(e.file_name()))?;
        }
    } else if kind.is_file() {
        fs::copy(src, dest)?;
    } else {
        return Err(io::Error::other("special file cannot be copied"));
    }
    Ok(())
}

pub fn paste(src: &Path, dir: &Path, cut: bool) -> io::Result<()> {
    if cut && src.parent() == Some(dir) {
        return Ok(());
    }
    if dir.canonicalize()?.starts_with(src.canonicalize()?) {
        return Err(io::Error::other("cannot paste a folder into itself"));
    }
    let dest = free_name(dir, src);
    if !cut {
        return copy_all(src, &dest);
    }
    match fs::rename(src, &dest) {
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
            // Remove the source only after the whole copy succeeds.
            copy_all(src, &dest)?;
            if src.symlink_metadata()?.is_dir() {
                fs::remove_dir_all(src)
            } else {
                fs::remove_file(src)
            }
        }
        other => other,
    }
}