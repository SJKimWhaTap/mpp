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

use std::path::PathBuf;
use std::time::SystemTime;

/// Stable identity of a file: (device, inode).
///
/// The PRD uses this pair to keep checks across sorting, to block copying a
/// folder into itself, and to notice a file being swapped out by another app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FileId {
    pub dev: u64,
    pub ino: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    Dir,
    /// The `..` row at the top of a pane: goes to the parent folder.
    /// Never checked and never the target of an operation.
    Parent,
    File,
    Symlink,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// File name as stored on disk (not normalized).
    pub name: String,
    pub path: PathBuf,
    pub kind: EntryKind,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub id: FileId,
    pub hidden: bool,
    /// `st_mode` (type and permission bits) of the entry itself (not of a
    /// link's target).
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
}

impl Entry {
    pub fn is_dir(&self) -> bool {
        matches!(self.kind, EntryKind::Dir | EntryKind::Parent)
    }

    pub fn is_parent(&self) -> bool {
        self.kind == EntryKind::Parent
    }

    /// The `..` row for `dir`, if it has a parent.
    pub fn parent_row(dir: &std::path::Path) -> Option<Entry> {
        let parent = dir.parent()?;
        Some(Entry {
            name: "..".into(),
            path: parent.to_path_buf(),
            kind: EntryKind::Parent,
            size: 0,
            modified: None,
            id: FileId { dev: u64::MAX, ino: u64::MAX },
            hidden: false,
            mode: 0,
            uid: 0,
            gid: 0,
        })
    }

    /// `ls -l` style mode: type letter and nine permission letters,
    /// including setuid/setgid/sticky (`drwxr-xr-x`, `-rwsr-xr-x`).
    pub fn mode_string(&self) -> String {
        let m = self.mode;
        let t = match self.kind {
            EntryKind::Dir | EntryKind::Parent if m & 0o170000 == 0o120000 => 'l',
            EntryKind::Dir | EntryKind::Parent => 'd',
            EntryKind::Symlink => 'l',
            EntryKind::File => '-',
            EntryKind::Other => match m & 0o170000 {
                0o010000 => 'p',
                0o020000 => 'c',
                0o060000 => 'b',
                0o140000 => 's',
                _ => '?',
            },
        };
        let mut s = String::with_capacity(10);
        s.push(t);
        let bit = |b: u32, c: char| if m & b != 0 { c } else { '-' };
        let exec = |x: u32, special: u32, on: char, off: char| match (m & x != 0, m & special != 0) {
            (true, true) => on,
            (false, true) => off,
            (true, false) => 'x',
            (false, false) => '-',
        };
        s.push(bit(0o400, 'r'));
        s.push(bit(0o200, 'w'));
        s.push(exec(0o100, 0o4000, 's', 'S'));
        s.push(bit(0o040, 'r'));
        s.push(bit(0o020, 'w'));
        s.push(exec(0o010, 0o2000, 's', 'S'));
        s.push(bit(0o004, 'r'));
        s.push(bit(0o002, 'w'));
        s.push(exec(0o001, 0o1000, 't', 'T'));
        s
    }

    /// Extension without the dot, if any. Dot-files have no extension.
    pub fn extension(&self) -> Option<&str> {
        let name = self.name.as_str();
        let idx = name.rfind('.')?;
        if idx == 0 || idx + 1 == name.len() {
            None
        } else {
            Some(&name[idx + 1..])
        }
    }

    /// Byte range of the name without its extension, used when renaming
    /// ("select the name without the extension first").
    pub fn stem_len(&self) -> usize {
        match self.extension() {
            Some(ext) if !self.is_dir() => self.name.len() - ext.len() - 1,
            _ => self.name.len(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, kind: EntryKind) -> Entry {
        Entry {
            name: name.into(),
            path: PathBuf::from(name),
            kind,
            size: 0,
            modified: None,
            id: FileId { dev: 1, ino: 1 },
            hidden: name.starts_with('.'),
            mode: 0o100644,
            uid: 0,
            gid: 0,
        }
    }

    #[test]
    fn extension_and_stem() {
        assert_eq!(entry("a.log", EntryKind::File).extension(), Some("log"));
        assert_eq!(entry("a.log", EntryKind::File).stem_len(), 1);
        assert_eq!(entry(".zshrc", EntryKind::File).extension(), None);
        assert_eq!(entry("noext", EntryKind::File).stem_len(), 5);
        assert_eq!(entry("dir.d", EntryKind::Dir).stem_len(), 5);
        assert_eq!(entry("결제-메모.md", EntryKind::File).extension(), Some("md"));
    }

    #[test]
    fn mode_strings() {
        let mut e = entry("a", EntryKind::File);
        e.mode = 0o100644;
        assert_eq!(e.mode_string(), "-rw-r--r--");
        e.mode = 0o104755;
        assert_eq!(e.mode_string(), "-rwsr-xr-x");
        let mut d = entry("d", EntryKind::Dir);
        d.mode = 0o41777;
        assert_eq!(d.mode_string(), "drwxrwxrwt");
        d.mode = 0o120755; // a link to a folder
        assert_eq!(d.mode_string(), "lrwxr-xr-x");
    }
}
