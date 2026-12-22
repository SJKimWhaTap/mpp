// Copyright 2026 held by the developer, SungJo Kim (sjkim@whatap.io)
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// SPDX-License-Identifier: Apache-2.0

//! The freedesktop.org Trash specification (1.0): the same Trash GNOME
//! Files, Dolphin and `gio trash` use.
//!
//! Items on the home file system go to `$XDG_DATA_HOME/Trash`; items on
//! other file systems go to `$topdir/.Trash/$uid` or `$topdir/.Trash-$uid`.
//! Nothing is ever deleted: if no Trash can take an item, trashing fails.

use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

/// Move an item to the Trash. Returns where it is now, so it can be put back.
pub fn trash(path: &Path) -> io::Result<Option<PathBuf>> {
    let path = std::path::absolute(path)?;
    let meta = fs::symlink_metadata(&path)?;
    let (trash_dir, top) = trash_for(&path, meta.dev())?;
    let files = trash_dir.join("files");
    let info = trash_dir.join("info");
    let name = path.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no file name"))?;
    let shown = match &top {
        Some(top) => path.strip_prefix(top).unwrap_or(&path).to_path_buf(),
        None => path.clone(),
    };
    for n in 1..10_000u32 {
        let mut cand = name.to_os_string();
        if n > 1 {
            cand.push(format!(".{n}"));
        }
        let mut info_name = cand.clone();
        info_name.push(".trashinfo");
        let info_path = info.join(&info_name);
        // Reserving the .trashinfo name first is what makes the name ours.
        let mut f = match fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&info_path) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        let body = format!("[Trash Info]\nPath={}\nDeletionDate={}\n", encode(shown.as_os_str()), deletion_date());
        let to = files.join(&cand);
        let moved = f.write_all(body.as_bytes()).and_then(|_| f.sync_all()).and_then(|_| super::rename_excl(&path, &to));
        match moved {
            Ok(()) => return Ok(Some(to)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                let _ = fs::remove_file(&info_path);
                continue;
            }
            Err(e) => {
                let _ = fs::remove_file(&info_path);
                return Err(e);
            }
        }
    }
    Err(io::Error::other("no free name in the Trash"))
}

/// Empty the Trash for good: the home Trash and the `.Trash/$uid` /
/// `.Trash-$uid` folders on mounted file systems (as `gio trash --empty`).
/// Cannot be undone.
pub fn empty_trash() -> io::Result<()> {
    let uid = unsafe { libc::geteuid() };
    let mut dirs: Vec<PathBuf> = super::dirs::data_home().map(|d| d.join("Trash")).into_iter().collect();
    if let Ok(mounts) = fs::read_to_string("/proc/self/mounts") {
        for line in mounts.lines() {
            let Some(top) = line.split(' ').nth(1) else { continue };
            // Spaces and tabs in mount points are written as octal escapes.
            let top = PathBuf::from(top.replace("\\040", " ").replace("\\011", "\t"));
            dirs.push(top.join(".Trash").join(uid.to_string()));
            dirs.push(top.join(format!(".Trash-{uid}")));
        }
    }
    dirs.sort();
    dirs.dedup();
    empty_trash_dirs(&dirs)
}

/// Delete everything in `files/` and `info/` of each existing trash dir.
fn empty_trash_dirs(dirs: &[PathBuf]) -> io::Result<()> {
    let mut failed = 0;
    let mut first: Option<io::Error> = None;
    for dir in dirs {
        for sub in ["files", "info", "expunged"] {
            let Ok(rd) = fs::read_dir(dir.join(sub)) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                // symlink_metadata: a link is removed, never followed.
                let r = match fs::symlink_metadata(&p) {
                    Ok(m) if m.is_dir() => fs::remove_dir_all(&p),
                    Ok(_) => fs::remove_file(&p),
                    Err(e) => Err(e),
                };
                if let Err(e) = r {
                    failed += 1;
                    first.get_or_insert(e);
                }
            }
        }
        let _ = fs::remove_file(dir.join("directorysizes"));
    }
    match first {
        None => Ok(()),
        Some(e) => Err(io::Error::new(e.kind(), format!("{failed} items could not be deleted: {e}"))),
    }
}

/// An item was put back from the Trash: forget its .trashinfo.
pub fn trash_restored(in_trash: &Path) {
    let (Some(files), Some(name)) = (in_trash.parent(), in_trash.file_name()) else { return };
    if files.file_name() != Some(OsStr::new("files")) {
        return;
    }
    let Some(dir) = files.parent() else { return };
    let mut info = name.to_os_string();
    info.push(".trashinfo");
    let _ = fs::remove_file(dir.join("info").join(info));
}

/// The Trash for an item on device `dev`: (trash dir, top dir when it is
/// not the home Trash).
fn trash_for(path: &Path, dev: u64) -> io::Result<(PathBuf, Option<PathBuf>)> {
    let home_trash = super::dirs::data_home().map(|d| d.join("Trash"));
    if let Some(ht) = &home_trash {
        if existing_dev(ht) == Some(dev) {
            make_trash(ht)?;
            return Ok((ht.clone(), None));
        }
    }
    let top = mount_top(path, dev);
    let uid = unsafe { libc::geteuid() };
    // $topdir/.Trash/$uid: only if .Trash is a real, sticky directory.
    let admin = top.join(".Trash");
    if let Ok(m) = fs::symlink_metadata(&admin) {
        if m.is_dir() && m.mode() & 0o1000 != 0 {
            let t = admin.join(uid.to_string());
            if make_trash(&t).is_ok() {
                return Ok((t, Some(top)));
            }
        }
    }
    let t = top.join(format!(".Trash-{uid}"));
    match make_trash(&t) {
        Ok(()) => Ok((t, Some(top))),
        Err(e) => Err(io::Error::new(e.kind(), format!("no Trash on this volume ({}): {e}", top.display()))),
    }
}

/// Create (or check) a Trash folder: it must be a real directory owned by
/// us and closed to others, or someone else could read or empty it.
fn make_trash(dir: &Path) -> io::Result<()> {
    match fs::symlink_metadata(dir) {
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if let Some(parent) = dir.parent() {
                fs::DirBuilder::new().recursive(true).mode(0o700).create(parent)?;
            }
            match fs::DirBuilder::new().mode(0o700).create(dir) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        Err(e) => return Err(e),
    }
    let m = fs::symlink_metadata(dir)?;
    // SAFETY: geteuid cannot fail.
    let uid = unsafe { libc::geteuid() };
    if !m.file_type().is_dir() || m.uid() != uid || m.mode() & 0o077 != 0 {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, format!("unsafe Trash folder {}", dir.display())));
    }
    for sub in ["files", "info"] {
        let p = dir.join(sub);
        match fs::DirBuilder::new().mode(0o700).create(&p) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
        if !fs::symlink_metadata(&p)?.file_type().is_dir() {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, format!("unsafe Trash folder {}", p.display())));
        }
    }
    Ok(())
}

/// Device of the path or of its nearest existing ancestor.
fn existing_dev(p: &Path) -> Option<u64> {
    p.ancestors().find_map(|a| fs::metadata(a).ok()).map(|m| m.dev())
}

/// The top directory (mount point) of the file system holding `path`.
fn mount_top(path: &Path, dev: u64) -> PathBuf {
    let mut top = path.parent().unwrap_or(Path::new("/")).to_path_buf();
    while let Some(parent) = top.parent() {
        match fs::metadata(parent) {
            Ok(m) if m.dev() == dev => top = parent.to_path_buf(),
            _ => break,
        }
    }
    top
}

/// Percent-encoding of the Path key (RFC 2396 as the spec asks).
fn encode(s: &OsStr) -> String {
    let mut out = String::new();
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()/".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// "YYYY-MM-DDThh:mm:ss" in local time.
#[allow(deprecated)] // libc::time_t on musl
fn deletion_date() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: valid pointers to a time_t and a tm.
    unsafe { libc::localtime_r(&now, &mut tm) };
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empties_files_and_info() {
        let t = tempfile::tempdir().unwrap();
        let tr = t.path().join("Trash");
        fs::create_dir_all(tr.join("files/dir/sub")).unwrap();
        fs::create_dir_all(tr.join("info")).unwrap();
        fs::write(tr.join("files/a.txt"), "a").unwrap();
        fs::write(tr.join("files/dir/sub/b.txt"), "b").unwrap();
        fs::write(tr.join("info/a.txt.trashinfo"), "x").unwrap();
        // A link in the Trash is removed; what it points to is not touched.
        let outside = t.path().join("keep");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("k.txt"), "keep").unwrap();
        std::os::unix::fs::symlink(&outside, tr.join("files/link")).unwrap();
        empty_trash_dirs(&[tr.clone(), t.path().join("missing")]).unwrap();
        assert_eq!(fs::read_dir(tr.join("files")).unwrap().count(), 0);
        assert_eq!(fs::read_dir(tr.join("info")).unwrap().count(), 0);
        assert!(outside.join("k.txt").exists());
    }

    #[test]
    fn refuses_trash_folders_others_can_open() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let t = d.path().join(".Trash-1000");
        fs::create_dir(&t).unwrap();
        fs::set_permissions(&t, fs::Permissions::from_mode(0o777)).unwrap();
        assert_eq!(make_trash(&t).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert!(!t.join("files").exists());
        let link = d.path().join(".Trash-link");
        std::os::unix::fs::symlink(d.path(), &link).unwrap();
        assert!(make_trash(&link).is_err());
        let ok = d.path().join(".Trash-ok");
        make_trash(&ok).unwrap();
        assert!(ok.join("files").is_dir() && ok.join("info").is_dir());
    }

    #[test]
    fn encodes_paths() {
        assert_eq!(encode(OsStr::new("/home/a/My File#1.txt")), "/home/a/My%20File%231.txt");
        assert_eq!(encode(OsStr::new("한")), "%ED%95%9C");
    }

    /// Trash into a temporary XDG_DATA_HOME on the same file system.
    #[test]
    fn trash_and_restore() {
        let d = tempfile::tempdir().unwrap();
        let data = d.path().join("data");
        // SAFETY: tests in this crate do not read XDG_DATA_HOME concurrently.
        unsafe { std::env::set_var("XDG_DATA_HOME", &data) };
        let a = d.path().join("보고서 1.txt");
        fs::write(&a, "x").unwrap();
        let at = trash(&a).unwrap().unwrap();
        assert!(!a.exists());
        assert_eq!(at, data.join("Trash/files/보고서 1.txt"));
        let info = fs::read_to_string(data.join("Trash/info/보고서 1.txt.trashinfo")).unwrap();
        assert!(info.starts_with("[Trash Info]\nPath=/"), "{info}");
        assert!(info.contains("%EB%B3%B4%EA%B3%A0%EC%84%9C%201.txt\nDeletionDate=20"), "{info}");
        // Same name again gets a new one.
        fs::write(&a, "y").unwrap();
        assert_eq!(trash(&a).unwrap().unwrap(), data.join("Trash/files/보고서 1.txt.2"));
        super::super::rename_excl(&at, &a).unwrap();
        trash_restored(&at);
        assert!(!data.join("Trash/info/보고서 1.txt.trashinfo").exists());
        assert_eq!(fs::read_to_string(&a).unwrap(), "x");
    }
}
