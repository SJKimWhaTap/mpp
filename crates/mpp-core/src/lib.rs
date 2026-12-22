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

//! mpp core logic.
//!
//! Everything here is plain Rust with no UI and no `unsafe`, so the rules in
//! the design (cursor vs. checks, filter, sort, Esc order, key routing) can be
//! tested without a window.
#![forbid(unsafe_code)]

pub mod command;
pub mod entry;
pub mod pane;
pub mod text;

pub use command::{Command, CommandRouter, EscapeLayer, InputMode, Key, KeyCode, UiLayers};
pub use entry::{Entry, EntryKind, FileId};
pub use pane::{PaneState, SortKey, SortSpec};
