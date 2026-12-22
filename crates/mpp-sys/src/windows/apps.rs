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

//! Opening files through the Windows shell. mpp does not list or change
//! file associations on Windows: "Open With" shows the system's own
//! chooser.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use super::wide;

pub const PREVIEWER: &str = "default app";
pub const CAN_SET_DEFAULT: bool = false;
/// (ko, en, ja, zh)
pub const DEFAULT_SCOPE: (&str, &str, &str, &str) = ("Windows 전체", "all of Windows", "Windows 全体", "整个 Windows");

fn shell_execute(verb: &str, file: &Path, params: Option<&str>) -> bool {
    let v = wide(verb.as_ref());
    let f = wide(file.as_os_str());
    let p = params.map(|p| wide(p.as_ref()));
    // SAFETY: valid NUL-terminated strings that outlive the call.
    let h = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            v.as_ptr(),
            f.as_ptr(),
            p.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    h as usize > 32
}

pub fn is_text(path: &Path) -> bool {
    crate::text::is_text(path)
}

/// The extension in capitals ("LOG file").
pub fn type_description(path: &Path) -> Option<String> {
    path.extension().map(|e| format!("{} file", e.to_string_lossy().to_uppercase()))
}

pub fn default_app(_path: &Path) -> Option<PathBuf> {
    None
}

/// Empty: the Open With menu falls back to the system chooser.
pub fn apps_for(_path: &Path) -> Vec<PathBuf> {
    vec![]
}

pub fn app_name(app: &Path) -> String {
    app.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// A program by path, or one on PATH ("code", "notepad++").
pub fn find_app(name: &str) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.is_absolute() {
        return is_app(p).then(|| p.to_path_buf());
    }
    let exe = if p.extension().is_some() { name.to_string() } else { format!("{name}.exe") };
    std::env::var_os("PATH").and_then(|paths| std::env::split_paths(&paths).map(|d| d.join(&exe)).find(|c| c.is_file()))
}

pub fn is_app(path: &Path) -> bool {
    path.is_file() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
}

pub fn open_with(paths: &[PathBuf], app: &Path) -> io::Result<()> {
    Command::new(app).args(paths).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|_| ())
}

pub fn open_with_default_app(path: &Path) -> bool {
    shell_execute("open", path, None)
}

pub fn preview(path: &Path) -> io::Result<()> {
    if open_with_default_app(path) {
        Ok(())
    } else {
        Err(io::Error::other("no application is associated with this file"))
    }
}

pub fn edit_text_gui(path: &Path) -> io::Result<()> {
    Command::new("notepad.exe").arg(path).spawn().map(|_| ())
}

/// The system "Open with" dialog.
pub fn choose_app(path: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    Command::new("rundll32.exe").raw_arg("shell32.dll,OpenAs_RunDLL ").raw_arg(path.as_os_str()).spawn().map(|_| ())
}

pub fn set_default_app_for_type_of(_path: &Path, _app: &Path) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "use Windows Settings ▸ Default apps"))
}
