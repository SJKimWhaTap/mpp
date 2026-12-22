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

//! File ↔ application associations through Launch Services (NSWorkspace).
//!
//! mpp shares macOS's associations: reading uses the system defaults and
//! changing a default changes it for the whole system (PRD 4장 열기와 보기).

use std::io;
use std::path::{Path, PathBuf};

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSDate, NSError, NSFileManager, NSRunLoop, NSString, NSURLContentTypeKey, NSURL};
use objc2_uniform_type_identifiers::{UTType, UTTypeText};

fn url(path: &Path) -> io::Result<Retained<NSURL>> {
    let s = path
        .to_str()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "UTF-8이 아닌 경로입니다"))?;
    Ok(NSURL::fileURLWithPath(&NSString::from_str(s)))
}

fn to_path(u: &NSURL) -> Option<PathBuf> {
    u.path().map(|p| PathBuf::from(p.to_string()))
}

fn content_type(path: &Path) -> Option<Retained<UTType>> {
    let u = url(path).ok()?;
    let mut value: Option<Retained<AnyObject>> = None;
    // SAFETY: the key is a valid NSURLResourceKey; value is an out-param.
    unsafe { u.getResourceValue_forKey_error(&mut value, NSURLContentTypeKey) }.ok()?;
    if let Some(t) = value.and_then(|v| v.downcast::<UTType>().ok()) {
        return Some(t);
    }
    let ext = path.extension()?.to_str()?;
    UTType::typeWithFilenameExtension(&NSString::from_str(ext))
}

/// True for text-like files (logs, source code, JSON, Markdown, ...): types
/// conforming to `public.text`. Files macOS has no declared type for
/// (`.rs`, `README`, `.env`, ...) are decided by looking at their content.
pub fn is_text(path: &Path) -> bool {
    if path.is_dir() {
        return false;
    }
    match content_type(path) {
        Some(t) if t.conformsToType(unsafe { UTTypeText }) => true,
        Some(t) if t.isDynamic() || t.identifier().to_string() == "public.data" => crate::text::looks_like_text(path),
        Some(_) => false,
        None => crate::text::looks_like_text(path),
    }
}

/// Short description of the file's type, e.g. "Log File".
pub fn type_description(path: &Path) -> Option<String> {
    content_type(path).and_then(|t| t.localizedDescription()).map(|s| s.to_string())
}

/// The application macOS opens this file with by default.
pub fn default_app(path: &Path) -> Option<PathBuf> {
    let u = url(path).ok()?;
    NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&u).and_then(|a| to_path(&a))
}

/// All applications macOS knows can open this file.
pub fn apps_for(path: &Path) -> Vec<PathBuf> {
    let Ok(u) = url(path) else { return vec![] };
    NSWorkspace::sharedWorkspace()
        .URLsForApplicationsToOpenURL(&u)
        .iter()
        .filter_map(|a| to_path(&a))
        .collect()
}

/// Display name of an application bundle ("Visual Studio Code").
pub fn app_name(app: &Path) -> String {
    let s = NSString::from_str(&app.to_string_lossy());
    NSFileManager::defaultManager().displayNameAtPath(&s).to_string().trim_end_matches(".app").to_string()
}

/// Open files with a specific application (`open -a`).
pub fn open_with(paths: &[PathBuf], app: &Path) -> io::Result<()> {
    let status = std::process::Command::new("/usr/bin/open")
        .arg("-a")
        .arg(app)
        .arg("--")
        .args(paths)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("open -a {} failed", app.display())))
    }
}

/// Open with the default application.
pub fn open_with_default_app(path: &Path) -> bool {
    super::workspace::open_with_default_app(path)
}

/// Status-line name of what Space uses for non-text files.
pub const PREVIEWER: &str = "Quick Look";

/// Scope shown when changing a default app.
/// (ko, en, ja, zh)
pub const DEFAULT_SCOPE: (&str, &str, &str, &str) = ("macOS 전체", "all of macOS", "macOS 全体", "整个 macOS");

/// Show a non-text file in Quick Look.
pub fn preview(path: &Path) -> io::Result<()> {
    std::process::Command::new("/usr/bin/qlmanage")
        .arg("-p")
        .arg(path)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
}

/// An application bundle by path, or by name in the usual Applications
/// folders ("Visual Studio Code", "BBEdit.app").
pub fn find_app(name: &str) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.is_absolute() {
        return is_app(p).then(|| p.to_path_buf());
    }
    let name = if name.ends_with(".app") { name.to_string() } else { format!("{name}.app") };
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    [PathBuf::from("/Applications"), PathBuf::from("/System/Applications"), home.join("Applications"), PathBuf::from("/Applications/Utilities")]
        .into_iter()
        .map(|d| d.join(&name))
        .find(|p| p.is_dir())
}

/// An application bundle.
pub fn is_app(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "app") && path.is_dir()
}

/// Open a text file in the system's GUI text editor (TextEdit).
pub fn edit_text_gui(path: &Path) -> io::Result<()> {
    std::process::Command::new("/usr/bin/open").arg("-t").arg(path).status().map(|_| ())
}

/// Setting the default app is possible from mpp.
pub const CAN_SET_DEFAULT: bool = true;

/// Make `app` the macOS default for files of the same type as `path`.
/// This changes the setting system-wide (Finder included). Waits (up to
/// five seconds) for Launch Services to confirm.
pub fn set_default_app_for_type_of(path: &Path, app: &Path) -> io::Result<()> {
    use std::sync::mpsc;
    let u = url(path)?;
    let a = url(app)?;
    let (tx, rx) = mpsc::channel::<Option<String>>();
    let done = block2::RcBlock::new(move |err: *mut NSError| {
        // SAFETY: Launch Services passes a valid NSError or null.
        let msg = unsafe { err.as_ref() }.map(|e| e.localizedDescription().to_string());
        let _ = tx.send(msg);
    });
    NSWorkspace::sharedWorkspace()
        .setDefaultApplicationAtURL_toOpenContentTypeOfFileAtURL_completionHandler(&a, &u, Some(&done));
    // The completion may be delivered through this thread's run loop.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        match rx.try_recv() {
            Ok(None) => return Ok(()),
            Ok(Some(msg)) => return Err(io::Error::other(msg)),
            Err(_) => {
                NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(0.05));
            }
        }
    }
    Err(io::Error::new(io::ErrorKind::TimedOut, "Launch Services did not answer"))
}

/// The system's own "Open with" chooser: none that mpp can show here.
pub fn choose_app(_path: &Path) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "no system chooser"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_detection() {
        let d = std::env::temp_dir().join(format!("mpp-apps-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for (name, text, body) in [
            ("a.log", true, &b"x"[..]),
            ("b.json", true, b"{}"),
            ("c.md", true, b"# x"),
            ("d.rs", true, b"fn main() {}"),
            ("README", true, "한글 텍스트".as_bytes()),
            ("blob.bin2", false, b"\x00\x01\x02"),
            ("e.png", false, b"x"),
            ("f.zip", false, b"x"),
        ] {
            let p = d.join(name);
            std::fs::write(&p, body).unwrap();
            assert_eq!(is_text(&p), text, "{name}");
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
}
