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

//! The built-in text viewer (Space on a text file when no editor is set):
//! read-only, syntax colored, with line numbers, wrap and search. Keys are
//! those of `less` and vim: ↑↓ j k, Space/PgDn f, PgUp b, g G, / n N, q.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;
use unicode_width::UnicodeWidthChar;

use crate::highlight::Highlighter;
use crate::i18n::tr;
use ratatui::crossterm::event::{KeyCode as TK, KeyEvent, KeyModifiers};

/// Read at most this much of a file.
const READ_LIMIT: u64 = 64 << 20;
/// Larger files, or files with longer lines, are shown without colors.
const HIGHLIGHT_LIMIT: usize = 1 << 20;
const HIGHLIGHT_LINE_LIMIT: usize = 10_000;
const TAB: usize = 4;

const MATCH: Style = Style::new().fg(Color::Black).bg(Color::Yellow);
const GUTTER: Style = Style::new().fg(Color::Indexed(240));
const CONTROL: Style = Style::new().fg(Color::Indexed(240));

pub enum Outcome {
    Stay,
    Close,
    /// Open the file in an editor; the viewer reloads it afterwards.
    Edit,
}

pub struct Viewer {
    pub path: PathBuf,
    lines: Vec<String>,
    /// Styled byte ranges of the lines colored so far (colored lazily, up
    /// to the last line drawn).
    styled: Vec<Vec<(usize, usize, Style)>>,
    hl: Option<Highlighter>,
    syntax: &'static str,
    truncated: bool,
    modified: Option<SystemTime>,
    /// First line shown (index into `lines`).
    top: usize,
    /// Columns scrolled right when not wrapping.
    left: usize,
    wrap: bool,
    numbers: bool,
    /// The search being typed after `/`.
    prompt: Option<String>,
    /// The last search (matches are highlighted).
    pattern: String,
    message: String,
    /// The line of the last match: n / N go on from it while it is on screen.
    found: Option<usize>,
    /// Text area size last frame (for paging).
    body: (usize, usize),
}

fn read(path: &Path) -> std::io::Result<(Vec<String>, bool, usize, Option<SystemTime>)> {
    let f = std::fs::File::open(path)?;
    let meta = f.metadata()?;
    let mut bytes = Vec::new();
    f.take(READ_LIMIT).read_to_end(&mut bytes)?;
    let truncated = meta.len() > READ_LIMIT;
    let size = bytes.len();
    let text = String::from_utf8_lossy(&bytes);
    let mut lines: Vec<String> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_string()).collect();
    if lines.len() > 1 && lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    Ok((lines, truncated, size, meta.modified().ok()))
}

impl Viewer {
    pub fn open(path: &Path) -> std::io::Result<Viewer> {
        let mut v = Viewer {
            path: path.to_path_buf(),
            lines: Vec::new(),
            styled: Vec::new(),
            hl: None,
            syntax: "",
            truncated: false,
            modified: None,
            top: 0,
            left: 0,
            wrap: true,
            numbers: true,
            prompt: None,
            pattern: String::new(),
            message: String::new(),
            found: None,
            body: (80, 24),
        };
        v.load()?;
        Ok(v)
    }

    fn load(&mut self) -> std::io::Result<()> {
        let (lines, truncated, size, modified) = read(&self.path)?;
        let colorable = size <= HIGHLIGHT_LIMIT && lines.iter().all(|l| l.len() <= HIGHLIGHT_LINE_LIMIT);
        self.hl = if colorable { Highlighter::for_file(&self.path, lines.first().map_or("", |l| l.as_str())) } else { None };
        self.syntax = self.hl.as_ref().map_or("", |h| h.name);
        self.lines = lines;
        self.styled.clear();
        self.truncated = truncated;
        self.modified = modified;
        self.top = self.top.min(self.lines.len().saturating_sub(1));
        Ok(())
    }

    /// Reload when the file changed (after `e`, or by another program).
    fn refresh(&mut self) {
        let now = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok();
        if now.is_some() && now != self.modified && self.load().is_err() {
            self.message = tr("파일을 다시 읽을 수 없습니다", "Cannot read the file again", "ファイルを再読み込みできません", "无法重新读取文件").into();
        }
    }

    fn color_up_to(&mut self, end: usize) {
        let end = end.min(self.lines.len());
        while self.styled.len() < end {
            let Some(hl) = self.hl.as_mut() else { return };
            match hl.line(&self.lines[self.styled.len()]) {
                Some(s) => self.styled.push(s),
                None => {
                    // The grammar gave up: plain text from here on.
                    self.hl = None;
                    return;
                }
            }
        }
    }

    /// One line as display cells: (char, style), tabs expanded, control
    /// characters shown as ·, search matches marked.
    fn cells(&self, i: usize) -> Vec<(char, Style)> {
        let line = &self.lines[i];
        let mut styles = vec![Style::new(); line.len()];
        if let Some(spans) = self.styled.get(i) {
            for &(s, e, st) in spans {
                for x in &mut styles[s..e] {
                    *x = st;
                }
            }
        }
        for (s, e) in find_all(line, &self.pattern) {
            for x in &mut styles[s..e] {
                *x = MATCH;
            }
        }
        let mut out = Vec::with_capacity(line.len());
        let mut col = 0;
        for (b, c) in line.char_indices() {
            let st = styles[b];
            if c == '\t' {
                let n = TAB - col % TAB;
                out.extend(std::iter::repeat_n((' ', st), n));
                col += n;
            } else if c.is_control() {
                out.push(('·', if st == MATCH { st } else { CONTROL }));
                col += 1;
            } else {
                out.push((c, st));
                col += c.width().unwrap_or(0);
            }
        }
        out
    }

    fn gutter_width(&self) -> usize {
        if self.numbers {
            self.lines.len().to_string().len() + 1
        } else {
            0
        }
    }

    /// Screen rows line `i` takes at text width `w`.
    fn rows(&self, i: usize, w: usize) -> usize {
        if !self.wrap || w == 0 {
            return 1;
        }
        let width: usize = self.cells(i).iter().map(|(c, _)| c.width().unwrap_or(0)).sum();
        width.div_ceil(w).max(1)
    }

    /// The last useful `top`: the end of the file fills the screen.
    fn max_top(&self) -> usize {
        let (w, h) = self.body;
        let mut used = 0;
        let mut i = self.lines.len();
        while i > 0 {
            let r = self.rows(i - 1, w);
            if used + r > h {
                break;
            }
            used += r;
            i -= 1;
        }
        i
    }

    fn scroll(&mut self, d: isize) {
        let t = (self.top as isize + d).max(0) as usize;
        self.top = t.min(self.max_top());
    }

    /// The first line below the screen (Space / PgDn goes there).
    fn page_down(&mut self) {
        let (w, h) = self.body;
        let mut used = 0;
        let mut i = self.top;
        while i < self.lines.len() {
            used += self.rows(i, w);
            if used > h {
                break;
            }
            i += 1;
        }
        self.top = i.max(self.top + 1).min(self.max_top());
    }

    fn page_up(&mut self) {
        let (w, h) = self.body;
        let mut used = 0;
        let mut i = self.top;
        while i > 0 {
            used += self.rows(i - 1, w);
            if used > h {
                break;
            }
            i -= 1;
        }
        self.top = i;
    }

    /// Next (or previous) line with a match, wrapping around the file.
    fn search(&mut self, forward: bool, include_top: bool) {
        self.message.clear();
        if self.pattern.is_empty() {
            return;
        }
        let n = self.lines.len();
        // From the top line (a new search), or just past the last match when
        // it is still on screen (n / N), else past the top line.
        let shown = self.top..self.top + self.body.1.max(1);
        let base = self.found.filter(|f| !include_top && shown.contains(f)).unwrap_or(self.top);
        let start = if include_top { base } else if forward { (base + 1) % n } else { (base + n - 1) % n };
        for k in 0..n {
            let i = if forward { (start + k) % n } else { (start + n - k) % n };
            if find_all(&self.lines[i], &self.pattern).next().is_some() {
                let wrapped = if include_top { i < base } else if forward { i <= base } else { i >= base };
                if wrapped {
                    self.message = tr("처음부터 다시 찾음", "Search wrapped", "先頭から再検索", "已从头重新搜索").into();
                }
                // Two lines of context above the match.
                self.top = i.saturating_sub(2).min(self.max_top());
                self.found = Some(i);
                return;
            }
        }
        self.message = crate::trf!("찾을 수 없음: {}", "Not found: {}", "見つかりません: {}", "未找到：{}", self.pattern);
    }

    pub fn key(&mut self, ev: KeyEvent) -> Outcome {
        if let Some(p) = self.prompt.as_mut() {
            match ev.code {
                TK::Enter => {
                    let p = self.prompt.take().unwrap_or_default();
                    if !p.is_empty() {
                        self.pattern = p;
                    }
                    self.search(true, true);
                }
                TK::Esc => self.prompt = None,
                TK::Backspace => {
                    if p.pop().is_none() {
                        self.prompt = None;
                    }
                }
                TK::Char(c) if !ev.modifiers.contains(KeyModifiers::CONTROL) => p.push(c),
                _ => {}
            }
            return Outcome::Stay;
        }
        let ctrl = ev.modifiers.contains(KeyModifiers::CONTROL);
        let page = self.body.1.max(1) as isize;
        self.message.clear();
        match ev.code {
            TK::Char('q') | TK::Esc | TK::F(3) => return Outcome::Close,
            TK::Char('c') if ctrl => return Outcome::Close,
            TK::Char('e') | TK::F(4) => return Outcome::Edit,
            TK::Down | TK::Enter | TK::Char('j') => self.scroll(1),
            TK::Up | TK::Char('k') | TK::Char('y') => self.scroll(-1),
            TK::Char('d') => self.scroll(page / 2),
            TK::Char('u') => self.scroll(-page / 2),
            TK::PageDown | TK::Char(' ') | TK::Char('f') => self.page_down(),
            TK::PageUp | TK::Char('b') => self.page_up(),
            TK::Home | TK::Char('g') | TK::Char('<') => self.top = 0,
            TK::End | TK::Char('G') | TK::Char('>') => self.top = self.max_top(),
            TK::Left if !self.wrap => self.left = self.left.saturating_sub(8),
            TK::Right if !self.wrap => self.left += 8,
            TK::Char('w') => {
                self.wrap = !self.wrap;
                self.left = 0;
                self.top = self.top.min(self.max_top());
            }
            TK::Char('#') | TK::Char('l') => self.numbers = !self.numbers,
            TK::Char('/') => self.prompt = Some(String::new()),
            TK::Char('n') => self.search(true, false),
            TK::Char('N') => self.search(false, false),
            _ => {}
        }
        Outcome::Stay
    }

    pub fn wheel(&mut self, down: bool) {
        self.scroll(if down { 3 } else { -3 });
    }

    pub fn draw(&mut self, f: &mut Frame, area: Rect) {
        self.refresh();
        if area.height < 3 {
            return;
        }
        let width = area.width as usize;
        let header = Rect { height: 1, ..area };
        let body = Rect { y: area.y + 1, height: area.height - 2, ..area };
        let footer = Rect { y: area.bottom() - 1, height: 1, ..area };
        let gw = self.gutter_width();
        let tw = width.saturating_sub(gw);
        self.body = (tw, body.height as usize);
        self.top = self.top.min(self.lines.len().saturating_sub(1));

        // Rows of the screen, colored as far as they reach.
        let h = body.height as usize;
        self.color_up_to(self.top + h);
        let mut rows: Vec<Line> = Vec::with_capacity(h);
        let mut i = self.top;
        while rows.len() < h && i < self.lines.len() {
            let cells = self.cells(i);
            let pieces = if self.wrap { wrap(&cells, tw) } else { vec![clip(&cells, self.left, tw)] };
            for (k, piece) in pieces.into_iter().enumerate() {
                if rows.len() == h {
                    break;
                }
                let mut spans = Vec::new();
                if gw > 0 {
                    let n = if k == 0 { format!("{:>w$} ", i + 1, w = gw - 1) } else { " ".repeat(gw) };
                    spans.push(Span::styled(n, GUTTER));
                }
                spans.extend(merge(&piece));
                rows.push(Line::from(spans));
            }
            i += 1;
        }
        while rows.len() < h {
            rows.push(Line::styled("~", GUTTER));
        }
        f.render_widget(Paragraph::new(rows), body);

        // Header: the path on the left; syntax, size and position on the right.
        let last = i.min(self.lines.len());
        let pct = if self.lines.is_empty() { 100 } else { last * 100 / self.lines.len() };
        let mut right = format!(" {}{}{} ", if self.syntax.is_empty() { "" } else { self.syntax }, if self.syntax.is_empty() { "" } else { " · " }, crate::trf!("{}줄 {}%", "{} lines {}%", "{}行 {}%", "{}行 {}%", self.lines.len(), pct));
        if self.truncated {
            right = format!(" {}{right}", tr("(64MB까지만)", "(first 64 MB)", "(先頭 64MB のみ)", "（仅前 64MB）"));
        }
        let rw = unicode_width::UnicodeWidthStr::width(right.as_str());
        let path = crate::tui::fit(&format!(" {}", self.path.display()), width.saturating_sub(rw));
        let hstyle = Style::new().fg(Color::White).bg(Color::Blue).add_modifier(Modifier::BOLD);
        f.render_widget(Paragraph::new(Line::from(vec![Span::styled(path, hstyle), Span::styled(right, hstyle.remove_modifier(Modifier::BOLD))])), header);

        // Footer: the search being typed, a message, or the keys.
        let line = if let Some(p) = &self.prompt {
            Line::from(vec![Span::styled("/", Style::new().fg(Color::Yellow)), Span::raw(p.clone()), Span::styled(" ", Style::new().bg(Color::Gray))])
        } else if !self.message.is_empty() {
            Line::styled(self.message.clone(), Style::new().fg(Color::Yellow))
        } else {
            let key = Style::new().fg(Color::Black).bg(Color::Cyan).add_modifier(Modifier::BOLD);
            let mut spans = Vec::new();
            for (k, l) in [
                ("q", tr("닫기", "Close", "閉じる", "关闭")),
                ("/", tr("찾기", "Search", "検索", "搜索")),
                ("n N", tr("다음/이전", "Next/Prev", "次/前", "下一个/上一个")),
                ("Spc b", tr("쪽", "Page", "ページ", "翻页")),
                ("g G", tr("처음/끝", "Top/End", "先頭/末尾", "开头/结尾")),
                ("w", tr("줄바꿈", "Wrap", "折り返し", "换行")),
                ("#", tr("줄 번호", "Numbers", "行番号", "行号")),
                ("e", tr("편집", "Edit", "編集", "编辑")),
            ] {
                spans.push(Span::styled(format!(" {k} "), key));
                spans.push(Span::raw(format!(" {l}  ")));
            }
            Line::from(spans)
        };
        f.render_widget(Paragraph::new(line), footer);
    }
}

/// Byte ranges of `pat` in `line`; case-insensitive unless `pat` has an
/// uppercase letter (vim's smartcase).
fn find_all<'a>(line: &'a str, pat: &'a str) -> Box<dyn Iterator<Item = (usize, usize)> + 'a> {
    if pat.is_empty() {
        return Box::new(std::iter::empty());
    }
    if pat.chars().any(char::is_uppercase) {
        return Box::new(line.match_indices(pat).map(|(i, m)| (i, i + m.len())));
    }
    let p: Vec<char> = pat.chars().collect();
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let mut out = Vec::new();
    let mut k = 0;
    while k + p.len() <= chars.len() {
        if p.iter().enumerate().all(|(j, pc)| chars[k + j].1.to_lowercase().eq(pc.to_lowercase())) {
            let s = chars[k].0;
            let e = chars.get(k + p.len()).map_or(line.len(), |c| c.0);
            out.push((s, e));
            k += p.len();
        } else {
            k += 1;
        }
    }
    Box::new(out.into_iter())
}

fn wrap(cells: &[(char, Style)], w: usize) -> Vec<Vec<(char, Style)>> {
    let mut out = vec![Vec::new()];
    let mut col = 0;
    for &(c, st) in cells {
        let cw = c.width().unwrap_or(0);
        if col + cw > w && col > 0 {
            out.push(Vec::new());
            col = 0;
        }
        out.last_mut().unwrap().push((c, st));
        col += cw;
    }
    out
}

fn clip(cells: &[(char, Style)], left: usize, w: usize) -> Vec<(char, Style)> {
    let mut out = Vec::new();
    let mut col = 0;
    for &(c, st) in cells {
        let cw = c.width().unwrap_or(0);
        if col >= left && col + cw <= left + w {
            out.push((c, st));
        }
        col += cw;
        if col >= left + w {
            break;
        }
    }
    out
}

fn merge(cells: &[(char, Style)]) -> Vec<Span<'static>> {
    let mut spans: Vec<Span> = Vec::new();
    let mut text = String::new();
    let mut cur = None;
    for &(c, st) in cells {
        if cur != Some(st) {
            if let Some(s) = cur {
                spans.push(Span::styled(std::mem::take(&mut text), s));
            }
            cur = Some(st);
        }
        text.push(c);
    }
    if let Some(s) = cur {
        spans.push(Span::styled(text, s));
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    fn screen(v: &mut Viewer, w: u16, h: u16) -> (Terminal<TestBackend>, String) {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| v.draw(f, f.area())).unwrap();
        let b = t.backend().buffer().clone();
        let mut s = String::new();
        for y in 0..h {
            for x in 0..w {
                s += b[(x, y)].symbol();
            }
            s += "\n";
        }
        (t, s)
    }

    fn press(v: &mut Viewer, c: TK) -> Outcome {
        v.key(KeyEvent::new(c, KeyModifiers::NONE))
    }

    #[test]
    fn shows_colors_numbers_and_scrolls() {
        crate::i18n::set_lang(crate::i18n::Lang::En);
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.book");
        let body: String = (1..=50).map(|i| format!("ACTION \"a{i}\" {{ log(\"x\"); }}\n")).collect();
        std::fs::write(&p, &body).unwrap();
        let mut v = Viewer::open(&p).unwrap();
        let (t, s) = screen(&mut v, 60, 12);
        assert!(s.lines().next().unwrap().contains("ActionBook"), "{s}");
        assert!(s.contains(" 1 ACTION \"a1\""), "{s}");
        // ACTION and "a1" in vim's VIRCA colors, the number gutter gray.
        let b = t.backend().buffer();
        assert_eq!(b[(3, 1)].fg, Color::Indexed(131));
        assert_eq!(b[(10, 1)].fg, Color::Indexed(107));
        assert_eq!(b[(1, 1)].fg, Color::Indexed(240));
        // Space pages down; G goes to the end, which fills the screen.
        press(&mut v, TK::Char(' '));
        let (_, s) = screen(&mut v, 60, 12);
        assert!(s.contains("11 ACTION \"a11\""), "{s}");
        press(&mut v, TK::Char('G'));
        let (_, s) = screen(&mut v, 60, 12);
        assert!(s.contains("50 ACTION \"a50\""), "{s}");
        assert!(s.contains("41 ACTION"), "{s}");
        press(&mut v, TK::Char('g'));
        let (_, s) = screen(&mut v, 60, 12);
        assert!(s.contains(" 1 ACTION"), "{s}");
        // # hides the numbers; q closes.
        press(&mut v, TK::Char('#'));
        let (_, s) = screen(&mut v, 60, 12);
        assert!(s.lines().nth(1).unwrap().starts_with("ACTION \"a1\""), "{s}");
        assert!(matches!(press(&mut v, TK::Char('q')), Outcome::Close));
        assert!(matches!(press(&mut v, TK::Char('e')), Outcome::Edit));
    }

    #[test]
    fn searches_wraps_and_reloads() {
        crate::i18n::set_lang(crate::i18n::Lang::En);
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("notes.txt");
        let body: String = (1..=40).map(|i| if i == 30 { "the Needle is here\n".to_string() } else { format!("line {i}\n") }).collect();
        std::fs::write(&p, &body).unwrap();
        let mut v = Viewer::open(&p).unwrap();
        screen(&mut v, 40, 10);
        press(&mut v, TK::Char('/'));
        for c in "needle".chars() {
            press(&mut v, TK::Char(c));
        }
        let (_, s) = screen(&mut v, 40, 10);
        assert!(s.lines().last().unwrap().starts_with("/needle"), "{s}");
        press(&mut v, TK::Enter);
        let (t, s) = screen(&mut v, 40, 10);
        let row = s.lines().position(|l| l.contains("the Needle")).unwrap_or_else(|| panic!("{s}"));
        // The match is marked (smartcase: "needle" finds "Needle").
        let x = s.lines().nth(row).unwrap().find("Needle").unwrap() as u16;
        assert_eq!(t.backend().buffer()[(x, row as u16)].bg, Color::Yellow);
        // n again wraps around to the same line.
        press(&mut v, TK::Char('n'));
        let (_, s) = screen(&mut v, 40, 10);
        assert!(s.contains("Search wrapped"), "{s}");
        // An uppercase pattern is case-sensitive.
        press(&mut v, TK::Char('/'));
        for c in "NEEDLE".chars() {
            press(&mut v, TK::Char(c));
        }
        press(&mut v, TK::Enter);
        let (_, s) = screen(&mut v, 40, 10);
        assert!(s.contains("Not found: NEEDLE"), "{s}");
        // Long lines wrap; w turns wrapping off and → scrolls sideways.
        std::fs::write(&p, format!("{}END\nshort\n", "x".repeat(70))).unwrap();
        // Same mtime granularity on some file systems: force a reload.
        v.modified = None;
        v.top = 0;
        let (_, s) = screen(&mut v, 40, 10);
        assert!(s.lines().nth(2).unwrap().contains("END"), "{s}");
        press(&mut v, TK::Char('w'));
        for _ in 0..5 {
            press(&mut v, TK::Right);
        }
        let (_, s) = screen(&mut v, 40, 10);
        assert!(s.lines().nth(1).unwrap().contains("END"), "{s}");
    }

    #[test]
    fn tabs_and_control_characters() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("t.txt");
        std::fs::write(&p, "a\tb\u{1}c\r\n").unwrap();
        let mut v = Viewer::open(&p).unwrap();
        v.numbers = false;
        let (_, s) = screen(&mut v, 20, 4);
        assert_eq!(s.lines().nth(1).unwrap().trim_end(), "a   b·c");
    }
}
