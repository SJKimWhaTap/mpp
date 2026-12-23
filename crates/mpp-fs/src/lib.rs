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

//! mpp file layer.
//!
//! - [`listing`]: read a directory into [`mpp_core::Entry`] values.
//! - [`ops`]: copy / move / trash / rename / new folder following the design rules
//!   safety rules (section 5), each returning an [`ops::Undo`] record.
#![forbid(unsafe_code)]

pub mod listing;
pub mod ops;
pub mod perms;

pub use listing::{file_id, entry_for, read_dir};
pub use perms::{chmod, is_mode, parse_mode};
pub use ops::{
    execute, new_folder, plan, rename, trash_items, undo, Conflict, OpKind, Plan, PlanError,
    Report, SkipReason, SystemTrash, Trash, Undo, TEMP_PREFIX,
};
