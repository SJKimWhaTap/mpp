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

//! Non-overwriting rename and copy with metadata.

use std::ffi::CString;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

fn cpath(p: &Path) -> io::Result<CString> {
    CString::new(p.as_os_str().as_bytes()).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains NUL"))
}

const RENAME_NOREPLACE: libc::c_uint = 1;

/// Rename `from` to `to`, failing with `AlreadyExists` instead of replacing
/// an existing `to`. Same file system only.
pub fn rename_excl(from: &Path, to: &Path) -> io::Result<()> {
    let f = cpath(from)?;
    let t = cpath(to)?;
    // SAFETY: valid NUL-terminated paths; renameat2 takes no other pointers.
    let rc = unsafe { libc::syscall(libc::SYS_renameat2, libc::AT_FDCWD, f.as_ptr(), libc::AT_FDCWD, t.as_ptr(), RENAME_NOREPLACE) };
    if rc == 0 {
        return Ok(());
    }
    let e = io::Error::last_os_error();
    match e.raw_os_error() {
        // The file system (or an old kernel) has no RENAME_NOREPLACE.
        Some(libc::EINVAL) | Some(libc::ENOSYS) => rename_excl_fallback(from, to),
        _ => Err(e),
    }
}

fn rename_excl_fallback(from: &Path, to: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(from)?;
    if !meta.is_dir() {
        // link() refuses an existing name atomically.
        match fs::hard_link(from, to) {
            Ok(()) => return fs::remove_file(from),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Err(e),
            Err(_) => {} // no hard links here (e.g. FAT): fall through
        }
    }
    if !meta.is_dir() {
        // Check-then-rename could replace a file another client creates in
        // between (network shares): refuse rather than risk it.
        return Err(io::Error::new(io::ErrorKind::Unsupported, "this file system cannot rename without replacing"));
    }
    if fs::symlink_metadata(to).is_ok() {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, "destination exists"));
    }
    // A folder can at worst replace an empty folder created in between.
    fs::rename(from, to)
}

/// Copy one non-directory item (a file, or a symlink itself) with mode,
/// times and extended attributes. Never replaces an existing destination.
pub fn copy_item(from: &Path, to: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(from)?;
    if meta.file_type().is_symlink() {
        return std::os::unix::fs::symlink(fs::read_link(from)?, to);
    }
    if !meta.is_file() {
        return Err(io::Error::new(io::ErrorKind::Unsupported, "special file"));
    }
    let mut src = fs::File::open(from)?;
    let mut dst = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(to)?;
    // `to` is ours from here on (create_new made it): remove it on failure.
    let r = io::copy(&mut src, &mut dst).and_then(|_| dst.sync_all());
    drop(dst);
    let r = r.and_then(|_| apply_metadata(from, to, &meta));
    if r.is_err() {
        let _ = fs::remove_file(to);
    }
    r
}

/// Copy metadata only (mode, times, xattrs), e.g. onto a directory after
/// its children were copied. Symlinks keep theirs.
pub fn copy_metadata(from: &Path, to: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(from)?;
    if meta.file_type().is_symlink() {
        return Ok(());
    }
    apply_metadata(from, to, &meta)
}

fn apply_metadata(from: &Path, to: &Path, meta: &fs::Metadata) -> io::Result<()> {
    copy_xattrs(from, to);
    let t = cpath(to)?;
    let times = [
        libc::timespec { tv_sec: meta.atime() as _, tv_nsec: meta.atime_nsec() as _ },
        libc::timespec { tv_sec: meta.mtime() as _, tv_nsec: meta.mtime_nsec() as _ },
    ];
    // SAFETY: valid path and a two-element timespec array.
    unsafe { libc::utimensat(libc::AT_FDCWD, t.as_ptr(), times.as_ptr(), libc::AT_SYMLINK_NOFOLLOW) };
    // Like `cp -p`: FAT, exFAT and some network file systems cannot store
    // modes; the copy itself is still good.
    match fs::set_permissions(to, fs::Permissions::from_mode(meta.mode() & 0o7777)) {
        Err(e) if matches!(e.raw_os_error(), Some(libc::EPERM | libc::ENOTSUP | libc::EINVAL)) => Ok(()),
        r => r,
    }
}

/// Best effort: user.* and other copyable attributes (security labels may
/// be refused; that is fine).
fn copy_xattrs(from: &Path, to: &Path) {
    let (Ok(f), Ok(t)) = (cpath(from), cpath(to)) else { return };
    // SAFETY: buffers are sized by the preceding size queries.
    unsafe {
        let n = libc::llistxattr(f.as_ptr(), std::ptr::null_mut(), 0);
        if n <= 0 {
            return;
        }
        let mut names = vec![0u8; n as usize];
        let n = libc::llistxattr(f.as_ptr(), names.as_mut_ptr() as *mut libc::c_char, names.len());
        if n <= 0 {
            return;
        }
        for name in names[..n as usize].split(|b| *b == 0).filter(|s| !s.is_empty()) {
            let Ok(cname) = CString::new(name) else { continue };
            let size = libc::lgetxattr(f.as_ptr(), cname.as_ptr(), std::ptr::null_mut(), 0);
            if size < 0 {
                continue;
            }
            let mut val = vec![0u8; size as usize];
            let size = libc::lgetxattr(f.as_ptr(), cname.as_ptr(), val.as_mut_ptr() as *mut libc::c_void, val.len());
            if size < 0 {
                continue;
            }
            libc::lsetxattr(t.as_ptr(), cname.as_ptr(), val.as_ptr() as *const libc::c_void, size as usize, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[test]
    fn rename_excl_never_overwrites() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b"));
        fs::write(&a, "A").unwrap();
        fs::write(&b, "B").unwrap();
        assert_eq!(rename_excl(&a, &b).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(&b).unwrap(), "B");
        let c = d.path().join("결제 c");
        rename_excl(&a, &c).unwrap();
        assert!(!a.exists());
        assert_eq!(fs::read_to_string(&c).unwrap(), "A");
        assert_eq!(rename_excl_fallback(&c, &b).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        rename_excl_fallback(&c, &a).unwrap();
        assert_eq!(fs::read_to_string(&a).unwrap(), "A");
    }

    #[test]
    fn copy_keeps_mode_and_time_and_refuses_overwrite() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("a.sh");
        fs::write(&a, "echo hi").unwrap();
        fs::set_permissions(&a, fs::Permissions::from_mode(0o751)).unwrap();
        let old = SystemTime::now() - Duration::from_secs(86_400 * 30);
        fs::File::options().write(true).open(&a).unwrap().set_modified(old).unwrap();
        let b = d.path().join("b.sh");
        copy_item(&a, &b).unwrap();
        let m = fs::metadata(&b).unwrap();
        assert_eq!(fs::read_to_string(&b).unwrap(), "echo hi");
        assert_eq!(m.mode() & 0o7777, 0o751);
        assert_eq!(m.modified().unwrap(), fs::metadata(&a).unwrap().modified().unwrap());
        assert_eq!(copy_item(&a, &b).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        let link = d.path().join("link");
        std::os::unix::fs::symlink("a.sh", &link).unwrap();
        copy_item(&link, &d.path().join("link2")).unwrap();
        assert_eq!(fs::read_link(d.path().join("link2")).unwrap(), Path::new("a.sh"));
    }
}
