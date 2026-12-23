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

//! File operations with the safety rules below.
//!
//! - Targets and destination are fixed when the operation is planned.
//! - Copy into a temporary name first, then give it the final name with
//!   `renamex_np(RENAME_EXCL)`: an existing file is never replaced.
//! - Same-volume move is a single exclusive rename. Moving across volumes is
//!   refused (copy only, in the first version).
//! - Copying or moving a folder into itself is blocked by file identity.
//! - Just before each item, its identity is checked again; an item swapped
//!   by another app is skipped.
//! - Symlinks are handled as links, never followed.
//! - Cancel stops after the current item.
//! - Every operation returns an [`Undo`] record. Nothing is ever deleted
//!   permanently except mpp's own temporary copies.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use mpp_core::{Entry, FileId};

use crate::listing::file_id;

/// Prefix of mpp temporary copies. Leftovers from a crash can be recognized
/// (and only those are ever offered for cleanup).
pub const TEMP_PREFIX: &str = ".mpp-tmp-";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpKind {
    Copy,
    Move,
}

/// What to do when the destination name is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Conflict {
    /// Default: leave both the existing file and the source alone.
    #[default]
    Skip,
    /// Keep both: add a number before the extension ("a 2.log").
    KeepBoth,
}

#[derive(Clone, Debug)]
pub struct PlanItem {
    pub src: PathBuf,
    pub name: String,
    pub id: FileId,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub kind: OpKind,
    pub items: Vec<PlanItem>,
    pub dest: PathBuf,
    /// Identity of the destination folder, re-checked before every item so a
    /// retargeted path (or symlink) cannot redirect the operation.
    pub dest_id: FileId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanError {
    Empty,
    DestNotFolder,
    SameFolder,
    /// A folder would be copied or moved into itself or a subfolder.
    IntoItself(String),
    /// Moving to another volume; first version supports copy only.
    CrossVolumeMove,
    Io(String),
}

impl fmt::Display for PlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PlanError::Empty => write!(f, "작업할 항목이 없습니다"),
            PlanError::DestNotFolder => write!(f, "목적지가 폴더가 아닙니다"),
            PlanError::SameFolder => write!(f, "출발지와 목적지가 같은 폴더입니다"),
            PlanError::IntoItself(n) => write!(f, "'{n}' 폴더를 자기 안으로 옮길 수 없습니다"),
            PlanError::CrossVolumeMove => {
                write!(f, "다른 볼륨으로는 이동할 수 없습니다. 복사(C)를 사용하세요")
            }
            PlanError::Io(e) => write!(f, "{e}"),
        }
    }
}

/// Check an operation before anything is touched, and freeze its targets.
pub fn plan(kind: OpKind, sources: &[&Entry], dest: &Path) -> Result<Plan, PlanError> {
    if sources.is_empty() {
        return Err(PlanError::Empty);
    }
    let dest_meta = fs::metadata(dest).map_err(|e| PlanError::Io(e.to_string()))?;
    if !dest_meta.is_dir() {
        return Err(PlanError::DestNotFolder);
    }
    let dest_id = file_id(dest, &dest_meta);
    // Identities of the destination and all of its ancestors.
    let mut dest_chain = Vec::new();
    let canonical = fs::canonicalize(dest).map_err(|e| PlanError::Io(e.to_string()))?;
    for anc in canonical.ancestors() {
        if let Ok(m) = fs::metadata(anc) {
            dest_chain.push(file_id(anc, &m));
        }
    }
    let mut items = Vec::new();
    for e in sources {
        let meta = fs::symlink_metadata(&e.path).map_err(|err| PlanError::Io(err.to_string()))?;
        let id = file_id(&e.path, &meta);
        let parent = e.path.parent().ok_or(PlanError::SameFolder)?;
        let parent_id = fs::metadata(parent).map(|m| file_id(parent, &m)).ok();
        if parent_id == Some(dest_id) {
            return Err(PlanError::SameFolder);
        }
        if meta.is_dir() && dest_chain.contains(&id) {
            return Err(PlanError::IntoItself(e.name.clone()));
        }
        if kind == OpKind::Move && id.dev != dest_id.dev {
            return Err(PlanError::CrossVolumeMove);
        }
        items.push(PlanItem { src: e.path.clone(), name: e.name.clone(), id });
    }
    Ok(Plan { kind, items, dest: dest.to_path_buf(), dest_id })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkipReason {
    NameTaken,
    /// The item was replaced or removed by another app after planning.
    Changed,
    /// The destination folder is no longer the one that was confirmed.
    DestChanged,
}

#[derive(Debug, Default)]
pub struct Report {
    pub done: Vec<(PathBuf, PathBuf)>,
    pub skipped: Vec<(PathBuf, SkipReason)>,
    pub failed: Vec<(PathBuf, String)>,
    /// Not attempted because of cancel.
    pub cancelled: Vec<PathBuf>,
    pub undo: Option<Undo>,
}

impl Report {
    /// "10개 중 8개 이동 완료 / 1개 이름 중복 / 1개 실패"
    pub fn summary(&self, verb: &str) -> String {
        let total = self.done.len() + self.skipped.len() + self.failed.len() + self.cancelled.len();
        let mut s = format!("{total}개 중 {}개 {verb} 완료", self.done.len());
        let taken = self.skipped.iter().filter(|(_, r)| *r == SkipReason::NameTaken).count();
        let changed = self.skipped.len() - taken;
        if taken > 0 {
            s += &format!(" / {taken}개 이름 중복");
        }
        if changed > 0 {
            s += &format!(" / {changed}개 변경되어 건너뜀");
        }
        if !self.failed.is_empty() {
            s += &format!(" / {}개 실패", self.failed.len());
        }
        if !self.cancelled.is_empty() {
            s += &format!(" / {}개 중단", self.cancelled.len());
        }
        s
    }
}

/// How to undo the last operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Undo {
    /// (original, current, identity): move back.
    Moved(Vec<(PathBuf, PathBuf, FileId)>),
    /// Copies (path, identity) to send to the Trash.
    Copied(Vec<(PathBuf, FileId)>),
    /// (original, location in Trash, identity): put back.
    Trashed(Vec<(PathBuf, PathBuf, FileId)>),
    /// Folder to trash if still empty.
    CreatedFolder(PathBuf, FileId),
    /// (path, permission bits before, identity): set them back.
    Modes(Vec<(PathBuf, u32, FileId)>),
}

/// Identity of whatever is at `path` now (links not followed).
fn id_at(path: &Path) -> Option<FileId> {
    fs::symlink_metadata(path).ok().map(|m| file_id(path, &m))
}

/// The Trash, injectable so tests never touch the real one.
pub trait Trash {
    /// Where the item went, when the system says (so it can be put back).
    fn trash(&self, path: &Path) -> io::Result<Option<PathBuf>>;
}

pub struct SystemTrash;

impl Trash for SystemTrash {
    fn trash(&self, path: &Path) -> io::Result<Option<PathBuf>> {
        mpp_sys::trash(path)
    }
}

static OP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn op_id() -> String {
    let n = OP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}-{nanos:x}-{n}", std::process::id())
}

/// Finder style "name 2.ext", "name 3.ext", ... for keep-both.
pub fn numbered_name(name: &str, n: u32, is_dir: bool) -> String {
    let split = if is_dir { None } else { name.rfind('.').filter(|&i| i > 0) };
    match split {
        Some(i) => format!("{} {n}{}", &name[..i], &name[i..]),
        None => format!("{name} {n}"),
    }
}

/// Run a planned copy or move.
pub fn execute(plan: &Plan, conflict: Conflict, cancel: &AtomicBool) -> Report {
    let mut report = Report::default();
    let op = op_id();
    for (i, item) in plan.items.iter().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            report.cancelled.extend(plan.items[i..].iter().map(|it| it.src.clone()));
            break;
        }
        // The destination must still be the confirmed folder.
        if fs::metadata(&plan.dest).map(|m| file_id(&plan.dest, &m)).ok() != Some(plan.dest_id) {
            for it in &plan.items[i..] {
                report.skipped.push((it.src.clone(), SkipReason::DestChanged));
            }
            break;
        }
        // Re-check identity right before touching the item.
        match fs::symlink_metadata(&item.src) {
            Ok(m) if file_id(&item.src, &m) == item.id => {}
            _ => {
                report.skipped.push((item.src.clone(), SkipReason::Changed));
                continue;
            }
        }
        let is_dir = fs::symlink_metadata(&item.src).map(|m| m.is_dir()).unwrap_or(false);
        let result = match plan.kind {
            OpKind::Move => place(&plan.dest, &item.name, is_dir, conflict, |dst| {
                mpp_sys::rename_excl(&item.src, dst)
            }),
            OpKind::Copy => {
                let tmp = plan.dest.join(format!("{TEMP_PREFIX}{op}-{i}"));
                match copy_to_temp(&item.src, &tmp, cancel) {
                    Ok(tmp_id) => {
                        let r = place(&plan.dest, &item.name, is_dir, conflict, |dst| {
                            mpp_sys::rename_excl(&tmp, dst)
                        });
                        if !matches!(r, Ok(Some(_))) {
                            remove_own_temp(&tmp, tmp_id);
                        }
                        r
                    }
                    Err((e, created)) => {
                        if let Some(id) = created {
                            remove_own_temp(&tmp, id);
                        }
                        Err(e)
                    }
                }
            }
        };
        match result {
            Ok(Some(dst)) => report.done.push((item.src.clone(), dst)),
            Ok(None) => report.skipped.push((item.src.clone(), SkipReason::NameTaken)),
            Err(e) => report.failed.push((item.src.clone(), e.to_string())),
        }
    }
    if !report.done.is_empty() {
        report.undo = Some(match plan.kind {
            OpKind::Move => Undo::Moved(
                report.done.iter().filter_map(|(s, d)| Some((s.clone(), d.clone(), id_at(d)?))).collect(),
            ),
            OpKind::Copy => Undo::Copied(report.done.iter().filter_map(|(_, d)| Some((d.clone(), id_at(d)?))).collect()),
        });
    }
    report
}

/// Try the final name, then numbered names for keep-both.
/// `Ok(None)` means skipped because the name is taken.
fn place(
    dest: &Path,
    name: &str,
    is_dir: bool,
    conflict: Conflict,
    mut attempt: impl FnMut(&Path) -> io::Result<()>,
) -> io::Result<Option<PathBuf>> {
    let mut n = 1;
    loop {
        let candidate = if n == 1 { name.to_string() } else { numbered_name(name, n, is_dir) };
        let dst = dest.join(&candidate);
        match attempt(&dst) {
            Ok(()) => return Ok(Some(dst)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => match conflict {
                Conflict::Skip => return Ok(None),
                Conflict::KeepBoth if n < 10_000 => n += 1,
                Conflict::KeepBoth => return Err(e),
            },
            Err(e) => return Err(e),
        }
    }
}

/// Copy a file, symlink or folder tree to `to` (which must not exist).
fn copy_tree(from: &Path, to: &Path, cancel: &AtomicBool) -> io::Result<()> {
    let meta = fs::symlink_metadata(from)?;
    if !meta.is_dir() {
        return mpp_sys::copy_item(from, to);
    }
    fs::create_dir(to)?;
    for child in fs::read_dir(from)? {
        if cancel.load(Ordering::SeqCst) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "중단됨"));
        }
        let child = child?;
        copy_tree(&child.path(), &to.join(child.file_name()), cancel)?;
    }
    mpp_sys::copy_metadata(from, to)
}

/// Create the temporary copy. On failure, tells whether this call created
/// the temp item (and its identity), so only our own item is ever cleaned up.
fn copy_to_temp(from: &Path, tmp: &Path, cancel: &AtomicBool) -> Result<FileId, (io::Error, Option<FileId>)> {
    let meta = fs::symlink_metadata(from).map_err(|e| (e, None))?;
    if !meta.is_dir() {
        // Exclusive: fails without creating anything if `tmp` exists.
        mpp_sys::copy_item(from, tmp).map_err(|e| (e, None))?;
        return id_at(tmp).ok_or_else(|| (io::Error::other("temporary copy vanished"), None));
    }
    // create_dir is exclusive too.
    fs::create_dir(tmp).map_err(|e| (e, None))?;
    let id = id_at(tmp).ok_or_else(|| (io::Error::other("temporary folder vanished"), None))?;
    let result = (|| {
        for child in fs::read_dir(from)? {
            if cancel.load(Ordering::SeqCst) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "중단됨"));
            }
            let child = child?;
            copy_tree(&child.path(), &tmp.join(child.file_name()), cancel)?;
        }
        mpp_sys::copy_metadata(from, tmp)
    })();
    result.map(|()| id).map_err(|e| (e, Some(id)))
}

/// Remove a temporary copy that mpp itself created in this operation:
/// the name must carry our prefix and the identity must match what we created.
fn remove_own_temp(tmp: &Path, created: FileId) {
    let is_ours = tmp
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with(TEMP_PREFIX))
        && id_at(tmp) == Some(created);
    if !is_ours {
        return;
    }
    let _ = match fs::symlink_metadata(tmp) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(tmp),
        Ok(_) => fs::remove_file(tmp),
        Err(_) => Ok(()),
    };
}

/// Move items to the Trash.
pub fn trash_items(items: &[&Entry], trash: &dyn Trash) -> Report {
    let mut report = Report::default();
    let mut undo = Vec::new();
    for e in items {
        match fs::symlink_metadata(&e.path) {
            Ok(m) if file_id(&e.path, &m) == e.id => {}
            _ => {
                report.skipped.push((e.path.clone(), SkipReason::Changed));
                continue;
            }
        }
        match trash.trash(&e.path) {
            Ok(Some(at)) => {
                report.done.push((e.path.clone(), at.clone()));
                undo.push((e.path.clone(), at, e.id));
            }
            // Windows: in the Recycle Bin, but not undoable from mpp.
            Ok(None) => report.done.push((e.path.clone(), e.path.clone())),
            Err(err) => report.failed.push((e.path.clone(), err.to_string())),
        }
    }
    if !undo.is_empty() {
        report.undo = Some(Undo::Trashed(undo));
    }
    report
}

/// Rename one item (exclusive: never replaces).
pub fn rename(entry: &Entry, new_name: &str) -> io::Result<Undo> {
    validate_name(new_name)?;
    if id_at(&entry.path) != Some(entry.id) {
        return Err(io::Error::new(io::ErrorKind::NotFound, "파일이 바뀌었거나 사라졌습니다. 새로고침(Ctrl-R) 후 다시 시도하세요"));
    }
    let parent = entry.path.parent().ok_or_else(|| io::Error::other("no parent"))?;
    let to = parent.join(new_name);
    mpp_sys::rename_excl(&entry.path, &to)?;
    // Some file systems (FAT on Windows) derive the id from the entry.
    let id = id_at(&to).unwrap_or(entry.id);
    Ok(Undo::Moved(vec![(entry.path.clone(), to, id)]))
}

/// Create a folder (fails if the name exists).
pub fn new_folder(dir: &Path, name: &str) -> io::Result<(PathBuf, Undo)> {
    validate_name(name)?;
    let path = dir.join(name);
    fs::create_dir(&path)?;
    let id = id_at(&path).ok_or_else(|| io::Error::other("새 폴더를 찾을 수 없습니다"))?;
    Ok((path.clone(), Undo::CreatedFolder(path, id)))
}

fn validate_name(name: &str) -> io::Result<()> {
    if name.is_empty() || name == "." || name == ".." || name.contains('/') || name.contains('\0') || (cfg!(windows) && !windows_name_ok(name)) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "사용할 수 없는 이름입니다"));
    }
    Ok(())
}

/// Windows: no separators, stream or wildcard characters, no reserved
/// device names, no trailing dot or space (Win32 would drop it silently).
fn windows_name_ok(name: &str) -> bool {
    if name.chars().any(|c| c < ' ' || "\\:*?\"<>|".contains(c)) || name.ends_with(['.', ' ']) {
        return false;
    }
    let stem = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit());
    !reserved
}

/// Undo the last operation, with the same safety rules: nothing that took
/// the original place in the meantime is replaced, and an item is only acted
/// on if it is still the same file (identity check).
///
/// Returns the report and, if some items could not be undone, a record of
/// just those items so the user can try again.
pub fn undo(record: &Undo, trash: &dyn Trash) -> (Report, Option<Undo>) {
    let mut report = Report::default();
    let residual = match record {
        Undo::Moved(items) => {
            let mut left = Vec::new();
            for (orig, now, id) in items {
                if id_at(now) != Some(*id) {
                    report.skipped.push((now.clone(), SkipReason::Changed));
                    continue;
                }
                match mpp_sys::rename_excl(now, orig) {
                    Ok(()) => report.done.push((now.clone(), orig.clone())),
                    Err(e) => {
                        if e.kind() == io::ErrorKind::AlreadyExists {
                            report.skipped.push((now.clone(), SkipReason::NameTaken));
                        } else {
                            report.failed.push((now.clone(), e.to_string()));
                        }
                        left.push((orig.clone(), now.clone(), *id));
                    }
                }
            }
            (!left.is_empty()).then_some(Undo::Moved(left))
        }
        Undo::Trashed(items) => {
            let mut left = Vec::new();
            for (orig, in_trash, id) in items {
                if id_at(in_trash) != Some(*id) {
                    report.skipped.push((in_trash.clone(), SkipReason::Changed));
                    continue;
                }
                match mpp_sys::rename_excl(in_trash, orig) {
                    Ok(()) => {
                        mpp_sys::trash_restored(in_trash);
                        report.done.push((in_trash.clone(), orig.clone()));
                    }
                    Err(e) => {
                        if e.kind() == io::ErrorKind::AlreadyExists {
                            report.skipped.push((in_trash.clone(), SkipReason::NameTaken));
                        } else {
                            report.failed.push((in_trash.clone(), e.to_string()));
                        }
                        left.push((orig.clone(), in_trash.clone(), *id));
                    }
                }
            }
            (!left.is_empty()).then_some(Undo::Trashed(left))
        }
        Undo::Copied(copies) => {
            let mut left = Vec::new();
            for (c, id) in copies {
                if id_at(c) != Some(*id) {
                    report.skipped.push((c.clone(), SkipReason::Changed));
                    continue;
                }
                match trash.trash(c) {
                    Ok(at) => report.done.push((c.clone(), at.unwrap_or_else(|| c.clone()))),
                    Err(e) => {
                        report.failed.push((c.clone(), e.to_string()));
                        left.push((c.clone(), *id));
                    }
                }
            }
            (!left.is_empty()).then_some(Undo::Copied(left))
        }
        Undo::Modes(items) => {
            let mut left = Vec::new();
            // Last changed first: a folder closed after its contents opens first.
            for (p, old, id) in items.iter().rev() {
                if id_at(p) != Some(*id) {
                    report.skipped.push((p.clone(), SkipReason::Changed));
                    continue;
                }
                match crate::perms::set_mode(p, *old) {
                    Ok(()) => report.done.push((p.clone(), p.clone())),
                    Err(e) => {
                        report.failed.push((p.clone(), e.to_string()));
                        left.push((p.clone(), *old, *id));
                    }
                }
            }
            left.reverse();
            (!left.is_empty()).then_some(Undo::Modes(left))
        }
        Undo::CreatedFolder(dir, id) => {
            let empty = fs::read_dir(dir).map(|mut it| it.next().is_none()).unwrap_or(false);
            if id_at(dir) != Some(*id) || !empty {
                report.skipped.push((dir.clone(), SkipReason::Changed));
                Some(record.clone())
            } else {
                match trash.trash(dir) {
                    Ok(at) => {
                        report.done.push((dir.clone(), at.unwrap_or_else(|| dir.clone())));
                        None
                    }
                    Err(e) => {
                        report.failed.push((dir.clone(), e.to_string()));
                        Some(record.clone())
                    }
                }
            }
        }
    };
    (report, residual)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::listing::read_dir;
    use std::cell::RefCell;

    /// A fake Trash: moves items into a folder inside the temp dir.
    struct FakeTrash {
        dir: PathBuf,
        n: RefCell<u32>,
    }
    impl Trash for FakeTrash {
        fn trash(&self, path: &Path) -> io::Result<Option<PathBuf>> {
            *self.n.borrow_mut() += 1;
            let to = self.dir.join(format!("{}-{}", self.n.borrow(), path.file_name().unwrap().to_string_lossy()));
            mpp_sys::rename_excl(path, &to)?;
            Ok(Some(to))
        }
    }

    struct Fx {
        _tmp: tempfile::TempDir,
        src: PathBuf,
        dst: PathBuf,
        trash: FakeTrash,
    }

    fn fx() -> Fx {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("다운로드");
        let dst = tmp.path().join("12월 장애");
        let tr = tmp.path().join("trash");
        for d in [&src, &dst, &tr] {
            fs::create_dir(d).unwrap();
        }
        fs::write(src.join("결제-api.log"), "api").unwrap();
        fs::write(src.join("결제-db.log"), "db").unwrap();
        fs::create_dir(src.join("folder")).unwrap();
        fs::write(src.join("folder/inner.txt"), "inner").unwrap();
        Fx { src, dst, trash: FakeTrash { dir: tr, n: RefCell::new(0) }, _tmp: tmp }
    }

    fn entries(dir: &Path, names: &[&str]) -> Vec<Entry> {
        let mut v: Vec<Entry> = read_dir(dir).unwrap().into_iter().filter(|e| names.contains(&e.name.as_str())).collect();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        v
    }

    fn refs(v: &[Entry]) -> Vec<&Entry> {
        v.iter().collect()
    }

    fn no_cancel() -> AtomicBool {
        AtomicBool::new(false)
    }

    fn no_temps(dir: &Path) -> bool {
        fs::read_dir(dir).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with(TEMP_PREFIX))
    }

    #[test]
    fn copy_files_and_folder() {
        let f = fx();
        let e = entries(&f.src, &["결제-api.log", "folder"]);
        let p = plan(OpKind::Copy, &refs(&e), &f.dst).unwrap();
        let r = execute(&p, Conflict::Skip, &no_cancel());
        assert_eq!(r.done.len(), 2, "{r:?}");
        assert_eq!(fs::read_to_string(f.dst.join("결제-api.log")).unwrap(), "api");
        assert_eq!(fs::read_to_string(f.dst.join("folder/inner.txt")).unwrap(), "inner");
        assert!(f.src.join("결제-api.log").exists());
        assert!(no_temps(&f.dst));
    }

    #[test]
    fn conflict_skip_keeps_existing_file() {
        let f = fx();
        fs::write(f.dst.join("결제-api.log"), "existing").unwrap();
        let e = entries(&f.src, &["결제-api.log"]);
        let p = plan(OpKind::Copy, &refs(&e), &f.dst).unwrap();
        let r = execute(&p, Conflict::Skip, &no_cancel());
        assert_eq!(r.skipped, vec![(f.src.join("결제-api.log"), SkipReason::NameTaken)]);
        assert_eq!(fs::read_to_string(f.dst.join("결제-api.log")).unwrap(), "existing");
        assert!(no_temps(&f.dst));
        assert_eq!(r.summary("복사"), "1개 중 0개 복사 완료 / 1개 이름 중복");
    }

    #[test]
    fn conflict_keep_both_numbers_before_extension() {
        let f = fx();
        fs::write(f.dst.join("결제-api.log"), "existing").unwrap();
        fs::write(f.dst.join("결제-api 2.log"), "existing2").unwrap();
        let e = entries(&f.src, &["결제-api.log"]);
        let p = plan(OpKind::Move, &refs(&e), &f.dst).unwrap();
        let r = execute(&p, Conflict::KeepBoth, &no_cancel());
        assert_eq!(r.done[0].1, f.dst.join("결제-api 3.log"));
        assert_eq!(fs::read_to_string(f.dst.join("결제-api.log")).unwrap(), "existing");
    }

    #[test]
    fn move_then_undo() {
        let f = fx();
        let e = entries(&f.src, &["결제-api.log", "결제-db.log"]);
        let p = plan(OpKind::Move, &refs(&e), &f.dst).unwrap();
        let r = execute(&p, Conflict::Skip, &no_cancel());
        assert_eq!(r.done.len(), 2);
        assert!(!f.src.join("결제-api.log").exists());
        let (u, _) = undo(r.undo.as_ref().unwrap(), &f.trash);
        assert_eq!(u.done.len(), 2);
        assert!(f.src.join("결제-api.log").exists());
        assert!(!f.dst.join("결제-api.log").exists());
    }

    #[test]
    fn undo_move_skips_if_original_place_taken() {
        let f = fx();
        let e = entries(&f.src, &["결제-api.log"]);
        let r = execute(&plan(OpKind::Move, &refs(&e), &f.dst).unwrap(), Conflict::Skip, &no_cancel());
        fs::write(f.src.join("결제-api.log"), "new one").unwrap();
        let (u, _) = undo(r.undo.as_ref().unwrap(), &f.trash);
        assert_eq!(u.skipped.len(), 1);
        assert_eq!(fs::read_to_string(f.src.join("결제-api.log")).unwrap(), "new one");
        assert!(f.dst.join("결제-api.log").exists());
    }

    #[test]
    fn same_folder_and_into_itself_are_blocked() {
        let f = fx();
        let e = entries(&f.src, &["결제-api.log"]);
        assert_eq!(plan(OpKind::Move, &refs(&e), &f.src).unwrap_err(), PlanError::SameFolder);
        let folder = entries(&f.src, &["folder"]);
        let inner = f.src.join("folder");
        let sub = inner.join("sub");
        fs::create_dir(&sub).unwrap();
        assert_eq!(plan(OpKind::Copy, &refs(&folder), &sub).unwrap_err(), PlanError::IntoItself("folder".into()));
        assert_eq!(plan(OpKind::Move, &refs(&folder), &inner).unwrap_err(), PlanError::IntoItself("folder".into()));
        assert_eq!(plan(OpKind::Copy, &[], &f.dst).unwrap_err(), PlanError::Empty);
    }

    /// Replace a file with a different one of the same name, as an app's
    /// safe save does. The new file exists before the old one goes, so it
    /// cannot reuse the old inode number (ext4 and tmpfs reuse freed ones at
    /// once, which would make a delete-then-create look like the same file).
    fn replace_file(p: &std::path::Path, text: &str) {
        let tmp = p.with_extension("replacing");
        fs::write(&tmp, text).unwrap();
        fs::remove_file(p).unwrap();
        fs::rename(&tmp, p).unwrap();
    }

    #[test]
    fn swapped_file_is_skipped() {
        let f = fx();
        let e = entries(&f.src, &["결제-api.log"]);
        let p = plan(OpKind::Copy, &refs(&e), &f.dst).unwrap();
        // Another app replaces the file between plan and execute.
        replace_file(&f.src.join("결제-api.log"), "other");
        let r = execute(&p, Conflict::Skip, &no_cancel());
        assert_eq!(r.skipped, vec![(f.src.join("결제-api.log"), SkipReason::Changed)]);
        assert!(!f.dst.join("결제-api.log").exists());
    }

    #[test]
    fn cancel_before_start_touches_nothing() {
        let f = fx();
        let e = entries(&f.src, &["결제-api.log", "결제-db.log"]);
        let p = plan(OpKind::Move, &refs(&e), &f.dst).unwrap();
        let r = execute(&p, Conflict::Skip, &AtomicBool::new(true));
        assert_eq!(r.cancelled.len(), 2);
        assert!(r.undo.is_none());
        assert!(f.src.join("결제-api.log").exists());
    }

    #[test]
    fn copy_undo_trashes_copies_only() {
        let f = fx();
        let e = entries(&f.src, &["결제-api.log"]);
        let r = execute(&plan(OpKind::Copy, &refs(&e), &f.dst).unwrap(), Conflict::Skip, &no_cancel());
        let (u, _) = undo(r.undo.as_ref().unwrap(), &f.trash);
        assert_eq!(u.done.len(), 1);
        assert!(!f.dst.join("결제-api.log").exists());
        assert!(f.src.join("결제-api.log").exists());
    }

    #[test]
    fn trash_and_put_back() {
        let f = fx();
        let e = entries(&f.src, &["결제-db.log"]);
        let r = trash_items(&refs(&e), &f.trash);
        assert_eq!(r.done.len(), 1);
        assert!(!f.src.join("결제-db.log").exists());
        let _ = undo(r.undo.as_ref().unwrap(), &f.trash);
        assert_eq!(fs::read_to_string(f.src.join("결제-db.log")).unwrap(), "db");
    }

    #[test]
    fn rename_and_new_folder() {
        let f = fx();
        let e = entries(&f.src, &["결제-db.log"]);
        assert_eq!(rename(&e[0], "결제-api.log").unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert!(rename(&e[0], "a/b").is_err());
        let u = rename(&e[0], "결제-db-old.log").unwrap();
        assert!(f.src.join("결제-db-old.log").exists());
        let _ = undo(&u, &f.trash);
        assert!(f.src.join("결제-db.log").exists());

        let (dir, u) = new_folder(&f.dst, "새 폴더").unwrap();
        assert!(new_folder(&f.dst, "새 폴더").is_err());
        fs::write(dir.join("x"), "x").unwrap();
        assert_eq!(undo(&u, &f.trash).0.skipped.len(), 1, "non-empty folder is kept");
        fs::remove_file(dir.join("x")).unwrap();
        assert_eq!(undo(&u, &f.trash).0.done.len(), 1);
        assert!(!dir.exists());
    }

    #[test]
    fn existing_entry_with_temp_name_is_never_removed() {
        let f = fx();
        // Pretend a leftover with a colliding name exists: copy_to_temp must
        // fail without creating anything, and cleanup must not touch it.
        let leftover = f.dst.join(format!("{TEMP_PREFIX}collide"));
        fs::create_dir(&leftover).unwrap();
        fs::write(leftover.join("keep.txt"), "keep").unwrap();
        let err = copy_to_temp(&f.src.join("folder"), &leftover, &no_cancel()).unwrap_err();
        assert!(err.1.is_none(), "nothing was created by this call");
        assert_eq!(fs::read_to_string(leftover.join("keep.txt")).unwrap(), "keep");
        // Even with our prefix, a different identity is never removed.
        remove_own_temp(&leftover, FileId { dev: 0, ino: 0 });
        assert!(leftover.join("keep.txt").exists());
    }

    #[test]
    fn retargeted_destination_is_refused() {
        let f = fx();
        let e = entries(&f.src, &["결제-api.log"]);
        let p = plan(OpKind::Move, &refs(&e), &f.dst).unwrap();
        // Destination replaced by another folder after confirmation.
        let moved = f.dst.with_file_name("old-dst");
        fs::rename(&f.dst, &moved).unwrap();
        fs::create_dir(&f.dst).unwrap();
        let r = execute(&p, Conflict::Skip, &no_cancel());
        assert_eq!(r.skipped, vec![(f.src.join("결제-api.log"), SkipReason::DestChanged)]);
        assert!(f.src.join("결제-api.log").exists());
    }

    #[test]
    fn undo_copy_does_not_trash_an_unrelated_file() {
        let f = fx();
        let e = entries(&f.src, &["결제-api.log"]);
        let r = execute(&plan(OpKind::Copy, &refs(&e), &f.dst).unwrap(), Conflict::Skip, &no_cancel());
        // User deletes the copy; another file takes its name.
        replace_file(&f.dst.join("결제-api.log"), "unrelated");
        let (u, _) = undo(r.undo.as_ref().unwrap(), &f.trash);
        assert_eq!(u.skipped.len(), 1);
        assert_eq!(fs::read_to_string(f.dst.join("결제-api.log")).unwrap(), "unrelated");
    }

    #[test]
    fn rename_refuses_stale_entry() {
        let f = fx();
        let e = entries(&f.src, &["결제-db.log"]);
        replace_file(&f.src.join("결제-db.log"), "replaced");
        assert!(rename(&e[0], "x.log").is_err());
        assert!(f.src.join("결제-db.log").exists());
    }

    #[test]
    fn failed_undo_keeps_residual_for_retry() {
        let f = fx();
        let e = entries(&f.src, &["결제-api.log"]);
        let r = execute(&plan(OpKind::Move, &refs(&e), &f.dst).unwrap(), Conflict::Skip, &no_cancel());
        fs::write(f.src.join("결제-api.log"), "blocker").unwrap();
        let (u, residual) = undo(r.undo.as_ref().unwrap(), &f.trash);
        assert_eq!(u.skipped.len(), 1);
        fs::remove_file(f.src.join("결제-api.log")).unwrap();
        let (u2, rest) = undo(&residual.unwrap(), &f.trash);
        assert_eq!(u2.done.len(), 1);
        assert!(rest.is_none());
    }

    #[test]
    fn numbered_names() {
        assert_eq!(numbered_name("a.log", 2, false), "a 2.log");
        assert_eq!(numbered_name("archive.tar.gz", 2, false), "archive.tar 2.gz");
        assert_eq!(numbered_name(".env", 2, false), ".env 2");
        assert_eq!(numbered_name("dir.d", 3, true), "dir.d 3");
    }
}
