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

//! Text rules: Unicode normalization for comparison, Finder-like natural
//! ordering, and filter matching.
//!
//! macOS file names often arrive in NFD (decomposed Hangul jamo). Display keeps
//! the original bytes; only comparison and filtering normalize.

use std::cmp::Ordering;
use unicode_normalization::UnicodeNormalization;

/// NFC + lowercase, for comparisons only.
pub fn fold(s: &str) -> String {
    s.nfc().flat_map(char::to_lowercase).collect()
}

/// True if `name` contains `query`, ignoring case and NFC/NFD differences.
pub fn filter_matches(name: &str, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    fold(name).contains(&fold(query))
}

/// Natural ordering similar to `localizedStandardCompare`:
/// case-insensitive, normalization-insensitive, and digit runs compared by
/// numeric value (`file2` < `file10`).
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let fa = fold(a);
    let fb = fold(b);
    let mut ia = fa.chars().peekable();
    let mut ib = fb.chars().peekable();
    loop {
        match (ia.peek().copied(), ib.peek().copied()) {
            (None, None) => break,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ca), Some(cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let na = take_digits(&mut ia);
                let nb = take_digits(&mut ib);
                let ord = cmp_digit_runs(&na, &nb);
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(ca), Some(cb)) => {
                if ca != cb {
                    return ca.cmp(&cb);
                }
                ia.next();
                ib.next();
            }
        }
    }
    // Equal under folding: fall back to raw bytes for a total order.
    a.cmp(b)
}

fn take_digits(it: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut s = String::new();
    while let Some(&c) = it.peek() {
        if c.is_ascii_digit() {
            s.push(c);
            it.next();
        } else {
            break;
        }
    }
    s
}

fn cmp_digit_runs(a: &str, b: &str) -> Ordering {
    let ta = a.trim_start_matches('0');
    let tb = b.trim_start_matches('0');
    ta.len()
        .cmp(&tb.len())
        .then_with(|| ta.cmp(tb))
        // Fewer leading zeros first: "1" < "01".
        .then_with(|| a.len().cmp(&b.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order_numbers() {
        let mut v = vec!["file10", "file2", "File1", "file02"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["File1", "file2", "file02", "file10"]);
    }

    #[test]
    fn huge_digit_runs_do_not_overflow() {
        assert_eq!(
            natural_cmp("a99999999999999999999999", "a100000000000000000000000"),
            Ordering::Less
        );
    }

    #[test]
    fn hangul_nfd_matches_nfc() {
        let nfc = "결제";
        let nfd: String = nfc.nfd().collect();
        assert_ne!(nfc, nfd);
        assert!(filter_matches(&format!("{nfd}-api.log"), nfc));
        assert!(filter_matches("결제-api.log", &nfd));
        assert_eq!(fold(&nfd), fold(nfc));
    }

    #[test]
    fn filter_is_case_insensitive() {
        assert!(filter_matches("README.md", "readme"));
        assert!(!filter_matches("README.md", "log"));
        assert!(filter_matches("anything", ""));
    }
}
