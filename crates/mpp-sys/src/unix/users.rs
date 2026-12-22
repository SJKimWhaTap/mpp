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

//! User and group names for display, and "can I write this?".

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

thread_local! {
    static USERS: RefCell<HashMap<u32, String>> = RefCell::new(HashMap::new());
    static GROUPS: RefCell<HashMap<u32, String>> = RefCell::new(HashMap::new());
}

/// The user running mpp.
pub fn current_uid() -> u32 {
    // SAFETY: getuid has no preconditions and cannot fail.
    unsafe { libc::getuid() }
}

/// Login name for a uid (cached); the number when there is none.
pub fn user_name(uid: u32) -> String {
    USERS.with(|c| {
        c.borrow_mut()
            .entry(uid)
            .or_insert_with(|| {
                let mut buf = vec![0 as libc::c_char; 4096];
                // SAFETY: zeroed passwd is a valid out-parameter; buf outlives the call.
                let mut pw: libc::passwd = unsafe { std::mem::zeroed() };
                let mut out: *mut libc::passwd = std::ptr::null_mut();
                let rc = unsafe { libc::getpwuid_r(uid, &mut pw, buf.as_mut_ptr(), buf.len(), &mut out) };
                if rc == 0 && !out.is_null() && !pw.pw_name.is_null() {
                    // SAFETY: getpwuid_r succeeded, so pw_name is a C string inside buf.
                    unsafe { CStr::from_ptr(pw.pw_name) }.to_string_lossy().into_owned()
                } else {
                    uid.to_string()
                }
            })
            .clone()
    })
}

/// Group name for a gid (cached); the number when there is none.
pub fn group_name(gid: u32) -> String {
    GROUPS.with(|c| {
        c.borrow_mut()
            .entry(gid)
            .or_insert_with(|| {
                let mut buf = vec![0 as libc::c_char; 4096];
                // SAFETY: as in user_name.
                let mut gr: libc::group = unsafe { std::mem::zeroed() };
                let mut out: *mut libc::group = std::ptr::null_mut();
                let rc = unsafe { libc::getgrgid_r(gid, &mut gr, buf.as_mut_ptr(), buf.len(), &mut out) };
                if rc == 0 && !out.is_null() && !gr.gr_name.is_null() {
                    // SAFETY: getgrgid_r succeeded, so gr_name is a C string inside buf.
                    unsafe { CStr::from_ptr(gr.gr_name) }.to_string_lossy().into_owned()
                } else {
                    gid.to_string()
                }
            })
            .clone()
    })
}

/// Owners and groups exist and are worth showing.
pub const SHOW_OWNER: bool = true;

/// Whether the current user may write `path` (counts groups and ACLs,
/// as the kernel decides).
pub fn can_write(path: &Path) -> bool {
    let Ok(c) = CString::new(path.as_os_str().as_bytes()) else { return false };
    // macOS can check a symlink itself; Linux checks what it points to.
    #[cfg(target_os = "macos")]
    let flags = libc::AT_SYMLINK_NOFOLLOW;
    #[cfg(not(target_os = "macos"))]
    let flags = libc::AT_EACCESS;
    // SAFETY: c is a valid NUL-terminated path.
    unsafe { libc::faccessat(libc::AT_FDCWD, c.as_ptr(), libc::W_OK, flags) == 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_access() {
        assert_eq!(user_name(0), "root");
        assert_eq!(group_name(0), if cfg!(target_os = "macos") { "wheel" } else { "root" });
        assert_eq!(user_name(4_000_000_000), "4000000000");
        let d = tempfile::tempdir().unwrap();
        assert!(can_write(d.path()));
        if current_uid() != 0 {
            // root (e.g. in a container) may write anywhere
            assert!(!can_write(Path::new("/proc/1")) || cfg!(target_os = "macos"));
            assert!(!can_write(Path::new("/usr/bin")));
        }
    }
}
