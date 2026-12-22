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

//! What macOS and Linux share: POSIX users, local time, inode identity,
//! `/bin/sh`.

pub mod shell;
mod time;
pub mod users;

use std::fs::Metadata;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

pub use time::local_time;

/// Identity of a file: (device, inode).
pub fn file_id(_path: &Path, meta: &Metadata) -> (u64, u64) {
    (meta.dev(), meta.ino())
}

pub fn file_meta(meta: &Metadata) -> crate::FileMeta {
    crate::FileMeta { mode: meta.mode(), uid: meta.uid(), gid: meta.gid() }
}

/// The volume a file is on (find does not cross volumes).
pub fn device(meta: &Metadata) -> u64 {
    meta.dev()
}
