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

//! Trash through Foundation, and "open with default app" through `open(1)`.

use std::io;
use std::path::{Path, PathBuf};

use objc2::rc::Retained;
use objc2_foundation::{NSFileManager, NSString, NSURL};

fn file_url(path: &Path) -> io::Result<Retained<NSURL>> {
    // A lossy conversion could point at a different file: refuse instead.
    let s = path
        .to_str()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "UTF-8이 아닌 경로입니다"))?;
    Ok(NSURL::fileURLWithPath(&NSString::from_str(s)))
}

/// Move an item to the Trash. Returns where it ended up in the Trash, so the
/// move can be undone. Never deletes permanently.
pub fn trash(path: &Path) -> io::Result<Option<PathBuf>> {
    let url = file_url(path)?;
    let fm = NSFileManager::defaultManager();
    let mut result: Option<Retained<NSURL>> = None;
    fm.trashItemAtURL_resultingItemURL_error(&url, Some(&mut result))
        .map_err(|e| io::Error::other(e.localizedDescription().to_string()))?;
    let in_trash = result
        .and_then(|u| u.path())
        .map(|p| PathBuf::from(p.to_string()))
        .ok_or_else(|| io::Error::other("trash returned no location"))?;
    Ok(Some(in_trash))
}

/// Open a file with its default macOS application (an app bundle is
/// launched). Returns false if the system refused.
pub fn open_with_default_app(path: &Path) -> bool {
    std::process::Command::new("/usr/bin/open")
        .arg("--")
        .arg(path)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}
