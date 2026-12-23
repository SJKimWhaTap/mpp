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

//! Change permissions (chmod): `755`, `0644`, or symbolic like `u+x,go-w`,
//! `a=rX`. Links are left alone (chmod would change their target). Every
//! change is recorded so it can be undone.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use mpp_core::{Entry, EntryKind, FileId};

use crate::listing::file_id;
use crate::ops::{Report, Undo};

/// The permission bits a spec gives an item that has `old` (permission
/// bits only) and is a folder or not. `None` if the spec is not a mode.
pub fn parse_mode(spec: &str, old: u32, is_dir: bool) -> Option<u32> {
    let spec = spec.trim();
    if spec.is_empty() {
        return None;
    }
    if spec.len() <= 4 && spec.bytes().all(|b| (b'0'..=b'7').contains(&b)) {
        return u32::from_str_radix(spec, 8).ok();
    }
    let mut mode = old & 0o7777;
    for clause in spec.split(',') {
        let mut chars = clause.chars().peekable();
        let (mut u, mut g, mut o) = (false, false, false);
        while let Some(&c) = chars.peek() {
            match c {
                'u' => u = true,
                'g' => g = true,
                'o' => o = true,
                'a' => (u, g, o) = (true, true, true),
                _ => break,
            }
            chars.next();
        }
        if !(u || g || o) {
            (u, g, o) = (true, true, true);
        }
        let mut ops = 0;
        while let Some(op) = chars.next() {
            if !matches!(op, '+' | '-' | '=') {
                return None;
            }
            ops += 1;
            // `X`: execute only for folders and files already executable by someone.
            let exec = is_dir || old & 0o111 != 0;
            let mut bits = 0;
            while let Some(&c) = chars.peek() {
                let (r, w, x) = match c {
                    'r' => (true, false, false),
                    'w' => (false, true, false),
                    'x' => (false, false, true),
                    'X' => (false, false, exec),
                    's' => {
                        bits |= if u { 0o4000 } else { 0 } | if g { 0o2000 } else { 0 };
                        chars.next();
                        continue;
                    }
                    't' => {
                        bits |= if o { 0o1000 } else { 0 };
                        chars.next();
                        continue;
                    }
                    _ => break,
                };
                for (on, shift) in [(u, 6), (g, 3), (o, 0)] {
                    if on {
                        bits |= ((r as u32) << 2 | (w as u32) << 1 | x as u32) << shift;
                    }
                }
                chars.next();
            }
            match op {
                '+' => mode |= bits,
                '-' => mode &= !bits,
                _ => {
                    let who = if u { 0o4700 } else { 0 } | if g { 0o2070 } else { 0 } | if o { 0o1007 } else { 0 };
                    mode = (mode & !who) | bits;
                }
            }
            if matches!(chars.peek(), Some(c) if !matches!(c, '+' | '-' | '=')) {
                return None;
            }
        }
        if ops == 0 {
            return None;
        }
    }
    Some(mode)
}

/// Is `spec` a mode at all (checked before anything is changed)?
pub fn is_mode(spec: &str) -> bool {
    parse_mode(spec, 0, false).is_some()
}

/// Apply `spec` to each target; with `recursive`, also to everything inside
/// folders (links are not followed).
pub fn chmod(targets: &[&Entry], spec: &str, recursive: bool) -> Report {
    let mut report = Report::default();
    let mut undo = Vec::new();
    for e in targets {
        if e.kind == EntryKind::Symlink || is_link(&e.path) {
            report.failed.push((e.path.clone(), "a link: change the item it points to".into()));
            continue;
        }
        apply(&e.path, spec, recursive, &mut report, &mut undo);
    }
    if !undo.is_empty() {
        report.undo = Some(Undo::Modes(undo));
    }
    report
}

fn is_link(p: &Path) -> bool {
    fs::symlink_metadata(p).map(|m| m.file_type().is_symlink()).unwrap_or(false)
}

fn apply(path: &Path, spec: &str, recursive: bool, report: &mut Report, undo: &mut Vec<(PathBuf, u32, FileId)>) {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) => return report.failed.push((path.to_path_buf(), e.to_string())),
    };
    if meta.file_type().is_symlink() {
        return; // inside a folder: left alone
    }
    let is_dir = meta.is_dir();
    let old = mpp_sys::file_meta(&meta).mode & 0o7777;
    let Some(new) = parse_mode(spec, old, is_dir) else { return };
    // A folder's contents: listed before its own mode can take away reading,
    // changed before it can take away entering. A folder that cannot be read
    // yet is changed first.
    let mut children = None;
    if recursive && is_dir {
        children = fs::read_dir(path).ok().map(|rd| rd.filter_map(|d| d.ok().map(|d| d.path())).collect::<Vec<_>>());
    }
    let mut changed_self = false;
    if children.is_none() || new & 0o500 == 0o500 {
        change(path, &meta, old, new, report, undo);
        changed_self = true;
        if recursive && is_dir && children.is_none() {
            children = fs::read_dir(path).ok().map(|rd| rd.filter_map(|d| d.ok().map(|d| d.path())).collect());
        }
    }
    for c in children.unwrap_or_default() {
        apply(&c, spec, recursive, report, undo);
    }
    if !changed_self {
        change(path, &meta, old, new, report, undo);
    }
}

fn change(path: &Path, meta: &fs::Metadata, old: u32, new: u32, report: &mut Report, undo: &mut Vec<(PathBuf, u32, FileId)>) {
    if old == new {
        report.done.push((path.to_path_buf(), path.to_path_buf()));
        return;
    }
    match set_mode(path, new) {
        Ok(()) => {
            report.done.push((path.to_path_buf(), path.to_path_buf()));
            undo.push((path.to_path_buf(), old, file_id(path, meta)));
        }
        Err(e) => report.failed.push((path.to_path_buf(), e.to_string())),
    }
}

/// Set permission bits. Windows has only read-only: it follows the owner's
/// write bit.
pub(crate) fn set_mode(path: &Path, mode: u32) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode))
    }
    #[cfg(not(unix))]
    {
        let mut p = fs::metadata(path)?.permissions();
        p.set_readonly(mode & 0o200 == 0);
        fs::set_permissions(path, p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn octal_and_symbolic() {
        let p = |s, old, dir| parse_mode(s, old, dir);
        assert_eq!(p("755", 0o644, false), Some(0o755));
        assert_eq!(p("0644", 0o777, false), Some(0o644));
        assert_eq!(p("4755", 0, false), Some(0o4755));
        assert_eq!(p("u+x", 0o644, false), Some(0o744));
        assert_eq!(p("+x", 0o644, false), Some(0o755));
        assert_eq!(p("go-w", 0o666, false), Some(0o644));
        assert_eq!(p("a=r", 0o755, false), Some(0o444));
        assert_eq!(p("u=rw,go=r", 0o777, false), Some(0o644));
        assert_eq!(p("u+x-w", 0o644, false), Some(0o544));
        assert_eq!(p("a+X", 0o644, false), Some(0o644), "X: not for a plain file");
        assert_eq!(p("a+X", 0o644, true), Some(0o755), "X: yes for a folder");
        assert_eq!(p("a+X", 0o744, false), Some(0o755), "X: yes when someone may run it");
        assert_eq!(p("u+s", 0o755, false), Some(0o4755));
        assert_eq!(p("+t", 0o777, true), Some(0o1777));
        assert_eq!(p("o=", 0o777, false), Some(0o770));
        for bad in ["", "8", "75a", "12345", "u", "uq+x", "u+x!", "u+x,", "rw"] {
            assert_eq!(p(bad, 0o644, false), None, "{bad:?}");
        }
        assert!(is_mode("u+x") && !is_mode("hello"));
    }

    #[cfg(unix)]
    #[test]
    fn changes_recursively_skips_links_and_undoes() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("d");
        fs::create_dir(&d).unwrap();
        fs::write(d.join("a.sh"), "").unwrap();
        fs::write(t.path().join("f"), "").unwrap();
        std::os::unix::fs::symlink("f", t.path().join("link")).unwrap();
        for p in [&d.join("a.sh"), &t.path().join("f")] {
            fs::set_permissions(p, fs::Permissions::from_mode(0o644)).unwrap();
        }
        fs::set_permissions(&d, fs::Permissions::from_mode(0o755)).unwrap();
        let mode = |p: &Path| fs::symlink_metadata(p).unwrap().permissions().mode() & 0o7777;
        let es: Vec<Entry> = ["d", "f", "link"].iter().map(|n| crate::entry_for(&t.path().join(n)).unwrap()).collect();
        let refs: Vec<&Entry> = es.iter().collect();

        let r = chmod(&refs, "go-rx", true);
        assert_eq!((r.done.len(), r.failed.len()), (3, 1), "{r:?}");
        assert_eq!((mode(&d), mode(&d.join("a.sh")), mode(&t.path().join("f"))), (0o700, 0o600, 0o600));

        // A folder closed to everyone is still entered to change what is inside.
        let r2 = chmod(&refs[..1], "000", true);
        assert!(r2.failed.is_empty(), "{r2:?}");
        let r3 = chmod(&refs[..1], "u=rwx", true);
        assert!(r3.failed.is_empty(), "{r3:?}");
        assert_eq!((mode(&d), mode(&d.join("a.sh"))), (0o700, 0o700));
        let (u, _) = crate::undo(&r3.undo.unwrap(), &crate::SystemTrash);
        assert!(u.failed.is_empty(), "{u:?}");
        let _ = crate::undo(&r2.undo.unwrap(), &crate::SystemTrash);
        let _ = crate::undo(&r.undo.unwrap(), &crate::SystemTrash);
        assert_eq!((mode(&d), mode(&d.join("a.sh")), mode(&t.path().join("f"))), (0o755, 0o644, 0o644));
    }
}
