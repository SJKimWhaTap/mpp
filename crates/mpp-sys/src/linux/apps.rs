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

//! File ↔ application associations through the freedesktop specs: MIME
//! types from `xdg-mime`, applications from `.desktop` files, defaults
//! from `mimeapps.list` (changed with `xdg-mime default`), opening with
//! `xdg-open`.
//!
//! An application is named by the path of its `.desktop` file.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Status-line name of what Space uses for non-text files.
pub const PREVIEWER: &str = "default app";

/// Setting the default app is possible from mpp (`xdg-mime default`).
pub const CAN_SET_DEFAULT: bool = true;

/// Scope shown when changing a default ("all of Linux" would be wrong:
/// mimeapps.list is per user).
/// (ko, en, ja, zh)
pub const DEFAULT_SCOPE: (&str, &str, &str, &str) = ("이 사용자 전체", "for this user", "このユーザー全体", "当前用户");

/// A desktop session is running (otherwise GUI apps cannot start, and
/// xdg-open would fall back to a terminal browser inside mpp's screen).
fn has_display() -> bool {
    std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some()
}

fn quiet(cmd: &mut Command) -> &mut Command {
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
}

pub fn is_text(path: &Path) -> bool {
    crate::text::is_text(path)
}

/// MIME type: `xdg-mime query filetype`, or a guess from the content.
fn mime_type(path: &Path) -> Option<String> {
    let out = Command::new("xdg-mime").args(["query", "filetype"]).arg(path).stderr(Stdio::null()).output().ok()?;
    let t = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() && t.contains('/') {
        return Some(t.split(';').next().unwrap_or(&t).to_string());
    }
    if path.is_dir() {
        Some("inode/directory".into())
    } else if crate::text::looks_like_text(path) {
        Some("text/plain".into())
    } else {
        None
    }
}

/// Short description of the file's type: its MIME type ("text/x-log").
pub fn type_description(path: &Path) -> Option<String> {
    mime_type(path)
}

fn data_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(h) = crate::linux::dirs::data_home() {
        v.push(h);
    }
    let sys = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    v.extend(sys.split(':').filter(|s| s.starts_with('/')).map(PathBuf::from));
    v.push(PathBuf::from("/var/lib/flatpak/exports/share"));
    if let Some(home) = crate::linux::dirs::home_dir() {
        v.push(home.join(".local/share/flatpak/exports/share"));
    }
    v
}

/// The `.desktop` file for a desktop id ("org.gnome.TextEditor.desktop").
fn desktop_file(id: &str) -> Option<PathBuf> {
    data_dirs().into_iter().map(|d| d.join("applications").join(id)).find(|p| p.is_file())
}

/// A parsed `[Desktop Entry]`.
#[derive(Debug, Default)]
struct Desktop {
    name: Option<String>,
    exec: Option<String>,
    mime: Vec<String>,
    hidden: bool,
    terminal: bool,
}

fn read_desktop(path: &Path) -> Option<Desktop> {
    let text = std::fs::read_to_string(path).ok()?;
    let lang = std::env::var("LANG").unwrap_or_default();
    let lang = lang.split(['.', '@']).next().unwrap_or("");
    let short = lang.split('_').next().unwrap_or("");
    let mut d = Desktop::default();
    let mut local_name: Option<(usize, String)> = None;
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let (k, v) = (k.trim(), v.trim());
        match k {
            "Name" => d.name = Some(v.to_string()),
            "Exec" => d.exec = Some(v.to_string()),
            "MimeType" => d.mime = v.split(';').filter(|s| !s.is_empty()).map(str::to_string).collect(),
            "NoDisplay" | "Hidden" => d.hidden |= v == "true",
            "Terminal" => d.terminal = v == "true",
            _ => {
                if let Some(l) = k.strip_prefix("Name[").and_then(|r| r.strip_suffix(']')) {
                    let rank = if !lang.is_empty() && l == lang { 2 } else if !short.is_empty() && l == short { 1 } else { 0 };
                    if rank > 0 && local_name.as_ref().is_none_or(|(r, _)| rank > *r) {
                        local_name = Some((rank, v.to_string()));
                    }
                }
            }
        }
    }
    if let Some((_, n)) = local_name {
        d.name = Some(n);
    }
    Some(d)
}

/// The application `xdg-open` uses for this file.
pub fn default_app(path: &Path) -> Option<PathBuf> {
    let mime = mime_type(path)?;
    let out = Command::new("xdg-mime").args(["query", "default", &mime]).stderr(Stdio::null()).output().ok()?;
    let id = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!id.is_empty()).then(|| desktop_file(&id)).flatten()
}

/// All graphical applications that declare they open this file's type
/// (terminal applications are left out: they would draw over mpp).
pub fn apps_for(path: &Path) -> Vec<PathBuf> {
    let Some(mime) = mime_type(path) else { return vec![] };
    let generic = format!("{}/*", mime.split('/').next().unwrap_or(""));
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for dir in data_dirs() {
        let Ok(rd) = std::fs::read_dir(dir.join("applications")) else { continue };
        let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "desktop")).collect();
        files.sort();
        for f in files {
            let id = f.file_name().unwrap_or_default().to_os_string();
            if !seen.insert(id) {
                continue; // an earlier data dir overrides this one
            }
            if let Some(d) = read_desktop(&f) {
                if !d.hidden && !d.terminal && d.exec.is_some() && d.mime.iter().any(|m| *m == mime || *m == generic) {
                    out.push(f);
                }
            }
        }
    }
    out.sort_by_key(|a| app_name(a).to_lowercase());
    out
}

/// Display name of an application ("Text Editor").
pub fn app_name(app: &Path) -> String {
    read_desktop(app)
        .and_then(|d| d.name)
        .unwrap_or_else(|| app.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default())
}

/// A program given by path, or a desktop id / application name
/// ("org.gnome.TextEditor", "gedit", "Visual Studio Code").
pub fn find_app(name: &str) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.is_absolute() {
        return is_app(p).then(|| p.to_path_buf());
    }
    let id = if name.ends_with(".desktop") { name.to_string() } else { format!("{name}.desktop") };
    if let Some(f) = desktop_file(&id) {
        return Some(f);
    }
    let want = name.to_lowercase();
    for dir in data_dirs() {
        let Ok(rd) = std::fs::read_dir(dir.join("applications")) else { continue };
        for f in rd.flatten().map(|e| e.path()) {
            if f.extension().is_some_and(|e| e == "desktop") && read_desktop(&f).is_some_and(|d| !d.terminal && d.name.is_some_and(|n| n.to_lowercase() == want)) {
                return Some(f);
            }
        }
    }
    None
}

/// A `.desktop` file, or an executable program.
pub fn is_app(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    if path.extension().is_some_and(|e| e == "desktop") {
        return path.is_file();
    }
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Split an Exec line into argv, expanding the file field codes
/// (Desktop Entry spec, "The Exec key").
fn exec_argv(exec: &str, files: &[PathBuf]) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = exec.chars().peekable();
    let mut any = false;
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            '\\' if quoted => {
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            c if c.is_whitespace() && !quoted => {
                if any || !cur.is_empty() {
                    words.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        words.push(cur);
    }
    let mut argv = Vec::new();
    let mut used = false;
    let paths: Vec<String> = files.iter().map(|f| f.to_string_lossy().into_owned()).collect();
    for w in words {
        match w.as_str() {
            "%f" | "%u" => {
                if let Some(p) = paths.first() {
                    argv.push(p.clone());
                }
                used = true;
            }
            "%F" | "%U" => {
                argv.extend(paths.iter().cloned());
                used = true;
            }
            "%i" | "%c" | "%k" => {}
            _ => {
                let mut s = String::new();
                let mut it = w.chars();
                while let Some(c) = it.next() {
                    if c == '%' {
                        match it.next() {
                            Some('%') => s.push('%'),
                            Some('f' | 'u') => {
                                s.push_str(paths.first().map(String::as_str).unwrap_or(""));
                                used = true;
                            }
                            _ => {}
                        }
                    } else {
                        s.push(c);
                    }
                }
                argv.push(s);
            }
        }
    }
    if !used {
        argv.extend(paths);
    }
    argv
}

fn spawn_detached(argv: &[String]) -> io::Result<()> {
    let (prog, args) = argv.split_first().ok_or_else(|| io::Error::other("empty command"))?;
    quiet(Command::new(prog).args(args)).spawn().map(|_| ())
}

/// Open files with a specific application.
pub fn open_with(paths: &[PathBuf], app: &Path) -> io::Result<()> {
    if app.extension().is_some_and(|e| e == "desktop") {
        let d = read_desktop(app).ok_or_else(|| io::Error::other(format!("cannot read {}", app.display())))?;
        let exec = d.exec.ok_or_else(|| io::Error::other("no Exec line"))?;
        // %f / %u take one file: start one instance per file (spec).
        let single = !exec.contains("%F") && !exec.contains("%U") && (exec.contains("%f") || exec.contains("%u"));
        if single && paths.len() > 1 {
            for p in paths {
                spawn_detached(&exec_argv(&exec, std::slice::from_ref(p)))?;
            }
            Ok(())
        } else {
            spawn_detached(&exec_argv(&exec, paths))
        }
    } else {
        quiet(Command::new(app).args(paths)).spawn().map(|_| ())
    }
}

/// Open with the default application (`xdg-open`). False without a
/// desktop session or when nothing could open it.
pub fn open_with_default_app(path: &Path) -> bool {
    if !has_display() {
        return false;
    }
    quiet(Command::new("xdg-open").arg(path)).spawn().is_ok()
}

/// Space on a non-text file: the default application.
pub fn preview(path: &Path) -> io::Result<()> {
    if open_with_default_app(path) {
        Ok(())
    } else {
        Err(io::Error::other("no desktop session (DISPLAY / WAYLAND_DISPLAY)"))
    }
}

/// Open a text file in a graphical editor (the default app for text).
pub fn edit_text_gui(path: &Path) -> io::Result<()> {
    preview(path)
}

/// Make `app` the default for this file's MIME type (this user only).
pub fn set_default_app_for_type_of(path: &Path, app: &Path) -> io::Result<()> {
    let mime = mime_type(path).ok_or_else(|| io::Error::other("unknown file type"))?;
    let id = app.file_name().ok_or_else(|| io::Error::other("not a .desktop file"))?;
    let st = Command::new("xdg-mime").args(["default"]).arg(id).arg(&mime).stdout(Stdio::null()).stderr(Stdio::null()).status()?;
    if st.success() {
        Ok(())
    } else {
        Err(io::Error::other("xdg-mime default failed"))
    }
}

/// The system's own "Open with" chooser: none that mpp can show here.
pub fn choose_app(_path: &Path) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "no system chooser"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_lines() {
        let f = vec![PathBuf::from("/tmp/a b.txt"), PathBuf::from("/tmp/c")];
        assert_eq!(exec_argv("gedit %U", &f), ["gedit", "/tmp/a b.txt", "/tmp/c"]);
        assert_eq!(exec_argv("code --new-window %f", &f), ["code", "--new-window", "/tmp/a b.txt"]);
        assert_eq!(exec_argv("\"/opt/My App/run\" --x %i", &f), ["/opt/My App/run", "--x", "/tmp/a b.txt", "/tmp/c"]);
        assert_eq!(exec_argv("app --file=%f 100%%", &f[..1]), ["app", "--file=/tmp/a b.txt", "100%"]);
    }

    #[test]
    fn desktop_files() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("ed.desktop");
        std::fs::write(
            &f,
            "[Desktop Entry]\nName=Editor\nName[ko]=편집기\nExec=ed %F\nMimeType=text/plain;text/x-log;\n[Desktop Action new]\nName=New\n",
        )
        .unwrap();
        let e = read_desktop(&f).unwrap();
        assert_eq!(e.exec.as_deref(), Some("ed %F"));
        assert_eq!(e.mime, ["text/plain", "text/x-log"]);
        assert!(matches!(e.name.as_deref(), Some("Editor") | Some("편집기")));
        assert!(is_app(&f));
    }
}
