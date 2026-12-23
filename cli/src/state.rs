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

//! App controller in safe Rust.
//!
//! `State::command` changes state and returns [`Effect`]s. The AppKit layer
//! performs the effects (reload tables, show a dialog, open a file) after the
//! state borrow is released, because AppKit calls back into the data source
//! while reloading and while a modal dialog runs.

use std::path::{Path, PathBuf};

use mpp_core::{Command, Entry, EscapeLayer, PaneState, UiLayers};
use mpp_fs::{Conflict, OpKind, Plan, Report, Undo};

use crate::format;
use crate::i18n::{self, tr};
use crate::settings::{Editor, Settings};
use crate::trf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputKind {
    /// Live name filter; `prev` is restored on Esc.
    Filter { prev: String },
    /// Part of a name to find in all subfolders.
    Find,
    Path,
    Rename { path: PathBuf },
    NewFolder,
    /// Permissions for these items.
    Chmod { paths: Vec<PathBuf> },
    /// Terminal command for the view editor.
    EditorCommand,
    /// Application (name or path) for the view editor.
    EditorApp,
    /// One-pane mode: destination folder for a copy or move.
    Destination { kind: OpKind },
}

#[derive(Clone, Debug)]
pub struct PendingOp {
    pub plan: Plan,
    pub from: PathBuf,
    pub conflicts: usize,
}

#[derive(Clone, Debug)]
pub enum Effect {
    /// Something on screen changed (the terminal UI redraws everything).
    Redraw,
    /// Open the input line with this text; `select` is a byte range to select.
    ShowInput { text: String, select: (usize, usize) },
    HideInput,
    Confirm(PendingOp),
    ConfirmTrash(Vec<PathBuf>),
    Open(PathBuf),
    /// ⇧Return: pop up the list of applications for this file.
    OpenWith(PathBuf),
    /// Space: preferred editor for text files, otherwise Quick Look.
    View(PathBuf),
    /// Settings changed: save them (and redraw texts after a language change).
    SettingsChanged,
    Pasteboard(String),
    Alert(String, String),
    Help,
    /// Start finding `query` below `root`.
    Find { root: PathBuf, query: String, hidden: bool },
}

pub struct State {
    pub panes: [PaneState; 2],
    pub active: usize,
    pub one_pane: bool,
    /// With two panes: the active one gets two thirds of the width (2:1).
    pub wide: bool,
    pub input: Option<InputKind>,
    pub undo: Option<(Undo, String)>,
    pub message: String,
    pub settings: Settings,
    /// Last ⇧-click range per pane: (start, end). A ⇧-click while the cursor
    /// is still on `end` reuses `start`, so ⇧-clicking the same row again
    /// undoes the whole range.
    range: [Option<(usize, usize)>; 2],
    /// Last find text, offered again by the next find.
    pub last_find: String,
}

fn load_pane(p: &mut PaneState, dir: &Path, focus: Option<&str>) -> Result<(), String> {
    match mpp_fs::read_dir(dir) {
        Ok(entries) => {
            p.load(dir.to_path_buf(), entries, focus);
            Ok(())
        }
        Err(e) => Err(format!("{}: {e}", dir.display())),
    }
}

pub fn display_name(path: &Path) -> String {
    if let Some(home) = mpp_sys::dirs::home_dir() {
        if path == home {
            return "~".into();
        }
    }
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

impl State {
    pub fn new(left: PathBuf, right: PathBuf) -> Self {
        let mut s = State {
            panes: [PaneState::new(left.clone()), PaneState::new(right.clone())],
            active: 0,
            one_pane: false,
            wide: false,
            input: None,
            undo: None,
            message: String::new(),
            settings: Settings::default(),
            range: [None, None],
            last_find: String::new(),
        };
        for (i, dir) in [left, right].iter().enumerate() {
            if let Err(e) = load_pane(&mut s.panes[i], dir, None) {
                s.message = e;
            }
        }
        s
    }

    pub fn other(&self) -> usize {
        1 - self.active
    }

    pub fn pane(&self) -> &PaneState {
        &self.panes[self.active]
    }

    fn pane_mut(&mut self) -> &mut PaneState {
        &mut self.panes[self.active]
    }

    /// The pane layout as its key: '1' one pane, '2' halves, '3' 2:1.
    pub fn layout(&self) -> char {
        if self.one_pane {
            '1'
        } else if self.wide {
            '3'
        } else {
            '2'
        }
    }

    pub fn set_layout(&mut self, c: char) {
        self.one_pane = c == '1';
        self.wide = c == '3';
    }

    /// Open a location (CLI/URL): directory, optionally with a cursor file.
    pub fn open_location(&mut self, pane: usize, dir: &Path, cursor: Option<&str>) -> Vec<Effect> {
        match load_pane(&mut self.panes[pane], dir, cursor) {
            Ok(()) => self.message.clear(),
            Err(e) => self.message = e,
        }
        vec![Effect::Redraw]
    }

    /// Re-read both panes (after a file operation).
    pub fn reload_all(&mut self) -> Vec<Effect> {
        let mut fx = Vec::new();
        for pane in &mut self.panes {
            let dir = pane.dir().to_path_buf();
            let _ = load_pane(pane, &dir, None);
            fx.push(Effect::Redraw);
        }
        fx
    }

    pub fn layers(&self) -> UiLayers {
        UiLayers {
            dialog: false,
            preview: false,
            input: self.input.is_some(),
            filter: !self.pane().filter().is_empty(),
            checks: self.pane().checked_count() > 0,
        }
    }

    /// Status line: "3개 체크 · 42 MB · 필터 ‘결제’ — message"
    pub fn status(&self) -> String {
        let p = self.pane();
        let mut parts = Vec::new();
        if p.checked_count() > 0 {
            parts.push(trf!("{}개 체크 · {}", "{} checked · {}", "{} 件チェック · {}", "已勾选 {} 项 · {}", p.checked_count(), format::size(p.checked_size())));
        } else {
            let n = p.item_count();
            let plural = if n == 1 { "" } else { "s" };
            parts.push(trf!("{n}개 항목", "{n} item{plural}", "{n} 項目", "{n} 项"));
        }
        if !p.filter().is_empty() {
            parts.push(trf!("필터 ‘{}’", "filter ‘{}’", "フィルタ「{}」", "筛选“{}”", p.filter()));
        }
        if p.show_hidden() {
            parts.push(tr("숨김 파일 표시", "showing hidden files", "隠しファイル表示中", "显示隐藏文件").into());
        }
        let mut s = parts.join(" · ");
        if p.checked_count() > 0 && !self.one_pane {
            s += &format!(" → {}", display_name(self.panes[self.other()].dir()));
        }
        if !self.message.is_empty() {
            s += &format!("    {}", self.message);
        }
        s
    }

    /// Header above a pane: its folder, with the home folder shown as ~.
    /// The pane header: the folder's full path (click it to edit).
    pub fn pane_title(&self, pane: usize) -> String {
        self.panes[pane].dir().display().to_string()
    }

    /// Edit the active pane's path (shown in place of its header).
    pub fn start_path_edit(&mut self) -> Vec<Effect> {
        let text = self.pane().dir().display().to_string();
        self.input = Some(InputKind::Path);
        let n = text.len();
        vec![Effect::ShowInput { text, select: (0, n) }]
    }

    pub fn focus(&mut self, pane: usize) -> Vec<Effect> {
        if self.active == pane {
            return vec![];
        }
        self.active = pane;
        vec![Effect::Redraw]
    }

    pub fn set_cursor(&mut self, pane: usize, row: usize) {
        self.panes[pane].set_cursor(row);
    }

    // ----- mouse -------------------------------------------------------------

    /// Ctrl-click (toggle one row) or ⇧-click (check from the cursor to `row`).
    pub fn click_check(&mut self, pane: usize, row: usize, range: bool) -> Vec<Effect> {
        let mut fx = self.focus(pane);
        self.message.clear();
        let p = &mut self.panes[pane];
        if range {
            let from = match self.range[pane] {
                Some((start, end)) if end == p.cursor() => start,
                _ => p.cursor(),
            };
            p.check_range(from, row);
            self.range[pane] = Some((from, row));
        } else {
            p.toggle_check_at(row);
            self.range[pane] = None;
        }
        fx.push(Effect::Redraw);
        fx
    }

    /// Right-click on a row: a checked row keeps the checks (the menu acts on
    /// them); any other row becomes the single target like in Finder (the
    /// checks it drops can be restored with u (undo)).
    pub fn context_select(&mut self, pane: usize, row: Option<usize>) -> Vec<Effect> {
        let mut fx = self.focus(pane);
        if let Some(row) = row {
            let p = &mut self.panes[pane];
            if !p.is_checked(row) {
                let n = p.clear_checks();
                if n > 0 {
                    self.message = trf!("체크 {n}개 해제 · u로 복원", "{n} unchecked · u restores", "チェック {n} 件を解除 · u で復元", "已取消勾选 {n} 项 · u 恢复");
                }
                self.panes[pane].set_cursor(row);
            }
        }
        fx.push(Effect::Redraw);
        fx
    }

    /// Paths the current command would act on.
    pub fn target_paths(&self) -> Vec<PathBuf> {
        self.pane().targets().iter().map(|e| e.path.clone()).collect()
    }

    /// Files dropped on a pane (from the other pane or from Finder).
    pub fn plan_drop(&mut self, kind: OpKind, paths: &[PathBuf], dest: &Path) -> Vec<Effect> {
        let entries: Vec<Entry> = paths.iter().filter_map(|p| mpp_fs::entry_for(p).ok()).collect();
        let refs: Vec<&Entry> = entries.iter().collect();
        match mpp_fs::plan(kind, &refs, dest) {
            Ok(plan) => {
                let conflicts = plan.items.iter().filter(|it| dest.join(&it.name).exists()).count();
                let from = paths.first().and_then(|p| p.parent()).map(Path::to_path_buf).unwrap_or_default();
                vec![Effect::Confirm(PendingOp { plan, from, conflicts })]
            }
            Err(e) => {
                self.message = i18n::plan_error(&e);
                vec![Effect::Redraw]
            }
        }
    }

    // ----- settings ------------------------------------------------------------

    pub fn set_language(&mut self, lang: i18n::Lang) -> Vec<Effect> {
        i18n::set_lang(lang);
        self.settings.lang = Some(lang);
        vec![Effect::SettingsChanged, Effect::Redraw]
    }

    pub fn set_editor(&mut self, editor: Option<Editor>) -> Vec<Effect> {
        self.message = match &editor {
            Some(Editor::App(p)) => trf!("보기 편집기: {}", "View editor: {}", "表示エディタ: {}", "查看编辑器：{}", display_name(p)),
            Some(Editor::Command(c)) => trf!("보기 편집기: {c}", "View editor: {c}", "表示エディタ: {c}", "查看编辑器：{c}"),
            None => tr("보기 편집기 해제 · Space는 Quick Look", "View editor cleared · Space uses Quick Look", "表示エディタを解除 · Space は Quick Look", "已清除查看编辑器 · Space 使用 Quick Look").into(),
        };
        self.settings.editor = editor;
        vec![Effect::SettingsChanged, Effect::Redraw]
    }

    pub fn start_editor_app(&mut self) -> Vec<Effect> {
        self.input = Some(InputKind::EditorApp);
        let text = match &self.settings.editor {
            Some(Editor::App(p)) => p.display().to_string(),
            _ => String::new(),
        };
        let n = text.len();
        vec![Effect::ShowInput { text, select: (0, n) }]
    }

    pub fn start_editor_command(&mut self) -> Vec<Effect> {
        self.input = Some(InputKind::EditorCommand);
        let text = match &self.settings.editor {
            Some(Editor::Command(c)) => c.clone(),
            _ => std::env::var("VISUAL")
                .or_else(|_| std::env::var("EDITOR"))
                .unwrap_or_else(|_| if cfg!(windows) { "notepad" } else { "nvim" }.to_string()),
        };
        let n = text.len();
        vec![Effect::ShowInput { text, select: (0, n) }]
    }

    pub fn command(&mut self, cmd: Command) -> Vec<Effect> {
        use Command::*;
        self.message.clear();
        match cmd {
            CursorUp => self.pane_mut().move_cursor(-1),
            CursorDown => self.pane_mut().move_cursor(1),
            CursorUpFast => self.pane_mut().move_cursor(-mpp_core::command::FAST_STEP),
            CursorDownFast => self.pane_mut().move_cursor(mpp_core::command::FAST_STEP),
            PageUp => self.pane_mut().move_cursor(-20),
            PageDown => self.pane_mut().move_cursor(20),
            CursorHome => self.pane_mut().cursor_home(),
            CursorEnd => self.pane_mut().cursor_end(),
            Parent => return self.go_parent(),
            EnterDir => return self.enter_dir(false),
            Open => return self.enter_dir(true),
            SwitchPane => {
                if !self.one_pane {
                    let o = self.other();
                    let mut fx = self.focus(o);
                    fx.push(Effect::Redraw);
                    return fx;
                }
            }
            OnePane => {
                self.one_pane = true;
                return vec![Effect::Redraw];
            }
            TwoPanes => {
                self.one_pane = false;
                self.wide = false;
                return vec![Effect::Redraw];
            }
            WidePane => {
                self.one_pane = false;
                self.wide = true;
                return vec![Effect::Redraw];
            }
            ToggleCheck => self.pane_mut().toggle_check(),
            CheckAll => self.pane_mut().check_all_visible(),
            Escape => return self.escape(),
            OpenWith => {
                match self.pane().cursor_entry() {
                    Some(e) if !e.is_dir() => return vec![Effect::OpenWith(e.path.clone())],
                    _ => self.message = tr("다른 앱으로 열기는 파일에만 쓸 수 있습니다", "Open With works on files only", "「このアプリで開く」はファイルにのみ使えます", "“打开方式”仅适用于文件").into(),
                }
            }
            Preview => {
                if let Some(e) = self.pane().cursor_entry().filter(|e| !e.is_parent()) {
                    return vec![Effect::View(e.path.clone())];
                }
            }
            StartFilter => {
                let prev = self.pane().filter().to_string();
                self.input = Some(InputKind::Filter { prev: prev.clone() });
                let n = prev.len();
                return vec![Effect::ShowInput { text: prev, select: (0, n) }];
            }
            Find => {
                self.input = Some(InputKind::Find);
                let text = self.last_find.clone();
                let n = text.len();
                return vec![Effect::ShowInput { text, select: (0, n) }];
            }
            GoToPath => return self.start_path_edit(),
            Rename => {
                let targets = self.pane().targets();
                if targets.len() != 1 {
                    self.message = tr("이름 변경은 한 항목에만 할 수 있습니다", "Rename works on one item", "名前の変更は 1 項目のみです", "一次只能重命名一个项目").into();
                } else {
                    let e = targets[0];
                    let kind = InputKind::Rename { path: e.path.clone() };
                    let (text, stem) = (e.name.clone(), e.stem_len());
                    self.input = Some(kind.clone());
                    return vec![Effect::ShowInput { text, select: (0, stem) }];
                }
            }
            Chmod => {
                let targets = self.pane().targets();
                if targets.is_empty() {
                    return vec![];
                }
                // The current mode when all targets share it, as ls shows it in octal.
                let perm = |e: &mpp_core::Entry| e.mode & 0o7777;
                let first = perm(targets[0]);
                let text = if targets.iter().all(|e| perm(e) == first) { format!("{first:03o}") } else { String::new() };
                let paths = targets.iter().map(|e| e.path.clone()).collect();
                self.input = Some(InputKind::Chmod { paths });
                let n = text.len();
                return vec![Effect::ShowInput { text, select: (0, n) }];
            }
            NewFolder => {
                self.input = Some(InputKind::NewFolder);
                let text = tr("새 폴더", "untitled folder", "名称未設定フォルダ", "未命名文件夹").to_string();
                let n = text.len();
                return vec![Effect::ShowInput { text, select: (0, n) }];
            }
            Copy | Move => {
                let kind = if cmd == Copy { OpKind::Copy } else { OpKind::Move };
                if self.one_pane {
                    if self.pane().targets().is_empty() {
                        return vec![Effect::Redraw];
                    }
                    let kind_in = InputKind::Destination { kind };
                    self.input = Some(kind_in.clone());
                    let text = format!("{}/", self.pane().dir().display());
                    let n = text.len();
                    return vec![Effect::ShowInput { text, select: (n, n) }];
                }
                let dest = self.panes[self.other()].dir().to_path_buf();
                return self.plan_op(kind, &dest);
            }
            Trash => {
                let paths: Vec<PathBuf> = self.pane().targets().iter().map(|e| e.path.clone()).collect();
                if !paths.is_empty() {
                    return vec![Effect::ConfirmTrash(paths)];
                }
            }
            Undo => return self.undo(),
            ToggleHidden => {
                let show = !self.pane().show_hidden();
                let dropped = self.pane_mut().set_show_hidden(show);
                if dropped > 0 {
                    self.message = trf!("숨겨진 항목의 체크 {dropped}개 해제 · u로 복원", "{dropped} hidden items unchecked · u restores", "隠れた項目のチェック {dropped} 件を解除 · u で復元", "已取消 {dropped} 个隐藏项的勾选 · u 恢复");
                }
            }
            Refresh => {
                let dir = self.pane().dir().to_path_buf();
                if let Err(e) = load_pane(self.pane_mut(), &dir, None) {
                    self.message = e;
                }
            }
            CopyPath => {
                let s: Vec<String> = self.pane().targets().iter().map(|e| e.path.display().to_string()).collect();
                if !s.is_empty() {
                    self.message = trf!("경로 {}개 복사됨", "{} paths copied", "パス {} 件をコピーしました", "已复制 {} 个路径", s.len());
                    return vec![Effect::Pasteboard(s.join("\n")), Effect::Redraw];
                }
            }
            Help => return vec![Effect::Help],
        }
        vec![Effect::Redraw]
    }

    fn go_parent(&mut self) -> Vec<Effect> {
        let dir = self.pane().dir().to_path_buf();
        let Some(parent) = dir.parent() else { return vec![] };
        let name = dir.file_name().map(|n| n.to_string_lossy().into_owned());
        if let Err(e) = load_pane(self.pane_mut(), parent, name.as_deref()) {
            self.message = e;
        }
        vec![Effect::Redraw]
    }

    fn enter_dir(&mut self, open_files: bool) -> Vec<Effect> {
        let Some(e) = self.pane().cursor_entry().cloned() else { return vec![] };
        if e.is_parent() {
            return self.go_parent();
        }
        if e.is_dir() {
            if let Err(err) = load_pane(self.pane_mut(), &e.path, None) {
                self.message = err;
            }
            return vec![Effect::Redraw];
        }
        if open_files {
            return vec![Effect::Open(e.path)];
        }
        vec![]
    }

    fn escape(&mut self) -> Vec<Effect> {
        match self.layers().escape_target() {
            Some(EscapeLayer::Input) => return self.cancel_input(),
            Some(EscapeLayer::Filter) => self.pane_mut().clear_filter(),
            Some(EscapeLayer::Checks) => {
                let n = self.pane_mut().clear_checks();
                self.message = trf!("체크 {n}개 해제 · u로 복원", "{n} unchecked · u restores", "チェック {n} 件を解除 · u で復元", "已取消勾选 {n} 项 · u 恢复");
            }
            _ => {}
        }
        vec![Effect::Redraw]
    }

    pub fn plan_op(&mut self, kind: OpKind, dest: &Path) -> Vec<Effect> {
        let targets: Vec<&Entry> = self.pane().targets();
        match mpp_fs::plan(kind, &targets, dest) {
            Ok(plan) => {
                let conflicts = plan.items.iter().filter(|it| dest.join(&it.name).exists()).count();
                let from = self.pane().dir().to_path_buf();
                vec![Effect::Confirm(PendingOp { plan, from, conflicts })]
            }
            Err(e) => {
                self.message = i18n::plan_error(&e);
                vec![Effect::Redraw]
            }
        }
    }

    /// Run a confirmed copy/move (synchronously in this prototype).
    pub fn run_op(&mut self, op: &PendingOp, conflict: Conflict) -> Vec<Effect> {
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let report = mpp_fs::execute(&op.plan, conflict, &cancel);
        let verb = if op.plan.kind == OpKind::Copy { ("복사", "Copied", "コピー", "复制") } else { ("이동", "Moved", "移動", "移动") };
        self.finish(report, verb)
    }

    pub fn run_trash(&mut self) -> Vec<Effect> {
        let targets: Vec<Entry> = self.pane().targets().into_iter().cloned().collect();
        let refs: Vec<&Entry> = targets.iter().collect();
        let report = mpp_fs::trash_items(&refs, &mpp_fs::SystemTrash);
        self.finish(report, ("휴지통 이동", "Moved to Trash", "ゴミ箱へ移動", "移到回收站"))
    }

    fn finish(&mut self, report: Report, verb: i18n::Verb) -> Vec<Effect> {
        self.message = i18n::report_summary(&report, verb);
        if let Some(u) = report.undo.clone() {
            self.undo = Some((u, i18n::verb(verb).to_string()));
            self.message += tr(" · u 되돌리기", " · u to undo", " · u で元に戻す", " · u 撤销");
        }
        if !report.failed.is_empty() {
            let detail: Vec<String> = report.failed.iter().map(|(p, e)| format!("{}: {e}", display_name(p))).collect();
            let mut fx = self.reload_all();
            fx.push(Effect::Alert(self.message.clone(), detail.join("\n")));
            return fx;
        }
        // Checked items that were acted on are gone or done: clear checks.
        self.panes[self.active].clear_checks();
        self.reload_all()
    }

    fn undo(&mut self) -> Vec<Effect> {
        if let Some((record, verb)) = self.undo.take() {
            let (report, residual) = mpp_fs::undo(&record, &mpp_fs::SystemTrash);
            self.message = trf!("{verb} 되돌리기: {}", "Undo {verb}: {}", "{verb}を元に戻す: {}", "撤销{verb}：{}", i18n::report_summary(&report, ("복원", "Restored", "復元", "恢复")));
            if let Some(rest) = residual {
                self.undo = Some((rest, verb));
                self.message += tr(" · 남은 항목은 u로 다시 시도", " · u retries the rest", " · u で残りを再試行", " · u 重试其余项目");
            }
            return self.reload_all();
        }
        let n = self.pane_mut().restore_checks();
        self.message = if n > 0 { trf!("체크 {n}개 복원", "{n} checks restored", "チェック {n} 件を復元", "已恢复 {n} 项勾选") } else { tr("되돌릴 작업이 없습니다", "Nothing to undo", "元に戻す操作はありません", "没有可撤销的操作").into() };
        vec![Effect::Redraw]
    }

    // ----- text input ------------------------------------------------------

    /// Live update while typing (filter only).
    pub fn input_changed(&mut self, text: &str) -> Vec<Effect> {
        if let Some(InputKind::Filter { .. }) = self.input {
            let dropped = self.pane_mut().set_filter(text);
            self.message = if dropped > 0 { trf!("보이지 않는 항목의 체크 {dropped}개 해제 · u로 복원", "{dropped} filtered-out items unchecked · u restores", "見えない項目のチェック {dropped} 件を解除 · u で復元", "已取消 {dropped} 个不可见项的勾选 · u 恢复") } else { String::new() };
            return vec![Effect::Redraw];
        }
        vec![]
    }

    pub fn cancel_input(&mut self) -> Vec<Effect> {
        if let Some(InputKind::Filter { prev }) = self.input.take() {
            self.pane_mut().set_filter(&prev);
        }
        vec![Effect::HideInput, Effect::Redraw]
    }

    pub fn commit_input(&mut self, text: &str) -> Vec<Effect> {
        let Some(kind) = self.input.take() else { return vec![] };
        let mut fx = vec![Effect::HideInput];
        match kind {
            InputKind::Filter { .. } => {
                self.pane_mut().set_filter(text);
            }
            InputKind::Find => {
                let query = text.trim();
                if !query.is_empty() {
                    self.last_find = query.to_string();
                    fx.push(Effect::Find { root: self.pane().dir().to_path_buf(), query: query.to_string(), hidden: self.pane().show_hidden() });
                }
            }
            InputKind::Path => {
                let target = resolve_path(self.pane().dir(), text.trim());
                if !target.exists() {
                    self.message = trf!("경로가 없습니다: {}", "No such path: {}", "パスがありません: {}", "路径不存在：{}", target.display());
                } else if target.is_dir() {
                    if let Err(e) = load_pane(self.pane_mut(), &target, None) {
                        self.message = e;
                    }
                } else if let (Some(parent), Some(name)) = (target.parent(), target.file_name()) {
                    let name = name.to_string_lossy().into_owned();
                    if let Err(e) = load_pane(self.pane_mut(), parent, Some(&name)) {
                        self.message = e;
                    }
                }
            }
            InputKind::Rename { path } => {
                let entry = self.pane().visible_entries().find(|e| e.path == path).cloned();
                if let Some(e) = entry {
                    // The input line shows names composed (NFC); a name equal
                    // up to normalization is the same name, not a rename.
                    use unicode_normalization::UnicodeNormalization;
                    if text.nfc().ne(e.name.nfc()) {
                        match mpp_fs::rename(&e, text) {
                            Ok(u) => {
                                self.undo = Some((u, tr("이름 변경", "rename", "名前の変更", "重命名").into()));
                                self.message = tr("이름 변경 완료 · u 되돌리기", "Renamed · u to undo", "名前を変更しました · u で元に戻す", "已重命名 · u 撤销").into();
                                let dir = self.pane().dir().to_path_buf();
                                let _ = load_pane(self.pane_mut(), &dir, Some(text));
                            }
                            Err(err) => self.message = trf!("이름 변경 실패: {err}", "Rename failed: {err}", "名前を変更できません: {err}", "重命名失败：{err}"),
                        }
                    }
                }
            }
            InputKind::Chmod { paths } => {
                let t = text.trim();
                let (recursive, spec) = match t.strip_prefix("-R") {
                    Some(rest) => (true, rest.trim()),
                    None => match t.strip_suffix("-R") {
                        Some(rest) => (true, rest.trim()),
                        None => (false, t),
                    },
                };
                if spec.is_empty() {
                    // Nothing typed: nothing to do.
                } else if !mpp_fs::is_mode(spec) {
                    self.message = trf!("권한 형식이 아닙니다: {spec} (예: 755, u+x, go-w, a=rX)", "Not a mode: {spec} (e.g. 755, u+x, go-w, a=rX)", "権限の形式ではありません: {spec} (例: 755, u+x, go-w, a=rX)", "不是权限格式：{spec}（例如 755、u+x、go-w、a=rX）");
                } else {
                    let entries: Vec<mpp_core::Entry> = paths.iter().filter_map(|p| mpp_fs::entry_for(p).ok()).collect();
                    let refs: Vec<&mpp_core::Entry> = entries.iter().collect();
                    let mut report = mpp_fs::chmod(&refs, spec, recursive);
                    let n = report.done.len();
                    let items = if n == 1 { "item" } else { "items" };
                    self.message = if report.failed.is_empty() && report.skipped.is_empty() {
                        trf!("권한 변경: {n}개 ({spec})", "Permissions changed: {n} {items} ({spec})", "権限を変更: {n} 件 ({spec})", "已更改权限：{n} 项（{spec}）")
                    } else {
                        i18n::report_summary(&report, ("권한 변경", "Changed", "権限を変更", "更改权限"))
                    };
                    if let Some(u) = report.undo.take() {
                        self.undo = Some((u, tr("권한 변경", "permissions", "権限の変更", "更改权限").into()));
                        self.message += tr(" · u 되돌리기", " · u to undo", " · u で元に戻す", " · u 撤销");
                    }
                    if let Some((p, err)) = report.failed.first() {
                        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        self.message += &format!(" · {name}: {err}");
                    }
                    self.panes[self.active].clear_checks();
                    fx.extend(self.reload_all());
                }
            }
            InputKind::NewFolder => {
                let dir = self.pane().dir().to_path_buf();
                match mpp_fs::new_folder(&dir, text) {
                    Ok((_, u)) => {
                        self.undo = Some((u, tr("새 폴더", "new folder", "新規フォルダ", "新建文件夹").into()));
                        let _ = load_pane(self.pane_mut(), &dir, Some(text));
                    }
                    Err(err) => self.message = trf!("폴더를 만들 수 없습니다: {err}", "Cannot create folder: {err}", "フォルダを作成できません: {err}", "无法创建文件夹：{err}"),
                }
            }
            InputKind::EditorCommand => {
                let cmd = text.trim();
                let editor = (!cmd.is_empty()).then(|| Editor::Command(cmd.to_string()));
                fx.extend(self.set_editor(editor));
            }
            InputKind::EditorApp => match find_app(text) {
                Some(app) => fx.extend(self.set_editor(Some(Editor::App(app)))),
                None => self.message = trf!("앱을 찾을 수 없습니다: {}", "Application not found: {}", "アプリが見つかりません: {}", "找不到应用：{}", text.trim()),
            },
            InputKind::Destination { kind } => {
                let dest = resolve_path(self.pane().dir(), text);
                let planned = self.plan_op(kind, &dest);
                fx.extend(planned);
            }
        }
        fx.push(Effect::Redraw);
        fx
    }
}

/// An application by path or by name: an app bundle in the Applications
/// folders on macOS ("Visual Studio Code", "BBEdit.app"), a .desktop id or
/// name on Linux ("org.gnome.TextEditor"), a program on PATH on Windows.
pub fn find_app(text: &str) -> Option<PathBuf> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    if is_home_relative(t) || Path::new(t).is_absolute() {
        let direct = resolve_path(Path::new("/"), t);
        return mpp_sys::apps::is_app(&direct).then_some(direct);
    }
    mpp_sys::apps::find_app(t)
}

/// "~", "~/x" (and "~\x" on Windows).
fn is_home_relative(t: &str) -> bool {
    t == "~" || t.starts_with("~/") || (cfg!(windows) && t.starts_with("~\\"))
}

/// Absolute, ~/ and relative (to the pane's folder) paths.
pub fn resolve_path(base: &Path, text: &str) -> PathBuf {
    let t = text.trim();
    let p = if is_home_relative(t) {
        let home = mpp_sys::dirs::home_dir().unwrap_or_default();
        home.join(t.trim_start_matches('~').trim_start_matches(['/', '\\']))
    } else if Path::new(t).is_absolute() {
        PathBuf::from(t)
    } else {
        base.join(t)
    };
    // Normalize "." and ".." lexically.
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => {
                // Never above the root ("C:\\.." stays "C:\\").
                if matches!(out.components().next_back(), Some(std::path::Component::Normal(_))) {
                    out.pop();
                }
            }
            std::path::Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn setup() -> (tempfile::TempDir, State) {
        let t = tempfile::tempdir().unwrap();
        let l = t.path().join("다운로드");
        let r = t.path().join("12월 장애");
        fs::create_dir_all(l.join("이전 자료")).unwrap();
        fs::create_dir(&r).unwrap();
        for n in ["결제-api.log", "결제-db.log", "결제-trace.zip", "결제-메모.md"] {
            fs::write(l.join(n), n).unwrap();
        }
        let s = State::new(l, r);
        (t, s)
    }

    #[test]
    fn prd_first_three_minutes_flow() {
        crate::i18n::set_lang(crate::i18n::Lang::Ko);
        let (_t, mut s) = setup();
        // `/` 결제 Return
        s.command(Command::StartFilter);
        s.input_changed("결제");
        s.commit_input("결제");
        assert_eq!(s.pane().item_count(), 4);
        assert_eq!(s.pane().cursor_entry().unwrap().name, "결제-api.log");
        // M M M → cursor on 메모, three checked
        s.command(Command::ToggleCheck);
        s.command(Command::ToggleCheck);
        s.command(Command::ToggleCheck);
        assert_eq!(s.pane().cursor_entry().unwrap().name, "결제-메모.md");
        assert!(s.status().starts_with("3개 체크"));
        // V → confirm → move
        let fx = s.command(Command::Move);
        let Some(Effect::Confirm(op)) = fx.into_iter().next() else { panic!("expected confirm") };
        assert_eq!(op.plan.items.len(), 3);
        s.run_op(&op, Conflict::Skip);
        assert_eq!(s.panes[1].item_count(), 3);
        assert!(s.message.starts_with("3개 중 3개 이동 완료"), "{}", s.message);
        // u (undo) puts them back
        s.command(Command::Undo);
        assert_eq!(s.panes[1].item_count(), 0);
    }

    #[test]
    fn esc_filter_then_checks() {
        let (_t, mut s) = setup();
        s.command(Command::StartFilter);
        s.commit_input("log");
        s.command(Command::CheckAll);
        s.command(Command::Escape); // filter first
        assert_eq!(s.pane().filter(), "");
        assert_eq!(s.pane().checked_count(), 2);
        s.command(Command::Escape); // then checks
        assert_eq!(s.pane().checked_count(), 0);
        s.command(Command::Undo);
        assert_eq!(s.pane().checked_count(), 2);
    }

    #[test]
    fn cancel_filter_input_restores_previous() {
        let (_t, mut s) = setup();
        s.command(Command::StartFilter);
        s.input_changed("zip");
        assert_eq!(s.pane().item_count(), 1);
        s.cancel_input();
        assert_eq!(s.pane().item_count(), 5);
    }

    #[test]
    fn parent_focuses_previous_folder_and_rename() {
        let (_t, mut s) = setup();
        s.command(Command::CursorHome);
        s.command(Command::EnterDir); // into 이전 자료
        assert!(s.pane().dir().ends_with("이전 자료"));
        s.command(Command::Parent);
        assert_eq!(s.pane().cursor_entry().unwrap().name, "이전 자료");
        s.command(Command::CursorDown);
        s.command(Command::Rename);
        s.commit_input("renamed.log");
        assert_eq!(s.pane().cursor_entry().unwrap().name, "renamed.log");
    }

    #[test]
    fn mouse_checks_and_context_select() {
        let (_t, mut s) = setup();
        // rows: 이전 자료, 결제-api, 결제-db, 결제-trace, 결제-메모
        s.set_cursor(0, 1);
        s.click_check(0, 3, true); // ⇧-click
        assert_eq!(s.pane().checked_count(), 3);
        s.click_check(0, 3, true); // same ⇧-click again: the whole range is undone
        assert_eq!(s.pane().checked_count(), 0);
        s.click_check(0, 3, true);
        assert_eq!(s.pane().checked_count(), 3);
        s.click_check(0, 2, false); // Ctrl-click
        assert_eq!(s.pane().checked_count(), 2);
        // Right-click on a checked row keeps checks…
        s.context_select(0, Some(1));
        assert_eq!(s.target_paths().len(), 2);
        // …on an unchecked row targets only that row; u restores checks.
        s.context_select(0, Some(4));
        assert_eq!(s.target_paths(), vec![s.pane().dir().join("결제-메모.md")]);
        s.command(Command::Undo);
        assert_eq!(s.pane().checked_count(), 2);
    }

    #[test]
    fn drop_from_finder_plans_and_confirms() {
        let (t, mut s) = setup();
        let outside = t.path().join("밖.txt");
        fs::write(&outside, "x").unwrap();
        let dest = s.panes[1].dir().to_path_buf();
        let fx = s.plan_drop(OpKind::Copy, std::slice::from_ref(&outside), &dest);
        let Some(Effect::Confirm(op)) = fx.into_iter().next() else { panic!("expected confirm") };
        assert_eq!(op.plan.items.len(), 1);
        s.run_op(&op, Conflict::Skip);
        assert!(dest.join("밖.txt").exists() && outside.exists());
        // Dropping into the folder it already is in is refused.
        let fx = s.plan_drop(OpKind::Move, &[dest.join("밖.txt")], &dest);
        assert!(matches!(fx[0], Effect::Redraw));
    }

    #[test]
    fn space_views_and_editor_setting() {
        let (_t, mut s) = setup();
        s.set_cursor(0, 1);
        assert!(matches!(&s.command(Command::Preview)[0], Effect::View(p) if p.ends_with("결제-api.log")));
        s.start_editor_command();
        s.commit_input("less +G");
        assert_eq!(s.settings.editor, Some(Editor::Command("less +G".into())));
    }

    #[cfg(unix)]
    #[test]
    fn chmod_prefills_the_mode_and_undoes() {
        use std::os::unix::fs::PermissionsExt;
        let (_t, mut s) = setup();
        let dir = s.pane().dir().to_path_buf();
        let f = dir.join("run.sh");
        fs::write(&f, "").unwrap();
        fs::set_permissions(&f, fs::Permissions::from_mode(0o644)).unwrap();
        s.reload_all();
        let i = s.pane().visible_entries().position(|e| e.name == "run.sh").unwrap();
        s.pane_mut().set_cursor(i);
        let fx = s.command(Command::Chmod);
        assert!(fx.iter().any(|e| matches!(e, Effect::ShowInput { text, .. } if text == "644")), "{fx:?}");
        s.commit_input("u+x");
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&f), 0o744, "{}", s.message);
        assert!(s.message.contains("u+x"), "{}", s.message);
        // Not a mode: nothing changes.
        s.command(Command::Chmod);
        s.commit_input("hello");
        assert_eq!(mode(&f), 0o744);
        s.command(Command::Undo);
        assert_eq!(mode(&f), 0o644, "{}", s.message);
    }

    #[test]
    fn layouts_one_two_and_wide() {
        let (_t, mut s) = setup();
        assert_eq!(s.layout(), '2');
        s.command(Command::WidePane);
        assert!(!s.one_pane && s.wide && s.layout() == '3');
        s.command(Command::OnePane);
        assert_eq!(s.layout(), '1');
        // 1 then 3 comes back to 2:1; 2 always means even halves.
        s.command(Command::WidePane);
        assert_eq!(s.layout(), '3');
        s.command(Command::TwoPanes);
        assert!(!s.wide && s.layout() == '2');
        for c in ['1', '2', '3', 'x'] {
            s.set_layout(c);
            assert_eq!(s.layout(), if c == 'x' { '2' } else { c });
        }
    }

    #[test]
    fn one_pane_copy_asks_for_destination() {
        let (t, mut s) = setup();
        s.command(Command::OnePane);
        s.set_cursor(0, 1);
        let fx = s.command(Command::Copy);
        assert!(matches!(&fx[0], Effect::ShowInput { .. }));
        let fx = s.commit_input(&t.path().join("12월 장애").display().to_string());
        assert!(fx.iter().any(|e| matches!(e, Effect::Confirm(op) if op.plan.items.len() == 1)));
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn finds_system_apps_by_name() {
        assert!(find_app("Calculator").is_some_and(|p| p.ends_with("Calculator.app")));
        assert!(find_app("없는앱이름").is_none());
    }

    #[test]
    fn english_messages() {
        let (_t, mut s) = setup();
        i18n::set_lang(i18n::Lang::En);
        let st = s.status();
        s.command(Command::Undo);
        let msg = s.message.clone();
        i18n::set_lang(i18n::Lang::Ko);
        assert!(st.ends_with("5 items"), "{st}");
        assert_eq!(msg, "Nothing to undo");
    }

    #[test]
    #[cfg(unix)]
    fn resolve_paths() {
        let base = Path::new("/a/b");
        assert_eq!(resolve_path(base, "c"), PathBuf::from("/a/b/c"));
        assert_eq!(resolve_path(base, "../x"), PathBuf::from("/a/x"));
        assert_eq!(resolve_path(base, "/etc"), PathBuf::from("/etc"));
        let home = mpp_sys::dirs::home_dir().unwrap();
        assert_eq!(resolve_path(base, "~/Downloads"), home.join("Downloads"));
    }
}
