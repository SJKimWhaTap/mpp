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

//! One panel: directory listing, cursor, checks, filter and sort.
//!
//! Rules from the PRD (section 4):
//! - The cursor and the checks are separate. Work applies to the checked
//!   entries if any, otherwise to the cursor entry.
//! - Checks belong to one panel. Changing folder clears them.
//! - Entries hidden by a filter or by the hidden-files setting lose their check,
//!   and the caller is told how many, so nothing invisible is ever acted on.
//! - Sorting alone keeps checks (they are keyed by file identity).
//! - A bulk uncheck can be restored once (⌘Z).

use std::cmp::Ordering;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::entry::{Entry, FileId};
use crate::text::{filter_matches, natural_cmp};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Name,
    Size,
    Modified,
    Extension,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortSpec {
    pub key: SortKey,
    pub ascending: bool,
}

impl Default for SortSpec {
    fn default() -> Self {
        SortSpec {
            key: SortKey::Name,
            ascending: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PaneState {
    dir: PathBuf,
    all: Vec<Entry>,
    /// Indices into `all`, in display order.
    visible: Vec<usize>,
    /// Index into `visible`.
    cursor: usize,
    checked: HashSet<FileId>,
    filter: String,
    sort: SortSpec,
    show_hidden: bool,
    /// Checks removed by the last bulk uncheck, restorable once.
    restorable: Option<HashSet<FileId>>,
    /// Show a `..` row at the top.
    parent_row: bool,
}

impl PaneState {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        PaneState {
            dir: dir.into(),
            all: Vec::new(),
            visible: Vec::new(),
            cursor: 0,
            checked: HashSet::new(),
            filter: String::new(),
            sort: SortSpec::default(),
            show_hidden: false,
            restorable: None,
            parent_row: false,
        }
    }

    /// Turn the `..` row on or off (takes effect on the next load).
    pub fn set_parent_row(&mut self, on: bool) {
        self.parent_row = on;
    }

    // ----- listing -------------------------------------------------------

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Show a (possibly new) directory. Changing directory clears checks and
    /// the filter. `focus` puts the cursor on the entry with that name, e.g.
    /// the folder we just came out of.
    pub fn load(&mut self, dir: impl Into<PathBuf>, entries: Vec<Entry>, focus: Option<&str>) {
        let dir = dir.into();
        if dir != self.dir {
            self.checked.clear();
            self.restorable = None;
            self.filter.clear();
            self.dir = dir;
            self.cursor = 0;
        }
        let keep = self.cursor_entry().map(|e| e.id);
        self.all = entries;
        self.all.retain(|e| !e.is_parent());
        if self.parent_row {
            if let Some(up) = Entry::parent_row(&self.dir) {
                self.all.push(up);
            }
        }
        let present: HashSet<FileId> = self.all.iter().map(|e| e.id).collect();
        self.checked.retain(|id| present.contains(id));
        self.rebuild_visible();
        let target = focus
            .and_then(|name| self.position_by_name(name))
            .or_else(|| keep.and_then(|id| self.position_by_id(id)));
        self.cursor = target.unwrap_or(self.cursor);
        self.clamp_cursor();
    }

    fn rebuild_visible(&mut self) {
        let show_hidden = self.show_hidden;
        let filter = self.filter.clone();
        let mut idx: Vec<usize> = (0..self.all.len())
            .filter(|&i| {
                let e = &self.all[i];
                e.is_parent() || ((show_hidden || !e.hidden) && filter_matches(&e.name, &filter))
            })
            .collect();
        let sort = self.sort;
        let all = &self.all;
        idx.sort_by(|&a, &b| compare(&all[a], &all[b], sort));
        self.visible = idx;
    }

    /// Drop checks of entries that are no longer visible. Returns how many.
    fn drop_invisible_checks(&mut self) -> usize {
        let visible: HashSet<FileId> = self.visible.iter().map(|&i| self.all[i].id).collect();
        let removed: HashSet<FileId> = self
            .checked
            .iter()
            .filter(|id| !visible.contains(id))
            .copied()
            .collect();
        if !removed.is_empty() {
            self.checked.retain(|id| visible.contains(id));
            self.restorable = Some(removed.clone());
        }
        removed.len()
    }

    // ----- queries -------------------------------------------------------

    pub fn len(&self) -> usize {
        self.visible.len()
    }

    /// Number of real entries shown (the `..` row not counted).
    pub fn item_count(&self) -> usize {
        self.visible_entries().filter(|e| !e.is_parent()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.visible.is_empty()
    }

    pub fn entry(&self, row: usize) -> Option<&Entry> {
        self.visible.get(row).map(|&i| &self.all[i])
    }

    pub fn visible_entries(&self) -> impl Iterator<Item = &Entry> {
        self.visible.iter().map(|&i| &self.all[i])
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn cursor_entry(&self) -> Option<&Entry> {
        self.entry(self.cursor)
    }

    pub fn is_checked(&self, row: usize) -> bool {
        self.entry(row).is_some_and(|e| self.checked.contains(&e.id))
    }

    pub fn checked_count(&self) -> usize {
        self.checked.len()
    }

    pub fn checked_size(&self) -> u64 {
        self.visible_entries()
            .filter(|e| self.checked.contains(&e.id))
            .map(|e| e.size)
            .sum()
    }

    /// What an operation acts on: checked entries (display order) if any,
    /// otherwise the cursor entry.
    pub fn targets(&self) -> Vec<&Entry> {
        if self.checked.is_empty() {
            self.cursor_entry().filter(|e| !e.is_parent()).into_iter().collect()
        } else {
            self.visible_entries()
                .filter(|e| self.checked.contains(&e.id))
                .collect()
        }
    }

    pub fn filter(&self) -> &str {
        &self.filter
    }

    pub fn sort(&self) -> SortSpec {
        self.sort
    }

    pub fn show_hidden(&self) -> bool {
        self.show_hidden
    }

    pub fn can_restore_checks(&self) -> bool {
        self.restorable.is_some()
    }

    fn position_by_id(&self, id: FileId) -> Option<usize> {
        self.visible.iter().position(|&i| self.all[i].id == id)
    }

    fn position_by_name(&self, name: &str) -> Option<usize> {
        self.visible.iter().position(|&i| self.all[i].name == name)
    }

    // ----- cursor --------------------------------------------------------

    fn clamp_cursor(&mut self) {
        if self.visible.is_empty() {
            self.cursor = 0;
        } else if self.cursor >= self.visible.len() {
            self.cursor = self.visible.len() - 1;
        }
    }

    pub fn set_cursor(&mut self, row: usize) {
        self.cursor = row;
        self.clamp_cursor();
    }

    pub fn move_cursor(&mut self, delta: isize) {
        let max = self.visible.len().saturating_sub(1) as isize;
        let next = (self.cursor as isize + delta).clamp(0, max.max(0));
        self.cursor = next as usize;
    }

    pub fn cursor_home(&mut self) {
        self.cursor = 0;
    }

    pub fn cursor_end(&mut self) {
        self.cursor = self.visible.len().saturating_sub(1);
    }

    // ----- checks --------------------------------------------------------

    /// M: toggle the cursor entry and move one row down.
    pub fn toggle_check(&mut self) {
        if self.cursor_entry().is_some_and(|e| e.is_parent()) {
            self.move_cursor(1);
            return;
        }
        if let Some(id) = self.cursor_entry().map(|e| e.id) {
            if !self.checked.remove(&id) {
                self.checked.insert(id);
            }
            self.restorable = None;
            self.move_cursor(1);
        }
    }

    /// ⌘-click: toggle one row's check without moving the cursor.
    pub fn toggle_check_at(&mut self, row: usize) {
        if let Some(id) = self.entry(row).filter(|e| !e.is_parent()).map(|e| e.id) {
            if !self.checked.remove(&id) {
                self.checked.insert(id);
            }
            self.restorable = None;
        }
    }

    /// ⇧-click: check every row between `from` and `to` (inclusive) and put
    /// the cursor on `to`. Other checks are kept. If `to` is already checked,
    /// the same range is unchecked instead (⇧-click again to undo).
    pub fn check_range(&mut self, from: usize, to: usize) {
        if self.visible.is_empty() {
            return;
        }
        let last = self.visible.len() - 1;
        let (a, b) = if from <= to { (from, to) } else { (to, from) };
        let ids: Vec<FileId> = (a.min(last)..=b.min(last))
            .filter_map(|r| self.entry(r).filter(|e| !e.is_parent()).map(|e| e.id))
            .collect();
        if self.is_checked(to.min(last)) {
            for id in ids {
                self.checked.remove(&id);
            }
        } else {
            self.checked.extend(ids);
        }
        self.restorable = None;
        self.set_cursor(to);
    }

    /// ⌘A: check every visible entry (never hidden ones).
    pub fn check_all_visible(&mut self) {
        let ids: Vec<FileId> = self.visible_entries().filter(|e| !e.is_parent()).map(|e| e.id).collect();
        self.checked.extend(ids);
        self.restorable = None;
    }

    /// Esc on the checks layer. Returns how many were unchecked.
    pub fn clear_checks(&mut self) -> usize {
        let n = self.checked.len();
        if n > 0 {
            self.restorable = Some(std::mem::take(&mut self.checked));
        }
        n
    }

    /// ⌘Z after a bulk uncheck. Only entries still visible come back.
    pub fn restore_checks(&mut self) -> usize {
        let Some(saved) = self.restorable.take() else {
            return 0;
        };
        let visible: HashSet<FileId> = self.visible_entries().map(|e| e.id).collect();
        let back: Vec<FileId> = saved.into_iter().filter(|id| visible.contains(id)).collect();
        let n = back.len();
        self.checked.extend(back);
        n
    }

    // ----- filter / hidden / sort ---------------------------------------

    /// Set the name filter. Returns how many checks were dropped because
    /// their entries became invisible.
    pub fn set_filter(&mut self, query: &str) -> usize {
        let keep = self.cursor_entry().map(|e| e.id);
        self.filter = query.to_string();
        self.rebuild_visible();
        let first_real = self.visible_entries().position(|e| !e.is_parent()).unwrap_or(0);
        self.cursor = match keep.and_then(|id| self.position_by_id(id)) {
            // While filtering, land on the first match instead of `..`.
            Some(pos) if !(self.entry(pos).is_some_and(|e| e.is_parent()) && !query.is_empty()) => pos,
            _ => first_real,
        };
        self.clamp_cursor();
        self.drop_invisible_checks()
    }

    pub fn clear_filter(&mut self) {
        self.set_filter("");
    }

    pub fn set_show_hidden(&mut self, show: bool) -> usize {
        let keep = self.cursor_entry().map(|e| e.id);
        self.show_hidden = show;
        self.rebuild_visible();
        self.cursor = keep.and_then(|id| self.position_by_id(id)).unwrap_or(0);
        self.clamp_cursor();
        self.drop_invisible_checks()
    }

    /// Sorting keeps both the cursor entry and the checks.
    pub fn set_sort(&mut self, sort: SortSpec) {
        let keep = self.cursor_entry().map(|e| e.id);
        self.sort = sort;
        self.rebuild_visible();
        if let Some(pos) = keep.and_then(|id| self.position_by_id(id)) {
            self.cursor = pos;
        }
        self.clamp_cursor();
    }
}

/// Folders first, then the chosen key; ties broken by natural name order.
fn compare(a: &Entry, b: &Entry, sort: SortSpec) -> Ordering {
    let up = b.is_parent().cmp(&a.is_parent());
    if up != Ordering::Equal {
        return up;
    }
    let dirs = b.is_dir().cmp(&a.is_dir());
    if dirs != Ordering::Equal {
        return dirs;
    }
    let by_name = || natural_cmp(&a.name, &b.name);
    let ord = match sort.key {
        SortKey::Name => by_name(),
        SortKey::Size => a.size.cmp(&b.size).then_with(by_name),
        SortKey::Modified => a.modified.cmp(&b.modified).then_with(by_name),
        SortKey::Extension => natural_cmp(
            a.extension().unwrap_or(""),
            b.extension().unwrap_or(""),
        )
        .then_with(by_name),
    };
    if sort.ascending {
        ord
    } else {
        ord.reverse()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::EntryKind;

    fn e(name: &str, ino: u64, kind: EntryKind, size: u64) -> Entry {
        Entry {
            name: name.into(),
            path: PathBuf::from("/d").join(name),
            kind,
            size,
            modified: None,
            id: FileId { dev: 1, ino },
            hidden: name.starts_with('.'),
            mode: 0o100644,
            uid: 0,
            gid: 0,
        }
    }

    fn sample() -> Vec<Entry> {
        vec![
            e("결제-메모.md", 5, EntryKind::File, 4_000),
            e("결제-api.log", 2, EntryKind::File, 18_000_000),
            e("이전 자료", 1, EntryKind::Dir, 0),
            e("결제-db.log", 3, EntryKind::File, 16_000_000),
            e("결제-trace.zip", 4, EntryKind::File, 8_000_000),
            e(".hidden", 6, EntryKind::File, 1),
        ]
    }

    fn names(p: &PaneState) -> Vec<&str> {
        p.visible_entries().map(|e| e.name.as_str()).collect()
    }

    fn loaded() -> PaneState {
        let mut p = PaneState::new("/d");
        p.load("/d", sample(), None);
        p
    }

    #[test]
    fn folders_first_natural_order_hidden_excluded() {
        let p = loaded();
        assert_eq!(
            names(&p),
            ["이전 자료", "결제-api.log", "결제-db.log", "결제-trace.zip", "결제-메모.md"]
        );
    }

    #[test]
    fn prd_example_checked_files_win_over_cursor() {
        let mut p = loaded();
        p.set_cursor(1);
        p.toggle_check();
        p.toggle_check();
        p.toggle_check();
        // Cursor moved to the memo, which is not checked.
        assert_eq!(p.cursor_entry().unwrap().name, "결제-메모.md");
        let t: Vec<&str> = p.targets().iter().map(|e| e.name.as_str()).collect();
        assert_eq!(t, ["결제-api.log", "결제-db.log", "결제-trace.zip"]);
        assert_eq!(p.checked_size(), 42_000_000);
    }

    #[test]
    fn without_checks_cursor_is_the_target() {
        let mut p = loaded();
        p.set_cursor(4);
        let t: Vec<&str> = p.targets().iter().map(|e| e.name.as_str()).collect();
        assert_eq!(t, ["결제-메모.md"]);
    }

    #[test]
    fn filter_drops_checks_of_hidden_entries_and_can_restore() {
        let mut p = loaded();
        p.set_cursor(0);
        p.toggle_check(); // folder
        p.toggle_check(); // api.log
        let dropped = p.set_filter("log");
        assert_eq!(dropped, 1);
        assert_eq!(p.checked_count(), 1);
        assert_eq!(names(&p), ["결제-api.log", "결제-db.log"]);
        p.clear_filter();
        assert_eq!(p.restore_checks(), 1);
        assert_eq!(p.checked_count(), 2);
    }

    #[test]
    fn sort_keeps_checks_and_cursor() {
        let mut p = loaded();
        p.set_cursor(2);
        p.toggle_check(); // db.log, cursor -> trace.zip
        p.set_sort(SortSpec {
            key: SortKey::Size,
            ascending: false,
        });
        assert_eq!(p.cursor_entry().unwrap().name, "결제-trace.zip");
        assert_eq!(p.checked_count(), 1);
        assert!(p.targets()[0].name == "결제-db.log");
    }

    #[test]
    fn changing_directory_clears_checks_and_filter() {
        let mut p = loaded();
        p.toggle_check();
        p.set_filter("결제");
        p.load("/other", sample(), None);
        assert_eq!(p.checked_count(), 0);
        assert_eq!(p.filter(), "");
    }

    #[test]
    fn coming_back_up_focuses_previous_folder() {
        let mut p = PaneState::new("/d/이전 자료");
        p.load("/d", sample(), Some("이전 자료"));
        assert_eq!(p.cursor_entry().unwrap().name, "이전 자료");
    }

    #[test]
    fn refresh_keeps_cursor_by_identity_and_drops_vanished_checks() {
        let mut p = loaded();
        p.set_cursor(2); // db.log
        p.toggle_check(); // cursor -> trace.zip
        let mut next = sample();
        next.retain(|e| e.id.ino != 3); // db.log deleted elsewhere
        p.load("/d", next, None);
        assert_eq!(p.cursor_entry().unwrap().name, "결제-trace.zip");
        assert_eq!(p.checked_count(), 0);
    }

    #[test]
    fn check_all_only_visible_and_hidden_toggle_drops() {
        let mut p = loaded();
        p.set_show_hidden(true);
        p.set_filter("결제");
        p.check_all_visible();
        assert_eq!(p.checked_count(), 4);
        p.clear_filter();
        p.check_all_visible();
        assert_eq!(p.checked_count(), 6);
        assert_eq!(p.set_show_hidden(false), 1);
        assert_eq!(p.checked_count(), 5);
    }

    #[test]
    fn esc_clear_then_restore() {
        let mut p = loaded();
        p.check_all_visible();
        assert_eq!(p.clear_checks(), 5);
        assert!(p.can_restore_checks());
        assert_eq!(p.restore_checks(), 5);
        assert!(!p.can_restore_checks());
    }

    #[test]
    fn empty_pane_is_safe() {
        let mut p = PaneState::new("/empty");
        p.load("/empty", vec![], None);
        p.move_cursor(5);
        p.toggle_check();
        assert!(p.targets().is_empty());
        assert_eq!(p.cursor(), 0);
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            /// Whatever happens, checks only ever refer to visible entries
            /// and the cursor stays in range.
            #[test]
            fn invariants_hold(ops in proptest::collection::vec(0u8..8, 0..60)) {
                let mut p = loaded();
                for op in ops {
                    match op {
                        0 => p.toggle_check(),
                        1 => p.move_cursor(-1),
                        2 => { p.set_filter("log"); }
                        3 => p.clear_filter(),
                        4 => p.check_all_visible(),
                        5 => { p.set_show_hidden(!p.show_hidden()); }
                        6 => { p.clear_checks(); }
                        _ => { p.restore_checks(); }
                    }
                    let visible: HashSet<FileId> = p.visible_entries().map(|e| e.id).collect();
                    prop_assert!(p.checked.iter().all(|id| visible.contains(id)));
                    prop_assert!(p.is_empty() || p.cursor() < p.len());
                }
            }
        }
    }

    #[test]
    fn mouse_checks() {
        let mut p = loaded();
        p.set_cursor(1);
        p.check_range(1, 3);
        assert_eq!(p.checked_count(), 3);
        assert_eq!(p.cursor(), 3);
        p.toggle_check_at(2);
        assert_eq!(p.checked_count(), 2);
        assert_eq!(p.cursor(), 3, "⌘-click keeps the cursor");
        p.check_range(4, 0); // reversed range
        assert_eq!(p.checked_count(), p.len().min(5));
        // ⇧-click on a checked row unchecks the range from the cursor.
        p.set_cursor(1);
        p.check_range(1, 3);
        assert_eq!(p.checked_count(), 2);
        assert!(!p.is_checked(2) && p.is_checked(0) && p.is_checked(4));
    }

    #[test]
    fn parent_row_is_first_and_never_a_target() {
        let mut p = PaneState::new("/d");
        p.set_parent_row(true);
        p.load("/d", sample(), None);
        assert_eq!(names(&p)[0], "..");
        assert_eq!(p.item_count(), 5);
        // Stays through a filter that matches nothing.
        p.set_filter("없는이름");
        assert_eq!(names(&p), [".."]);
        p.clear_filter();
        // Not checkable, not a target.
        p.set_cursor(0);
        assert!(p.targets().is_empty());
        p.toggle_check();
        assert_eq!(p.checked_count(), 0);
        assert_eq!(p.cursor(), 1, "M on .. just moves down");
        p.check_all_visible();
        assert_eq!(p.checked_count(), 5);
        p.check_range(0, 2);
        assert!(!p.is_checked(0));
        // Root has no parent row.
        let mut r = PaneState::new("/");
        r.set_parent_row(true);
        r.load("/", sample(), None);
        assert_ne!(names(&r)[0], "..");
    }

}
