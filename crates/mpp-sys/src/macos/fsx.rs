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

//! Atomic, non-overwriting file primitives.

use std::ffi::CString;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

fn cpath(p: &Path) -> io::Result<CString> {
    CString::new(p.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains NUL"))
}

/// Rename `from` to `to`, failing with `AlreadyExists` instead of replacing an
/// existing `to` (`renamex_np(RENAME_EXCL)`). Same volume only.
pub fn rename_excl(from: &Path, to: &Path) -> io::Result<()> {
    let f = cpath(from)?;
    let t = cpath(to)?;
    // SAFETY: both pointers are valid NUL-terminated strings for the call.
    let rc = unsafe { libc::renamex_np(f.as_ptr(), t.as_ptr(), libc::RENAME_EXCL) };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

const COPYFILE_ALL: libc::copyfile_flags_t = libc::COPYFILE_METADATA | libc::COPYFILE_DATA;

fn copyfile(from: &Path, to: &Path, flags: libc::copyfile_flags_t) -> io::Result<()> {
    let f = cpath(from)?;
    let t = cpath(to)?;
    // SAFETY: valid C strings; a null state is allowed by copyfile(3).
    let rc = unsafe { libc::copyfile(f.as_ptr(), t.as_ptr(), std::ptr::null_mut(), flags) };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Copy one non-directory item (file or symlink itself) with data, xattrs,
/// Finder tags, ACL and timestamps. Clones on APFS when possible. Never
/// replaces an existing destination.
pub fn copy_item(from: &Path, to: &Path) -> io::Result<()> {
    copyfile(
        from,
        to,
        COPYFILE_ALL | libc::COPYFILE_CLONE | libc::COPYFILE_EXCL | libc::COPYFILE_NOFOLLOW_SRC,
    )
}

/// Copy metadata only (xattrs, ACL, mode, timestamps), e.g. onto a directory
/// after its children were copied.
pub fn copy_metadata(from: &Path, to: &Path) -> io::Result<()> {
    copyfile(from, to, libc::COPYFILE_METADATA | libc::COPYFILE_NOFOLLOW)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::process::Command;

    #[test]
    fn rename_excl_never_overwrites() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("a");
        let b = d.path().join("b");
        fs::write(&a, "A").unwrap();
        fs::write(&b, "B").unwrap();
        let err = rename_excl(&a, &b).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(&b).unwrap(), "B");
        let c = d.path().join("결제 c");
        rename_excl(&a, &c).unwrap();
        assert!(!a.exists());
        assert_eq!(fs::read_to_string(&c).unwrap(), "A");
    }

    #[test]
    fn copy_item_keeps_xattr_and_refuses_overwrite() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("a.txt");
        fs::write(&a, "hello").unwrap();
        let ok = Command::new("xattr").args(["-w", "com.example.mpp", "v1"]).arg(&a).status();
        let b = d.path().join("b.txt");
        copy_item(&a, &b).unwrap();
        assert_eq!(fs::read_to_string(&b).unwrap(), "hello");
        if ok.map(|s| s.success()).unwrap_or(false) {
            let out = Command::new("xattr").args(["-p", "com.example.mpp"]).arg(&b).output().unwrap();
            assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "v1");
        }
        fs::write(&a, "changed").unwrap();
        assert!(copy_item(&a, &b).is_err());
        assert_eq!(fs::read_to_string(&b).unwrap(), "hello");
    }

    #[test]
    fn copy_item_copies_symlink_itself() {
        let d = tempfile::tempdir().unwrap();
        let target = d.path().join("target");
        fs::create_dir(&target).unwrap();
        let link = d.path().join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let copy = d.path().join("link2");
        copy_item(&link, &copy).unwrap();
        assert!(fs::symlink_metadata(&copy).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_link(&copy).unwrap(), target);
    }
}
