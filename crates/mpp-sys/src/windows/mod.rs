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

//! Windows: Recycle Bin through the shell, `MoveFileExW` without
//! replacing, `CopyFileExW`, `ShellExecuteW`, the Win32 clipboard.

pub mod apps;
mod fsx;

use std::ffi::OsStr;
use std::fs::Metadata;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE, SYSTEMTIME};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_READONLY,
    FILE_ATTRIBUTE_SYSTEM, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows_sys::Win32::UI::Shell::{
    SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, FO_DELETE, SHFILEOPSTRUCTW,
};

pub use apps::open_with_default_app;
pub use fsx::{copy_item, copy_metadata, rename_excl};

use crate::{FileMeta, LocalTime};

/// NUL-terminated UTF-16 for Win32.
pub(crate) fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

/// Move an item to the Recycle Bin. Windows does not say where it went, so
/// a trashed item cannot be put back from mpp (use the Recycle Bin).
pub fn trash(path: &Path) -> io::Result<Option<PathBuf>> {
    let abs = std::path::absolute(path)?;
    // Network drives have no Recycle Bin: the shell would delete for good.
    if is_remote(&abs) {
        return Err(io::Error::other("network drives have no Recycle Bin (nothing was deleted)"));
    }
    // pFrom is a list ended by an extra NUL.
    let mut from = wide(abs.as_os_str());
    from.push(0);
    let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    op.wFunc = FO_DELETE;
    op.pFrom = from.as_ptr();
    // FOF_WANTNUKEWARNING overrides FOF_NOCONFIRMATION when an item cannot
    // be recycled (too big, bin off, path too long): Windows asks before a
    // permanent delete instead of doing it silently.
    op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOF_NOERRORUI | FOF_SILENT) as u16;
    // SAFETY: op is fully initialized and `from` outlives the call.
    let rc = unsafe { SHFileOperationW(&mut op) };
    if rc != 0 || op.fAnyOperationsAborted != 0 {
        return Err(io::Error::other(format!("Recycle Bin refused (code {rc:#x})")));
    }
    if std::fs::symlink_metadata(&abs).is_ok() {
        return Err(io::Error::other("the item is still there"));
    }
    Ok(None)
}

/// Empty the Recycle Bin on every drive, for good. Cannot be undone.
pub fn empty_trash() -> io::Result<()> {
    use windows_sys::Win32::UI::Shell::{SHEmptyRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND};
    // SAFETY: no owner window, all drives (null root), flags only.
    let hr = unsafe { SHEmptyRecycleBinW(std::ptr::null_mut(), std::ptr::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND) };
    // E_UNEXPECTED: the bin was already empty.
    if hr >= 0 || hr as u32 == 0x8000_FFFF {
        Ok(())
    } else {
        Err(io::Error::other(format!("Recycle Bin refused (code {:#x})", hr as u32)))
    }
}

/// The item is on a network drive (mapped or UNC).
fn is_remote(abs: &Path) -> bool {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetVolumePathNameW};
    use windows_sys::Win32::System::WindowsProgramming::DRIVE_REMOTE;
    let s = abs.to_string_lossy();
    if s.starts_with(r"\\") && !s.starts_with(r"\\?\") || s.starts_with(r"\\?\UNC\") {
        return true;
    }
    let w = wide(abs.as_os_str());
    let mut root = [0u16; 1024];
    // SAFETY: valid input path and output buffer with its length.
    if unsafe { GetVolumePathNameW(w.as_ptr(), root.as_mut_ptr(), root.len() as u32) } == 0 {
        return false;
    }
    // SAFETY: root is NUL-terminated by GetVolumePathNameW.
    unsafe { GetDriveTypeW(root.as_ptr()) == DRIVE_REMOTE }
}

/// Nothing to clean up (items are never put back from mpp on Windows).
pub fn trash_restored(_in_trash: &Path) {}

/// Identity of a file: (volume serial, file index), read through a handle
/// (what `fs::metadata` does too). Falls back to a path hash.
pub fn file_id(path: &Path, meta: &Metadata) -> (u64, u64) {
    let w = wide(path.as_os_str());
    // SAFETY: valid NUL-terminated path; no access rights are requested.
    let h = unsafe {
        CreateFileW(
            w.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null_mut(),
        )
    };
    if h != INVALID_HANDLE_VALUE {
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: h is an open handle; info is a valid out-param.
        let ok = unsafe { GetFileInformationByHandle(h, &mut info) } != 0;
        unsafe { CloseHandle(h) };
        if ok {
            return (info.dwVolumeSerialNumber as u64, (info.nFileIndexHigh as u64) << 32 | info.nFileIndexLow as u64);
        }
    }
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.to_string_lossy().to_lowercase().hash(&mut h);
    (meta.creation_time(), h.finish())
}

/// A Unix-style mode made from the attributes (so the permission column
/// shows r/w), owner and group 0.
pub fn file_meta(meta: &Metadata) -> FileMeta {
    let ro = meta.file_attributes() & FILE_ATTRIBUTE_READONLY != 0;
    let kind = if meta.file_type().is_symlink() {
        0o120000
    } else if meta.is_dir() {
        0o040000
    } else {
        0o100000
    };
    let perm = if ro { 0o555 } else { 0o755 };
    FileMeta { mode: kind | perm, uid: 0, gid: 0 }
}

/// Find does not cross volumes; Windows volumes are separate drive letters
/// already, so every item reports the same device.
pub fn device(_meta: &Metadata) -> u64 {
    0
}

/// Dot files, and items with the hidden or system attribute.
pub fn is_hidden(name: &str, meta: &Metadata) -> bool {
    name.starts_with('.') || meta.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0
}

pub fn local_time(t: SystemTime) -> Option<LocalTime> {
    // FILETIME counts 100 ns since 1601-01-01.
    let since_unix = t.duration_since(UNIX_EPOCH).ok()?;
    let ticks = since_unix.as_nanos() / 100 + 116_444_736_000_000_000;
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut utc: SYSTEMTIME = unsafe { std::mem::zeroed() };
    let mut local: SYSTEMTIME = unsafe { std::mem::zeroed() };
    // SAFETY: valid in/out pointers; a null time zone means the current one.
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc) == 0 || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) == 0 {
            return None;
        }
    }
    Some(LocalTime {
        year: local.wYear as i32,
        month: local.wMonth as u32,
        day: local.wDay as u32,
        hour: local.wHour as u32,
        minute: local.wMinute as u32,
        second: local.wSecond as u32,
        millis: local.wMilliseconds as u32,
    })
}

/// The user's locale ("ko-KR").
pub fn preferred_languages() -> Vec<String> {
    use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
    let mut buf = [0u16; 85];
    // SAFETY: buf has the documented maximum size (LOCALE_NAME_MAX_LENGTH).
    let n = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 1 {
        return vec![];
    }
    vec![std::ffi::OsString::from_wide(&buf[..n as usize - 1]).to_string_lossy().into_owned()]
}

pub mod users {
    //! Windows has no Unix owners: the owner columns are not shown.

    use std::path::Path;

    pub const SHOW_OWNER: bool = false;

    pub fn current_uid() -> u32 {
        0
    }

    pub fn user_name(_uid: u32) -> String {
        String::new()
    }

    pub fn group_name(_gid: u32) -> String {
        String::new()
    }

    /// Not read-only (ACLs are not checked).
    pub fn can_write(path: &Path) -> bool {
        std::fs::symlink_metadata(path).is_ok_and(|m| !m.permissions().readonly())
    }
}

pub mod shell {
    //! Command lines run through `cmd.exe`.

    use std::process::Command;

    pub fn command(line: &str) -> Command {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("cmd.exe");
        c.raw_arg("/S /C \"").raw_arg(line).raw_arg("\"");
        c
    }

    /// Windows file names cannot contain `"`, so plain double quotes do.
    /// cmd.exe still expands `%VAR%` (and `!VAR!`) inside quotes: callers
    /// check [`safe_path`] first.
    pub fn quote(s: &str) -> String {
        format!("\"{s}\"")
    }

    /// A path cmd.exe passes through unchanged.
    pub fn safe_path(s: &str) -> bool {
        !s.contains('%') && !s.contains('!')
    }

    /// No pager ships with Windows that handles UTF-8 well: Notepad.
    pub fn pager_line(quoted_file: &str) -> Option<String> {
        Some(format!("start \"\" notepad.exe {quoted_file}"))
    }

    pub fn default_editor() -> String {
        std::env::var("VISUAL").or_else(|_| std::env::var("EDITOR")).ok().filter(|e| !e.trim().is_empty()).unwrap_or_else(|| "notepad".to_string())
    }
}

pub mod dirs {
    use std::path::PathBuf;

    pub fn home_dir() -> Option<PathBuf> {
        std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from)
    }

    /// `%APPDATA%\mpp`
    pub fn config_dir() -> Option<PathBuf> {
        std::env::var_os("APPDATA").map(PathBuf::from).or_else(|| home_dir().map(|h| h.join("AppData").join("Roaming"))).map(|d| d.join("mpp"))
    }
}

pub mod clipboard {
    //! Unicode text on the Win32 clipboard.

    use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData};
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
    use windows_sys::Win32::System::Ole::CF_UNICODETEXT;

    fn open() -> bool {
        for _ in 0..10 {
            // SAFETY: no owner window is needed for text.
            if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        false
    }

    pub fn copy(text: &str) {
        let w: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        if !open() {
            return;
        }
        // SAFETY: the clipboard is open; the memory is handed to the system
        // on success and freed by us otherwise.
        unsafe {
            EmptyClipboard();
            let h = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
            if !h.is_null() {
                let p = GlobalLock(h) as *mut u16;
                if !p.is_null() {
                    std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                    GlobalUnlock(h);
                    if SetClipboardData(CF_UNICODETEXT as u32, h).is_null() {
                        GlobalFree(h);
                    }
                } else {
                    GlobalFree(h);
                }
            }
            CloseClipboard();
        }
    }

    pub fn paste() -> String {
        if !open() {
            return String::new();
        }
        let mut out = String::new();
        // SAFETY: the clipboard is open; the text is NUL-terminated UTF-16.
        unsafe {
            let h = GetClipboardData(CF_UNICODETEXT as u32);
            if !h.is_null() {
                let p = GlobalLock(h) as *const u16;
                if !p.is_null() {
                    let max = GlobalSize(h) / 2;
                    let mut n = 0;
                    while n < max && *p.add(n) != 0 {
                        n += 1;
                    }
                    out = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
                    GlobalUnlock(h);
                }
            }
            CloseClipboard();
        }
        out
    }
}
