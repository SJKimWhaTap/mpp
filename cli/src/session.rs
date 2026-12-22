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

//! Session restore and the folders given on the command line.

use std::fs;
use std::path::{Path, PathBuf};


#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenRequest {
    pub left: Option<PathBuf>,
    pub right: Option<PathBuf>,
    /// Name of the entry to put the cursor on in the left pane.
    pub cursor: Option<String>,
}

/// Settings, session and keys: `~/Library/Application Support/mpp` on
/// macOS, `~/.config/mpp` on Linux, `%APPDATA%\mpp` on Windows.
pub fn support_dir() -> Option<PathBuf> {
    mpp_sys::dirs::config_dir()
}

fn session_file() -> Option<PathBuf> {
    support_dir().map(|d| d.join("session"))
}

/// The two folders, then the pane layout ('1', '2' or '3').
pub fn save(left: &Path, right: &Path, layout: char) {
    let Some(f) = session_file() else { return };
    if let Some(dir) = f.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(f, format!("{}\n{}\n{layout}\n", left.display(), right.display()));
}

/// The layout saved last time (sessions from before 0.1.7 have none).
pub fn load_layout() -> Option<char> {
    let text = fs::read_to_string(session_file()?).ok()?;
    text.lines().nth(2).and_then(|l| l.trim().chars().next()).filter(|c| matches!(c, '1' | '2' | '3'))
}

pub fn load() -> Option<(PathBuf, PathBuf)> {
    let text = fs::read_to_string(session_file()?).ok()?;
    let mut lines = text.lines();
    let l = PathBuf::from(lines.next()?);
    let r = PathBuf::from(lines.next()?);
    (l.is_dir() && r.is_dir()).then_some((l, r))
}

/// Turn a path argument into (folder, cursor name): a file opens its parent
/// folder with the cursor on the file.
pub fn split_target(p: &Path) -> (PathBuf, Option<String>) {
    if p.is_dir() {
        (p.to_path_buf(), None)
    } else {
        let parent = p.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("/"));
        (parent, p.file_name().map(|n| n.to_string_lossy().into_owned()))
    }
}

/// `mpp [left] [right]`: relative paths against the shell's directory; a
/// file opens its folder with the cursor on it.
pub fn from_args(args: &[String]) -> OpenRequest {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
    let paths: Vec<PathBuf> = args
        .iter()
        .filter(|a| !a.starts_with('-'))
        .map(|a| crate::state::resolve_path(&cwd, a))
        .collect();
    let mut req = OpenRequest::default();
    if let Some(first) = paths.first() {
        let (dir, cursor) = split_target(first);
        req.left = Some(dir);
        req.cursor = cursor;
    }
    if let Some(second) = paths.get(1) {
        req.right = Some(split_target(second).0);
    }
    req
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_target_opens_parent_with_cursor() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("server.log");
        fs::write(&f, "x").unwrap();
        assert_eq!(split_target(&f), (d.path().to_path_buf(), Some("server.log".into())));
        assert_eq!(split_target(d.path()), (d.path().to_path_buf(), None));
    }
}
