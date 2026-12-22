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

//! macOS: Foundation, Launch Services, UTType (objc2), copyfile, renamex_np.

pub mod apps;
mod fsx;
mod workspace;

use std::fs::Metadata;
use std::os::darwin::fs::MetadataExt;
use std::path::Path;

pub use crate::unix::{device, file_id, file_meta, local_time, shell, users};
pub use fsx::{copy_item, copy_metadata, rename_excl};
pub use workspace::{empty_trash, open_with_default_app, trash};

/// BSD `UF_HIDDEN` flag (chflags hidden), honored like Finder does.
const UF_HIDDEN: u32 = 0x0000_8000;

/// Dot files and items with the hidden flag (`/usr`, `~/Library`, ...).
pub fn is_hidden(name: &str, meta: &Metadata) -> bool {
    name.starts_with('.') || meta.st_flags() & UF_HIDDEN != 0
}

/// After an item was put back from the Trash: nothing to clean up on macOS.
pub fn trash_restored(_in_trash: &Path) {}

/// The user's preferred languages from macOS settings ("ko-KR", "en-US", ...).
pub fn preferred_languages() -> Vec<String> {
    objc2_foundation::NSLocale::preferredLanguages().iter().map(|s| s.to_string()).collect()
}

pub mod clipboard {
    use std::io::Write;
    use std::process::{Command, Stdio};

    pub fn copy(text: &str) {
        if let Ok(mut child) = Command::new("/usr/bin/pbcopy").stdin(Stdio::piped()).spawn() {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            let _ = child.wait();
        }
    }

    pub fn paste() -> String {
        Command::new("/usr/bin/pbpaste").output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
    }
}

pub mod dirs {
    use std::path::PathBuf;

    pub fn home_dir() -> Option<PathBuf> {
        std::env::var_os("HOME").map(PathBuf::from)
    }

    /// `~/Library/Application Support/mpp` (moved from the old
    /// `com.local.mpp` folder on first use).
    pub fn config_dir() -> Option<PathBuf> {
        let base = home_dir()?.join("Library/Application Support");
        let dir = base.join("mpp");
        let old = base.join("com.local.mpp");
        if !dir.exists() && old.is_dir() {
            let _ = std::fs::rename(&old, &dir);
        }
        Some(dir)
    }
}

