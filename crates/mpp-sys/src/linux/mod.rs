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

//! Linux: freedesktop Trash, xdg-open / xdg-mime and .desktop files,
//! `renameat2(RENAME_NOREPLACE)`, copy with mode, times and xattrs.

pub mod apps;
mod fsx;
mod trash;

use std::fs::Metadata;

pub use crate::unix::{device, file_id, file_meta, local_time, shell, users};
pub use apps::open_with_default_app;
pub use fsx::{copy_item, copy_metadata, rename_excl};
pub use trash::{empty_trash, trash, trash_restored};

/// Dot files are hidden (Linux has no hidden flag).
pub fn is_hidden(name: &str, _meta: &Metadata) -> bool {
    name.starts_with('.')
}

/// Languages come from the locale environment (LANGUAGE, LC_ALL, LANG),
/// which the caller reads itself.
pub fn preferred_languages() -> Vec<String> {
    std::env::var("LANGUAGE").map(|l| l.split(':').map(str::to_string).collect()).unwrap_or_default()
}

pub mod clipboard {
    //! wl-copy / xclip / xsel when there is a desktop session; otherwise
    //! the terminal's own clipboard through OSC 52 (works over ssh in most
    //! terminals).

    use std::io::Write;
    use std::process::{Command, Stdio};

    fn tools_copy() -> Vec<(&'static str, Vec<&'static str>)> {
        let mut v = Vec::new();
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            v.push(("wl-copy", vec![]));
        }
        if std::env::var_os("DISPLAY").is_some() {
            v.push(("xclip", vec!["-selection", "clipboard"]));
            v.push(("xsel", vec!["--clipboard", "--input"]));
        }
        v
    }

    pub fn copy(text: &str) {
        for (cmd, args) in tools_copy() {
            if let Ok(mut child) = Command::new(cmd).args(&args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(text.as_bytes());
                }
                if child.wait().is_ok_and(|s| s.success()) {
                    return;
                }
            }
        }
        // OSC 52: the terminal puts it on the clipboard.
        let mut out = std::io::stdout();
        let _ = write!(out, "\x1b]52;c;{}\x07", base64(text.as_bytes()));
        let _ = out.flush();
    }

    pub fn paste() -> String {
        let mut tries: Vec<(&str, Vec<&str>)> = Vec::new();
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            tries.push(("wl-paste", vec!["--no-newline"]));
        }
        if std::env::var_os("DISPLAY").is_some() {
            tries.push(("xclip", vec!["-selection", "clipboard", "-o"]));
            tries.push(("xsel", vec!["--clipboard", "--output"]));
        }
        for (cmd, args) in tries {
            if let Ok(o) = Command::new(cmd).args(&args).stderr(Stdio::null()).output() {
                if o.status.success() {
                    return String::from_utf8_lossy(&o.stdout).into_owned();
                }
            }
        }
        // Without a desktop, pasting goes through the terminal (Ctrl-Shift-V).
        String::new()
    }

    pub(crate) fn base64(data: &[u8]) -> String {
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
        for c in data.chunks(3) {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            for i in 0..4 {
                if i <= c.len() {
                    s.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
                } else {
                    s.push('=');
                }
            }
        }
        s
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn base64() {
            assert_eq!(super::base64(b""), "");
            assert_eq!(super::base64(b"f"), "Zg==");
            assert_eq!(super::base64(b"fo"), "Zm8=");
            assert_eq!(super::base64(b"foo"), "Zm9v");
            assert_eq!(super::base64("한".as_bytes()), "7ZWc");
        }
    }
}

pub mod dirs {
    use std::path::PathBuf;

    pub fn home_dir() -> Option<PathBuf> {
        std::env::var_os("HOME").map(PathBuf::from)
    }

    /// `$XDG_CONFIG_HOME/mpp`, by default `~/.config/mpp`.
    pub fn config_dir() -> Option<PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| home_dir().map(|h| h.join(".config")))?;
        Some(base.join("mpp"))
    }

    /// `$XDG_DATA_HOME`, by default `~/.local/share`.
    pub fn data_home() -> Option<PathBuf> {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| home_dir().map(|h| h.join(".local/share")))
    }
}
