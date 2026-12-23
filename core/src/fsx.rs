//! Petites opérations de fichiers propres à chaque système.

use std::fs;
use std::io;
use std::path::Path;

/// Renomme sans jamais écraser : échoue avec `AlreadyExists` si la cible existe.
/// La vérification et le déplacement sont une seule opération du système.
#[cfg(target_os = "macos")]
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c = |p: &Path| CString::new(p.as_os_str().as_bytes()).map_err(io::Error::other);
    let (from, to) = (c(from)?, c(to)?);
    // SAFETY : deux chaînes C valides pendant tout l'appel.
    match unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

#[cfg(windows)]
fn wide(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain([0]).collect()
}

#[cfg(windows)]
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_WRITE_THROUGH, MoveFileExW};
    let (from, to) = (wide(from), wide(to));
    // SAFETY : chaînes UTF-16 terminées par zéro. Sans REPLACE_EXISTING,
    // Windows refuse d'écraser.
    match unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH) } {
        0 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}

/// Cache un dossier dans l'Explorateur (sur Mac, le point initial suffit).
pub fn hide(path: &Path) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, SetFileAttributesW};
        // SAFETY : chaîne UTF-16 terminée par zéro.
        unsafe { SetFileAttributesW(wide(path).as_ptr(), FILE_ATTRIBUTE_HIDDEN) };
    }
    #[cfg(not(windows))]
    let _ = path;
}

/// Un déplacement instantané n'est possible que sur le même volume.
#[cfg(unix)]
pub fn same_volume(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    matches!((fs::metadata(a), fs::metadata(b)), (Ok(a), Ok(b)) if a.dev() == b.dev())
}

#[cfg(windows)]
pub fn same_volume(a: &Path, b: &Path) -> bool {
    let root = |p: &Path| {
        let p = fs::canonicalize(p).ok()?;
        let first = p.components().next()?;
        Some(first.as_os_str().to_ascii_lowercase())
    };
    matches!((root(a), root(b)), (Some(a), Some(b)) if a == b)
}

/// Écrit un petit fichier de réglages d'un bloc, lisible par l'utilisateur seul.
pub fn write_private(path: &Path, data: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("tmp");
    let mut o = fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    drop(f);
    fs::rename(&tmp, path)
}

/// Force l'écriture physique des fichiers avant de les rendre visibles.
pub fn sync_files(files: &[std::path::PathBuf]) -> io::Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    let threads = files.len().min(8);
    std::thread::scope(|s| {
        let jobs: Vec<_> = files
            .chunks(files.len().div_ceil(threads))
            .map(|part| {
                s.spawn(move || {
                    part.iter().try_for_each(|p| sync_one(&fs::OpenOptions::new().write(true).open(p)?))
                })
            })
            .collect();
        jobs.into_iter().try_for_each(|j| j.join().unwrap_or_else(|_| Err(io::Error::other("sync"))))
    })?;
    // Sur Mac, une seule vidange complète du cache du disque suffit pour tous.
    #[cfg(target_os = "macos")]
    fs::File::open(&files[files.len() - 1])?.sync_all()?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn sync_one(f: &fs::File) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    // SAFETY : descripteur ouvert.
    match unsafe { libc::fsync(f.as_raw_fd()) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

#[cfg(windows)]
fn sync_one(f: &fs::File) -> io::Result<()> {
    f.sync_all()
}
