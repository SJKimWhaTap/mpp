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

//! Is a file text? (used where the OS has no type database to ask)

use std::io::Read;
use std::path::Path;

/// First 8 KB has no NUL byte and is valid UTF-8 (a character cut at the
/// end of the sample is allowed).
pub(crate) fn looks_like_text(path: &Path) -> bool {
    // Only regular files: opening a FIFO or a device can block or act.
    if !std::fs::metadata(path).is_ok_and(|m| m.is_file()) {
        return false;
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NONBLOCK);
    }
    let Ok(mut f) = opts.open(path) else { return false };
    let mut buf = vec![0u8; 8192];
    let Ok(n) = f.read(&mut buf) else { return false };
    let buf = &buf[..n];
    if buf.contains(&0) {
        return false;
    }
    match std::str::from_utf8(buf) {
        Ok(_) => true,
        Err(e) => e.error_len().is_none() && n == 8192,
    }
}

/// Text detection by content only (Linux, Windows): folders are not text.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn is_text(path: &Path) -> bool {
    !path.is_dir() && looks_like_text(path)
}

#[cfg(test)]
mod tests {
    #[test]
    fn sniffing() {
        let d = tempfile::tempdir().unwrap();
        for (name, body, text) in [
            ("a.rs", &b"fn main() {}"[..], true),
            ("README", "한글 텍스트".as_bytes(), true),
            ("blob", b"\x00\x01\x02", false),
            ("latin1", b"caf\xe9", false),
        ] {
            let p = d.path().join(name);
            std::fs::write(&p, body).unwrap();
            assert_eq!(super::is_text(&p), text, "{name}");
        }
        assert!(!super::is_text(d.path()));
        #[cfg(unix)]
        {
            // A FIFO is never opened (opening it would block).
            let fifo = d.path().join("pipe");
            let c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
            // SAFETY: valid path.
            assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
            assert!(!super::is_text(&fifo));
        }
    }
}
