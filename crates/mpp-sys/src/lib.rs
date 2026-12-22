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

//! The OS layer of mpp: everything that differs between macOS, Linux and
//! Windows sits behind this crate, with one module per OS and the same
//! function names in each. All `unsafe` FFI lives here so that `mpp-core`
//! and `mpp-fs` can `#![forbid(unsafe_code)]`.
//!
//! | | macOS | Linux | Windows |
//! |---|---|---|---|
//! | trash | NSFileManager | freedesktop Trash spec | Recycle Bin |
//! | rename without replacing | `renamex_np(RENAME_EXCL)` | `renameat2(RENAME_NOREPLACE)` | `MoveFileExW` |
//! | copy with metadata | `copyfile` | copy + mode, times, xattrs | `CopyFileExW` |
//! | file types, apps | UTType, Launch Services | xdg-mime, .desktop files | file associations |
//! | open | `open` | `xdg-open` | `ShellExecuteW` |
//! | view (non-text) | Quick Look | default app | default app |

mod text;

#[cfg(unix)]
mod unix;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as os;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as os;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as os;

pub use os::{apps, clipboard, dirs, shell, users};
/// Content sniffing: no NUL and valid UTF-8 in the first 8 KB.
pub use text::looks_like_text;
pub use os::{copy_item, copy_metadata, empty_trash, rename_excl, trash, trash_restored};
pub use os::{device, file_id, file_meta, is_hidden, local_time, open_with_default_app, preferred_languages};

/// The OS name shown to users and used in file names ("macos", "linux", "windows").
pub const OS: &str = if cfg!(target_os = "macos") {
    "macos"
} else if cfg!(windows) {
    "windows"
} else {
    "linux"
};

/// Local wall-clock time for display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub millis: u32,
}

/// Unix-style mode bits, owner and group of an entry. On Windows the mode
/// is made up from the read-only attribute and owner/group are 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileMeta {
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
}
