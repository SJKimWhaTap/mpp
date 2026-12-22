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

//! Running a command line in the terminal mpp runs in.

use std::process::Command;

/// `/bin/sh -c line`
pub fn command(line: &str) -> Command {
    let mut c = Command::new("/bin/sh");
    c.arg("-c").arg(line);
    c
}

/// Quote for /bin/sh: 'it'\''s'.
pub fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Single quotes keep everything literal for /bin/sh.
pub fn safe_path(_s: &str) -> bool {
    true
}

/// Command that shows a text file when no editor is set ("less -- 'file'").
pub fn pager_line(quoted_file: &str) -> Option<String> {
    Some(format!("less -- {quoted_file}"))
}

/// Editor to suggest when none is set.
pub fn default_editor() -> String {
    std::env::var("VISUAL").or_else(|_| std::env::var("EDITOR")).ok().filter(|e| !e.trim().is_empty()).unwrap_or_else(|| "vi".to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn quoting() {
        assert_eq!(super::quote("/tmp/it's a.log"), "'/tmp/it'\\''s a.log'");
    }
}
