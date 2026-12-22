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

//! Find by part of a name, in every subfolder of a folder.
//!
//! The walk runs on its own thread, breadth first (shallow results first),
//! and fills a shared list the screen reads each frame. It never follows
//! symlinks, never leaves the starting volume (like `find -xdev`), does not
//! look inside app bundles, and skips hidden items unless they are shown.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use unicode_normalization::UnicodeNormalization;

/// Stop after this many results.
pub const MAX_RESULTS: usize = 5000;


/// Folders that are single documents to the user; not searched inside.
const PACKAGES: [&str; 8] = ["app", "bundle", "framework", "photoslibrary", "musiclibrary", "xcarchive", "pkg", "plugin"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub path: PathBuf,
    pub is_dir: bool,
}

#[derive(Default)]
struct Shared {
    hits: Mutex<Vec<Hit>>,
    scanned: AtomicUsize,
    done: AtomicBool,
    cancel: AtomicBool,
}

pub struct Search {
    pub root: PathBuf,
    pub query: String,
    shared: Arc<Shared>,
    /// Selected row and first visible row in the result list.
    pub sel: usize,
    pub off: usize,
}

/// Lowercase and NFC, char by char so that positions line up with the
/// NFC display string.
fn fold(s: &str) -> Vec<char> {
    s.nfc().map(|c| c.to_lowercase().next().unwrap_or(c)).collect()
}

/// Char range of `query` in `name` (NFC chars), ignoring case and
/// normalization. `None` when it does not occur.
pub fn match_range(name: &str, query: &[char]) -> Option<(usize, usize)> {
    if query.is_empty() {
        return None;
    }
    let n = fold(name);
    n.windows(query.len()).position(|w| w == query).map(|i| (i, i + query.len()))
}

pub fn fold_query(q: &str) -> Vec<char> {
    fold(q.trim())
}

impl Search {
    pub fn start(root: PathBuf, query: &str, show_hidden: bool) -> Search {
        let shared = Arc::new(Shared::default());
        let s = shared.clone();
        let q = fold_query(query);
        let r = root.clone();
        std::thread::spawn(move || {
            walk(&r, &q, show_hidden, &s);
            s.done.store(true, Ordering::Release);
        });
        Search { root, query: query.trim().to_string(), shared, sel: 0, off: 0 }
    }

    pub fn len(&self) -> usize {
        self.shared.hits.lock().map(|h| h.len()).unwrap_or(0)
    }

    pub fn get(&self, i: usize) -> Option<Hit> {
        self.shared.hits.lock().ok()?.get(i).cloned()
    }

    pub fn slice(&self, from: usize, n: usize) -> Vec<Hit> {
        match self.shared.hits.lock() {
            Ok(h) => h.iter().skip(from).take(n).cloned().collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn scanned(&self) -> usize {
        self.shared.scanned.load(Ordering::Relaxed)
    }

    pub fn done(&self) -> bool {
        self.shared.done.load(Ordering::Acquire)
    }

    pub fn truncated(&self) -> bool {
        self.len() >= MAX_RESULTS
    }

    pub fn cancel(&self) {
        self.shared.cancel.store(true, Ordering::Relaxed);
    }

    /// Wait for the walk to end (tests).
    #[cfg(test)]
    pub fn wait(&self) {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !self.done() && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn is_package(name: &str) -> bool {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => PACKAGES.iter().any(|p| ext.eq_ignore_ascii_case(p)),
        _ => false,
    }
}

fn walk(root: &Path, query: &[char], show_hidden: bool, s: &Shared) {
    let Ok(root_meta) = fs::metadata(root) else { return };
    let dev = mpp_sys::device(&root_meta);
    let mut queue = VecDeque::from([root.to_path_buf()]);
    let mut batch = Vec::new();
    while let Some(dir) = queue.pop_front() {
        if s.cancel.load(Ordering::Relaxed) {
            return;
        }
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        let mut subdirs = Vec::new();
        for ent in rd.flatten() {
            if s.cancel.load(Ordering::Relaxed) {
                return;
            }
            s.scanned.fetch_add(1, Ordering::Relaxed);
            let name = ent.file_name().to_string_lossy().into_owned();
            let Ok(meta) = ent.path().symlink_metadata() else { continue };
            let hidden = mpp_sys::is_hidden(&name, &meta);
            if hidden && !show_hidden {
                continue;
            }
            let is_dir = meta.is_dir();
            if match_range(&name, query).is_some() {
                batch.push(Hit { path: ent.path(), is_dir });
            }
            if is_dir && mpp_sys::device(&meta) == dev && !is_package(&name) {
                subdirs.push(ent.path());
            }
        }
        if !batch.is_empty() {
            batch.sort_by(|a, b| a.path.cmp(&b.path));
            let mut hits = s.hits.lock().unwrap();
            let room = MAX_RESULTS - hits.len();
            hits.extend(batch.drain(..).take(room));
            if hits.len() >= MAX_RESULTS {
                return;
            }
        }
        subdirs.sort();
        queue.extend(subdirs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_by_part_of_the_name_everywhere_below() {
        let t = tempfile::tempdir().unwrap();
        let r = t.path();
        fs::create_dir_all(r.join("고객A/2024/결제")).unwrap();
        fs::create_dir_all(r.join("Demo.app/Contents")).unwrap();
        fs::create_dir_all(r.join(".git")).unwrap();
        fs::write(r.join("결제-api.LOG"), "").unwrap();
        fs::write(r.join("고객A/2024/결제/결제-db.log"), "").unwrap();
        fs::write(r.join("Demo.app/Contents/결제.txt"), "").unwrap();
        fs::write(r.join(".git/결제-old"), "").unwrap();
        let nfd: String = "결제-메모.md".nfd().collect();
        fs::write(r.join("고객A").join(nfd), "").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(r, r.join("고객A/loop")).unwrap();
        #[cfg(windows)]
        std::os::windows::fs::symlink_dir(r, r.join("고객A/loop")).unwrap();

        let s = Search::start(r.to_path_buf(), " 결제 ", false);
        s.wait();
        let names: Vec<String> = s.slice(0, 100).iter().map(|h| h.path.strip_prefix(r).unwrap().to_string_lossy().replace('\\', "/").nfc().collect()).collect();
        // Shallow first; NFD names match an NFC query; not inside .app,
        // hidden folders or through symlinks.
        assert_eq!(names, vec!["결제-api.LOG", "고객A/결제-메모.md", "고객A/2024/결제", "고객A/2024/결제/결제-db.log"]);
        assert!(s.get(2).unwrap().is_dir);

        let s = Search::start(r.to_path_buf(), "API.log", false);
        s.wait();
        assert_eq!(s.len(), 1, "case-insensitive");
        let s = Search::start(r.to_path_buf(), "old", true);
        s.wait();
        assert_eq!(s.len(), 1, "hidden items when shown");
    }

    #[test]
    fn match_positions_are_in_composed_chars() {
        let nfd: String = "고객-결제.md".nfd().collect();
        assert_eq!(match_range(&nfd, &fold_query("결제")), Some((3, 5)));
        assert_eq!(match_range("ABC", &fold_query("bc")), Some((1, 3)));
        assert_eq!(match_range("ABC", &fold_query("x")), None);
    }
}
