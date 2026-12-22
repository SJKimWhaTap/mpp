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

//! Non-replacing rename and copy.

use std::fs;
use std::io;
use std::path::Path;

use windows_sys::Win32::Storage::FileSystem::{
    CopyFileExW, MoveFileExW, COPY_FILE_COPY_SYMLINK, COPY_FILE_FAIL_IF_EXISTS, FILE_FLAG_BACKUP_SEMANTICS,
};

use super::wide;

/// Rename without replacing an existing `to` (`MoveFileExW` without
/// `MOVEFILE_REPLACE_EXISTING`). Same volume only.
pub fn rename_excl(from: &Path, to: &Path) -> io::Result<()> {
    let (f, t) = (wide(from.as_os_str()), wide(to.as_os_str()));
    // SAFETY: valid NUL-terminated paths.
    if unsafe { MoveFileExW(f.as_ptr(), t.as_ptr(), 0) } != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Copy one file (or a symlink itself) with attributes and times. Never
/// replaces an existing destination.
pub fn copy_item(from: &Path, to: &Path) -> io::Result<()> {
    let (f, t) = (wide(from.as_os_str()), wide(to.as_os_str()));
    let mut cancel = 0;
    // SAFETY: valid paths; no progress routine.
    let ok = unsafe {
        CopyFileExW(f.as_ptr(), t.as_ptr(), None, std::ptr::null(), &mut cancel, COPY_FILE_FAIL_IF_EXISTS | COPY_FILE_COPY_SYMLINK)
    };
    if ok != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Copy the read-only flag and modification time (onto a folder after its
/// children were copied).
pub fn copy_metadata(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let meta = fs::symlink_metadata(from)?;
    if meta.file_type().is_symlink() {
        return Ok(());
    }
    if let Ok(m) = meta.modified() {
        if let Ok(f) = fs::OpenOptions::new().write(true).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(to) {
            let _ = f.set_modified(m);
        }
    }
    let mut perm = fs::metadata(to)?.permissions();
    perm.set_readonly(meta.permissions().readonly());
    fs::set_permissions(to, perm)
}
