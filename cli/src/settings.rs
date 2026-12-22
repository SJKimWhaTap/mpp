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

//! User settings: UI language, the editor used by Space, how dates are
//! shown and which list columns are on.
//! Stored as `key=value` lines next to the session file.

use std::path::{Path, PathBuf};

use crate::i18n::Lang;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Editor {
    /// An application bundle, e.g. /Applications/Visual Studio Code.app.
    App(PathBuf),
    /// A terminal command, e.g. `nvim` or `less +G {}` (`{}` = the file).
    Command(String),
}

/// Optional list columns (the name is always shown first), and their order
/// left to right, which is also their priority when space is short.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Columns {
    pub size: bool,
    pub date: bool,
    pub mode: bool,
    pub owner: bool,
    pub group: bool,
    pub order: [&'static str; 5],
}

impl Default for Columns {
    fn default() -> Self {
        Columns { size: true, date: true, mode: true, owner: true, group: true, order: Columns::LS_ORDER }
    }
}

impl Columns {
    /// Every column, in the priority they get when the pane is narrow.
    pub const NAMES: [&'static str; 5] = ["size", "date", "mode", "owner", "group"];
    /// The default drawing order: as `ls -l` (mode, owner, group, size, date).
    pub const LS_ORDER: [&'static str; 5] = ["mode", "owner", "group", "size", "date"];

    pub fn get(&self, name: &str) -> bool {
        match name {
            "size" => self.size,
            "date" => self.date,
            "mode" => self.mode,
            "owner" => self.owner,
            "group" => self.group,
            _ => false,
        }
    }

    /// Swap two columns in the order.
    pub fn swap(&mut self, a: &str, b: &str) {
        let (Some(i), Some(j)) = (self.order.iter().position(|n| *n == a), self.order.iter().position(|n| *n == b)) else { return };
        self.order.swap(i, j);
    }

    /// An order from the settings file: known names once each, in that
    /// order, then any missing ones in the default order.
    fn parse_order(v: &str) -> [&'static str; 5] {
        let mut order: Vec<&'static str> = Vec::new();
        for w in v.split(',').map(str::trim) {
            if let Some(n) = Columns::NAMES.into_iter().find(|n| *n == w) {
                if !order.contains(&n) {
                    order.push(n);
                }
            }
        }
        for n in Columns::NAMES {
            if !order.contains(&n) {
                order.push(n);
            }
        }
        [order[0], order[1], order[2], order[3], order[4]]
    }

    pub fn toggle(&mut self, name: &str) {
        match name {
            "size" => self.size = !self.size,
            "date" => self.date = !self.date,
            "mode" => self.mode = !self.mode,
            "owner" => self.owner = !self.owner,
            "group" => self.group = !self.group,
            _ => {}
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    /// None: follow the system language.
    pub lang: Option<Lang>,
    pub editor: Option<Editor>,
    /// Show how long ago (`3d4h`) instead of the date and time.
    pub relative_dates: bool,
    pub columns: Columns,
}

pub fn path() -> Option<PathBuf> {
    crate::session::support_dir().map(|d| d.join("settings"))
}

impl Settings {
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            match k.trim() {
                "lang" => s.lang = Lang::from_code(v),
                "editor_app" if !v.trim().is_empty() => s.editor = Some(Editor::App(PathBuf::from(v.trim()))),
                "editor_cmd" if !v.trim().is_empty() => s.editor = Some(Editor::Command(v.trim().to_string())),
                "dates" => s.relative_dates = v.trim() == "relative",
                "columns" => {
                    let on: Vec<&str> = v.split(',').map(str::trim).collect();
                    s.columns = Columns { size: on.contains(&"size"), date: on.contains(&"date"), mode: on.contains(&"mode"), owner: on.contains(&"owner"), group: on.contains(&"group"), ..s.columns };
                }
                "column_order" => s.columns.order = Columns::parse_order(v),
                _ => {}
            }
        }
        s
    }

    pub fn render(&self) -> String {
        let mut out = String::new();
        if let Some(l) = self.lang {
            out += &format!("lang={}\n", l.code());
        }
        match &self.editor {
            Some(Editor::App(p)) => out += &format!("editor_app={}\n", p.display()),
            Some(Editor::Command(c)) => out += &format!("editor_cmd={c}\n"),
            None => {}
        }
        if self.relative_dates {
            out += "dates=relative\n";
        }
        let d = Columns::default();
        let c = self.columns;
        if (c.size, c.date, c.mode, c.owner, c.group) != (d.size, d.date, d.mode, d.owner, d.group) {
            let on: Vec<&str> = Columns::NAMES.into_iter().filter(|n| c.get(n)).collect();
            out += &format!("columns={}\n", on.join(","));
        }
        if c.order != d.order {
            out += &format!("column_order={}\n", c.order.join(","));
        }
        out
    }

    pub fn load() -> Settings {
        path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| Settings::parse(&t)).unwrap_or_default()
    }

    pub fn save(&self) {
        // Tests change settings through the UI; never touch the real file.
        if cfg!(test) {
            return;
        }
        if let Some(p) = path() {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(p, self.render());
        }
    }
}

/// The shell line that opens `file` with an editor command.
pub fn editor_command_line(cmd: &str, file: &Path) -> String {
    let q = mpp_sys::shell::quote(&file.to_string_lossy());
    if cmd.contains("{}") {
        cmd.replace("{}", &q)
    } else {
        format!("{cmd} {q}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let s = Settings { lang: Some(Lang::En), editor: Some(Editor::Command("nvim -R".into())), ..Default::default() };
        assert_eq!(Settings::parse(&s.render()), s);
        let a = Settings { lang: None, editor: Some(Editor::App("/Applications/BBEdit.app".into())), ..Default::default() };
        assert_eq!(Settings::parse(&a.render()), a);
        // Dates and columns; an old file without them keeps the defaults.
        let c = Settings { relative_dates: true, columns: Columns { size: true, date: false, mode: true, owner: false, ..Columns::default() }, ..Default::default() };
        assert_eq!(c.render(), "dates=relative\ncolumns=size,mode,group\n");
        assert_eq!(Settings::parse(&c.render()), c);
        assert_eq!(Settings::parse("lang=ko\n").columns, Columns::default());
        assert_eq!(Settings::parse("columns=\n").columns, Columns { size: false, date: false, mode: false, owner: false, group: false, ..Columns::default() });
        // Order: saved only when changed; unknown or repeated names are ignored.
        let mut o = Settings::default();
        o.columns.swap("size", "mode");
        assert_eq!(o.render(), "column_order=size,owner,group,mode,date\n");
        assert_eq!(Settings::parse(&o.render()), o);
        assert_eq!(Settings::parse("column_order=owner,owner,bogus\n").columns.order, ["owner", "size", "date", "mode", "group"]);
    }

    #[test]
    #[cfg(unix)]
    fn command_lines() {
        let f = Path::new("/tmp/it's a.log");
        assert_eq!(editor_command_line("nvim", f), "nvim '/tmp/it'\\''s a.log'");
        assert_eq!(editor_command_line("less +G {}", f), "less +G '/tmp/it'\\''s a.log'");
    }
}
