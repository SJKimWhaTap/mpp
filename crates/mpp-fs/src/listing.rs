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

use std::fs;
use std::io;
use std::path::Path;

use mpp_core::{Entry, EntryKind, FileId};

/// Identity of the item at `path` (its metadata read without following a
/// final link): device and inode, or volume and file index on Windows.
pub fn file_id(path: &Path, meta: &fs::Metadata) -> FileId {
    let (dev, ino) = mpp_sys::file_id(path, meta);
    FileId { dev, ino }
}

/// Read one directory level. Symlinks are reported as links (not followed).
/// Entries that vanish while reading are skipped.
pub fn read_dir(dir: &Path) -> io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    for item in fs::read_dir(dir)? {
        let Ok(item) = item else { continue };
        if let Ok(e) = entry_for(&item.path()) {
            out.push(e);
        }
    }
    Ok(out)
}

/// Describe one path (links not followed), e.g. a file dropped from Finder.
pub fn entry_for(path: &Path) -> io::Result<Entry> {
    let path = path.to_path_buf();
    {
        let meta = fs::symlink_metadata(&path)?;
        let ft = meta.file_type();
        let kind = if ft.is_dir() {
            EntryKind::Dir
        } else if ft.is_symlink() {
            // A link to a folder behaves like a folder for navigation.
            if fs::metadata(&path).map(|m| m.is_dir()).unwrap_or(false) {
                EntryKind::Dir
            } else {
                EntryKind::Symlink
            }
        } else if ft.is_file() {
            EntryKind::File
        } else {
            EntryKind::Other
        };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let hidden = mpp_sys::is_hidden(&name, &meta);
        let m = mpp_sys::file_meta(&meta);
        Ok(Entry {
            size: if ft.is_file() { meta.len() } else { 0 },
            modified: meta.modified().ok(),
            id: file_id(&path, &meta),
            hidden,
            mode: m.mode,
            uid: m.uid,
            gid: m.gid,
            kind,
            path,
            name,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_files_dirs_links_and_hidden() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("결제-api.log"), b"12345").unwrap();
        fs::write(d.path().join(".env"), b"x").unwrap();
        fs::create_dir(d.path().join("sub")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(d.path().join("sub"), d.path().join("sub-link")).unwrap();
        #[cfg(windows)]
        std::os::windows::fs::symlink_dir(d.path().join("sub"), d.path().join("sub-link")).unwrap();
        let mut v = read_dir(d.path()).unwrap();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        let summary: Vec<(&str, EntryKind, bool, u64)> =
            v.iter().map(|e| (e.name.as_str(), e.kind, e.hidden, e.size)).collect();
        assert_eq!(
            summary,
            [
                (".env", EntryKind::File, true, 1),
                ("sub", EntryKind::Dir, false, 0),
                ("sub-link", EntryKind::Dir, false, 0),
                ("결제-api.log", EntryKind::File, false, 5),
            ]
        );
    }
}
