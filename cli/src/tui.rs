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

//! The terminal user interface: two panes, status line, clickable shortcut
//! bar, dialogs and menus, keyboard and mouse.
//!
//! [`App`] owns the controller [`State`] plus everything that only exists on
//! screen (scroll offsets, the open dialog, the input line, where things were
//! drawn for mouse hit-testing). Drawing never changes state except scroll
//! offsets.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use mpp_core::{Command, EntryKind};
use mpp_fs::{Conflict, OpKind};
use mpp_sys::apps;
use ratatui::crossterm::event::{KeyCode as TK, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph, Wrap};
use ratatui::Frame;
use unicode_normalization::UnicodeNormalization;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::i18n::{self, tr, Lang};
use crate::keymap::{Action, InputAction, Keymap};
use crate::keys;
use crate::settings::{self, Editor};
use crate::state::{display_name, Effect, InputKind, PendingOp, State};
use crate::trf;

const DOUBLE_CLICK: Duration = Duration::from_millis(450);

const ORANGE: Color = Color::Indexed(208);
const ACCENT: Color = Color::Indexed(25); // blue
const MINT: Color = Color::Indexed(49);

// ---------------------------------------------------------------------------
// Dialogs and menus
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub enum MenuAction {
    Cmd(Command),
    OpenWithApp(PathBuf),
    SetDefaultMenu,
    SetDefault(PathBuf),
    Lang(Lang),
    EditorCommand,
    EditorApp,
    ClearEditor,
    EditKeys,
    /// Show dates as "time ago" (true) or date and time.
    RelativeDates(bool),
    /// Turn a list column on or off (`settings::Columns::NAMES`).
    ToggleColumn(&'static str),
    EmptyTrash,
    /// A label or separator: not selectable.
    None,
}

#[derive(Clone, Debug)]
pub struct MenuItem {
    pub label: String,
    pub action: MenuAction,
}

impl MenuItem {
    fn new(label: impl Into<String>, action: MenuAction) -> Self {
        MenuItem { label: label.into(), action }
    }
    fn sep() -> Self {
        MenuItem { label: String::new(), action: MenuAction::None }
    }
    fn selectable(&self) -> bool {
        !matches!(self.action, MenuAction::None)
    }
}

#[derive(Clone, Debug)]
pub enum Dialog {
    Confirm { op: PendingOp, sel: usize },
    Trash { paths: Vec<PathBuf>, sel: usize },
    /// Empty the Trash for good (Cancel is preselected).
    EmptyTrash { sel: usize },
    ConfirmDefault { file: PathBuf, app: PathBuf, sel: usize },
    Alert { title: String, body: String },
    Help { scroll: u16 },
    /// Find results (the search itself is `App::find`).
    Find,
    /// `at`: open next to the mouse (context menu), else centered.
    Menu { title: String, items: Vec<MenuItem>, sel: usize, at: Option<(u16, u16)> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarAction {
    Cmd(Command),
    Settings,
    Quit,
}

/// Where things were drawn last frame (for the mouse).
#[derive(Default, Debug)]
struct Hits {
    header: [Rect; 2],
    list: [Rect; 2],
    bar: Vec<(Rect, BarAction)>,
    dialog: Rect,
    /// Buttons or menu items, with their index.
    choices: Vec<(Rect, usize)>,
}

pub struct App {
    pub st: State,
    offsets: [usize; 2],
    pub dialog: Option<Dialog>,
    /// The input line (filter, path, rename...), as chars for easy editing.
    input: Vec<char>,
    input_cursor: usize,
    input_sel: Option<(usize, usize)>,
    /// The startup notice: shown until a key press or a click.
    pub splash: bool,
    pub quit: bool,
    /// The folder last made this process's working directory.
    cwd: Option<PathBuf>,
    /// Columns drawn last frame, per pane (settings notes the ones that are
    /// on but had no room).
    shown_cols: [Vec<Col>; 2],
    /// A shell command to run in this terminal (editor, pager), then resume.
    pub run_external: Option<String>,
    /// Wait for Enter after `run_external` finishes, showing its exit code
    /// (a program run with `x`, whose output should stay readable).
    pub pause_after: bool,
    menu_files: Vec<PathBuf>,
    last_click: Option<(Instant, usize, usize)>,
    hits: Hits,
    /// The current or last find; its results stay until the next one.
    pub find: Option<crate::find::Search>,
    /// Result rows visible in the find window last frame.
    find_rows: usize,
    /// A short note shown while editing (e.g. after Ctrl-C).
    input_note: Option<&'static str>,
    /// First input char drawn (the line scrolls to keep the cursor visible).
    input_scroll: usize,
    /// Hotkeys (defaults + the user's keys file).
    pub keymap: Keymap,
    /// The built-in viewer, full screen while open.
    pub viewer: Option<crate::viewer::Viewer>,
}

fn contains(r: Rect, x: u16, y: u16) -> bool {
    r.contains(Position { x, y })
}

/// NFC for display: macOS file names are often decomposed (NFD), which
/// terminals draw as separate jamo.
fn nfc(s: &str) -> String {
    s.nfc().collect()
}

/// Fit text into `w` columns: pad, or cut the middle (keeps the extension).
pub fn fit(s: &str, w: usize) -> String {
    let width = s.width();
    if width <= w {
        return format!("{s}{}", " ".repeat(w - width));
    }
    if w <= 1 {
        return "…".chars().take(w).collect();
    }
    let keep = w - 1;
    let left_w = keep.div_ceil(2);
    let right_w = keep - left_w;
    let mut left = String::new();
    let mut lw = 0;
    for c in s.chars() {
        let cw = c.width().unwrap_or(0);
        if lw + cw > left_w {
            break;
        }
        left.push(c);
        lw += cw;
    }
    let mut right: Vec<char> = Vec::new();
    let mut rw = 0;
    for c in s.chars().rev() {
        let cw = c.width().unwrap_or(0);
        if rw + cw > right_w {
            break;
        }
        right.push(c);
        rw += cw;
    }
    right.reverse();
    let out = format!("{left}…{}", right.into_iter().collect::<String>());
    let ow = out.width();
    format!("{out}{}", " ".repeat(w.saturating_sub(ow)))
}

fn right(s: &str, w: usize) -> String {
    let sw = s.width();
    if sw >= w {
        fit(s, w)
    } else {
        format!("{}{s}", " ".repeat(w - sw))
    }
}

impl App {
    pub fn new(st: State) -> Self {
        App {
            st,
            offsets: [0, 0],
            dialog: None,
            input: Vec::new(),
            input_cursor: 0,
            input_sel: None,
            splash: false,
            quit: false,
            cwd: None,
            shown_cols: [Vec::new(), Vec::new()],
            run_external: None,
            pause_after: false,
            menu_files: Vec::new(),
            last_click: None,
            hits: Hits::default(),
            find: None,
            find_rows: 10,
            input_note: None,
            input_scroll: 0,
            keymap: Keymap::default(),
            viewer: None,
        }
    }

    /// Keep the process's working directory on the active pane's folder, so
    /// it follows `Tab` and folder changes (commands started from mpp, such
    /// as the editor, start there too).
    pub fn sync_cwd(&mut self) {
        let dir = self.st.pane().dir();
        if self.cwd.as_deref() != Some(dir) && std::env::set_current_dir(dir).is_ok() {
            self.cwd = Some(dir.to_path_buf());
        }
    }

    /// Re-read the keys file if it changed (e.g. saved in an editor).
    pub fn check_keys(&mut self) {
        if let Some(w) = self.keymap.reload_if_changed() {
            self.st.message = if w.is_empty() {
                tr("단축키를 다시 읽었습니다", "Keys reloaded", "キー設定を再読み込みしました", "已重新载入快捷键").into()
            } else {
                trf!("단축키 파일 문제 {}건: {}", "{} problems in the keys file: {}", "キーファイルの問題 {} 件: {}", "快捷键文件有 {} 处问题：{}", w.len(), w.join(" · "))
            };
        }
    }

    /// Open the keys file (written with every default the first time) in
    /// the editor; saving applies it.
    fn edit_keys(&mut self) {
        let Some(path) = crate::keymap::ensure_file() else {
            self.alert(tr("단축키 파일을 만들 수 없습니다", "Cannot create the keys file", "キーファイルを作成できません", "无法创建快捷键文件"), "");
            return;
        };
        let quoted = mpp_sys::shell::quote(&path.to_string_lossy());
        if !mpp_sys::shell::safe_path(&path.to_string_lossy()) {
            let _ = apps::edit_text_gui(&path);
            self.st.message = trf!("{} 편집 중 · 저장하면 바로 적용", "Editing {} · applied on save", "{} を編集中 · 保存すると適用", "正在编辑 {} · 保存即生效", path.display());
            return;
        }
        match self.st.settings.editor.clone() {
            Some(Editor::Command(cmd)) => self.run_external = Some(settings::editor_command_line(&cmd, &path)),
            Some(Editor::App(app)) => {
                let _ = apps::open_with(std::slice::from_ref(&path), &app);
                self.st.message = trf!("{} 편집 중 · 저장하면 바로 적용", "Editing {} · applied on save", "{} を編集中 · 保存すると適用", "正在编辑 {} · 保存即生效", path.display());
            }
            None => match std::env::var("VISUAL").or_else(|_| std::env::var("EDITOR")) {
                Ok(ed) if !ed.trim().is_empty() => self.run_external = Some(format!("{ed} {quoted}")),
                _ if cfg!(target_os = "linux") => self.run_external = Some(format!("{} {quoted}", mpp_sys::shell::default_editor())),
                _ => {
                    let _ = apps::edit_text_gui(&path);
                    self.st.message = trf!("{} 편집 중 · 저장하면 바로 적용", "Editing {} · applied on save", "{} を編集中 · 保存すると適用", "正在编辑 {} · 保存即生效", path.display());
                }
            },
        }
    }

    fn input_action(&mut self, a: InputAction) {
        let selected = |s: &Self| match s.input_sel {
            Some((x, y)) if x < y => Some((x, y)),
            _ => None,
        };
        match a {
            InputAction::Copy | InputAction::Cut => {
                let range = selected(self).unwrap_or((0, self.input.len()));
                copy_to_pasteboard(&self.input[range.0..range.1].iter().collect::<String>());
                if a == InputAction::Cut {
                    self.input.drain(range.0..range.1);
                    self.input_cursor = range.0;
                    self.input_sel = None;
                    let t = self.input_text();
                    let fx = self.st.input_changed(&t);
                    self.apply(fx);
                    self.input_note = Some(tr("잘라냈습니다", "Cut", "切り取りました", "已剪切"));
                } else {
                    self.input_note = Some(tr("복사했습니다", "Copied", "コピーしました", "已复制"));
                }
            }
            InputAction::Paste => {
                let text = read_pasteboard();
                self.on_paste(&text);
            }
            InputAction::SelectAll => {
                self.input_sel = Some((0, self.input.len()));
                self.input_cursor = self.input.len();
            }
            InputAction::Start => {
                self.input_sel = None;
                self.input_cursor = 0;
            }
            InputAction::End => {
                self.input_sel = None;
                self.input_cursor = self.input.len();
            }
            InputAction::Clear => {
                self.input.clear();
                self.input_cursor = 0;
                self.input_sel = None;
                let fx = self.st.input_changed("");
                self.apply(fx);
            }
        }
    }

    /// A find is still walking folders.
    pub fn searching(&self) -> bool {
        self.find.as_ref().is_some_and(|s| !s.done())
    }

    fn find_move(&mut self, delta: isize) {
        let Some(s) = self.find.as_mut() else { return };
        let n = s.len();
        if n == 0 {
            return;
        }
        s.sel = (s.sel as isize + delta).clamp(0, n as isize - 1) as usize;
    }

    /// Enter on a result: show it in the active pane, cursor on it.
    fn find_go(&mut self) {
        let Some(hit) = self.find.as_ref().and_then(|s| s.get(s.sel)) else { return };
        if let Some(s) = self.find.as_ref() {
            s.cancel();
        }
        self.dialog = None;
        let dir = hit.path.parent().map(Path::to_path_buf).unwrap_or_else(|| hit.path.clone());
        let name = hit.path.file_name().map(|n| n.to_string_lossy().into_owned());
        let pane = self.st.active;
        let fx = self.st.open_location(pane, &dir, name.as_deref());
        self.apply(fx);
    }

    fn find_key(&mut self, ev: KeyEvent) {
        let page = self.find_rows.max(1) as isize;
        let shift = ev.modifiers.contains(KeyModifiers::SHIFT);
        match ev.code {
            TK::Down if shift => self.find_move(mpp_core::command::FAST_STEP),
            TK::Up if shift => self.find_move(-mpp_core::command::FAST_STEP),
            TK::Down => self.find_move(1),
            TK::Up => self.find_move(-1),
            TK::PageDown => self.find_move(page),
            TK::PageUp => self.find_move(-page),
            TK::Home => self.find_move(isize::MIN / 2),
            TK::End => self.find_move(isize::MAX / 2),
            TK::Enter | TK::Right => self.find_go(),
            TK::Esc | TK::Char('q') | TK::Left => {
                if let Some(s) = self.find.as_ref() {
                    s.cancel();
                }
                self.dialog = None;
            }
            _ => {}
        }
    }

    pub fn input_text(&self) -> String {
        self.input.iter().collect()
    }

    pub fn splash_visible(&self) -> bool {
        self.splash
    }

    // ----- effects ---------------------------------------------------------

    pub fn run(&mut self, cmd: Command) {
        let fx = self.st.command(cmd);
        self.apply(fx);
    }

    pub fn apply(&mut self, fx: Vec<Effect>) {
        for e in fx {
            match e {
                Effect::Redraw => {}
                Effect::HideInput => {
                    self.input.clear();
                    self.input_sel = None;
                }
                Effect::ShowInput { text, select, .. } => {
                    // macOS keeps Korean names decomposed (NFD: ㅋ+ㅓ+ㄴ). The
                    // input line edits composed syllables (NFC), like what the
                    // input method types; the selection is mapped through.
                    self.input = nfc(&text).chars().collect();
                    let a = nfc(&text[..select.0]).chars().count();
                    let b = nfc(&text[..select.1]).chars().count();
                    self.input_cursor = b;
                    self.input_sel = (a != b).then_some((a, b));
                }
                Effect::Confirm(op) => self.dialog = Some(Dialog::Confirm { op, sel: 0 }),
                Effect::ConfirmTrash(paths) => self.dialog = Some(Dialog::Trash { paths, sel: 0 }),
                Effect::Open(path) => {
                    if !mpp_sys::open_with_default_app(&path) {
                        self.alert(tr("열 수 없습니다", "Cannot open", "開けません", "无法打开"), &path.display().to_string());
                    }
                }
                Effect::OpenWith(path) => self.open_with_menu(&path),
                Effect::View(path) => self.view(&path),
                Effect::Pasteboard(text) => copy_to_pasteboard(&text),
                Effect::Alert(title, body) => self.alert(&title, &body),
                Effect::Help => self.dialog = Some(Dialog::Help { scroll: 0 }),
                Effect::Find { root, query, hidden } => {
                    self.find = Some(crate::find::Search::start(root, &query, hidden));
                    self.dialog = Some(Dialog::Find);
                }
                Effect::SettingsChanged => self.st.settings.save(),
            }
        }
    }

    fn alert(&mut self, title: &str, body: &str) {
        self.dialog = Some(Dialog::Alert { title: title.into(), body: body.into() });
    }

    /// Space: text files go to the built-in viewer (or the editor chosen in
    /// settings), everything else to Quick Look (macOS) or the default app.
    fn view(&mut self, path: &Path) {
        // macOS registers types for some source extensions (.ts as video,
        // .book for an app): a file with a grammar that reads as text is text.
        if apps::is_text(path) || (crate::highlight::knows(path) && mpp_sys::looks_like_text(path)) {
            if self.st.settings.editor.is_none() {
                match crate::viewer::Viewer::open(path) {
                    Ok(v) => self.viewer = Some(v),
                    Err(e) => self.alert(tr("볼 수 없습니다", "Cannot view", "表示できません", "无法查看"), &e.to_string()),
                }
                return;
            }
            self.edit(path);
        } else {
            match apps::preview(path) {
                Ok(()) if apps::PREVIEWER == "Quick Look" => {
                    self.st.message = tr("Quick Look 창에서 보는 중 (닫으면 돌아옵니다)", "Showing in Quick Look", "Quick Look で表示中 (閉じると戻ります)", "正在用 Quick Look 显示（关闭后返回）").into()
                }
                Ok(()) => self.st.message = trf!("{} 기본 앱으로 여는 중", "Opening {} in its default app", "{} を既定のアプリで開いています", "正在用默认应用打开 {}", nfc(&display_name(path))),
                Err(e) => self.alert(tr("볼 수 없습니다", "Cannot view", "表示できません", "无法查看"), &e.to_string()),
            }
        }
    }

    /// Open a text file in the editor from settings, or else `$VISUAL`,
    /// `$EDITOR`, vi (Notepad on Windows). `e` in the viewer comes here.
    fn edit(&mut self, path: &Path) {
        if !mpp_sys::shell::safe_path(&path.to_string_lossy()) && !matches!(self.st.settings.editor, Some(Editor::App(_))) {
            // cmd.exe would expand %…% in the name: open without a shell.
            if let Err(e) = apps::edit_text_gui(path) {
                self.alert(tr("편집기로 열 수 없습니다", "Cannot open in the editor", "エディタで開けません", "无法用编辑器打开"), &e.to_string());
            }
            return;
        }
        match self.st.settings.editor.clone() {
            Some(Editor::Command(cmd)) => self.run_external = Some(settings::editor_command_line(&cmd, path)),
            Some(Editor::App(app)) => {
                if let Err(e) = apps::open_with(&[path.to_path_buf()], &app) {
                    self.alert(tr("편집기로 열 수 없습니다", "Cannot open in the editor", "エディタで開けません", "无法用编辑器打开"), &e.to_string());
                }
            }
            None if cfg!(windows) => {
                if let Err(e) = apps::edit_text_gui(path) {
                    self.alert(tr("편집기로 열 수 없습니다", "Cannot open in the editor", "エディタで開けません", "无法用编辑器打开"), &e.to_string());
                }
            }
            None => self.run_external = Some(settings::editor_command_line(&mpp_sys::shell::default_editor(), path)),
        }
    }

    fn open_with_menu(&mut self, file: &Path) {
        let default = apps::default_app(file);
        let mut list = apps::apps_for(file);
        if let Some(d) = &default {
            list.retain(|a| a != d);
            list.insert(0, d.clone());
        }
        if list.is_empty() {
            if apps::choose_app(file).is_err() {
                self.st.message = tr("이 파일을 열 수 있는 앱이 없습니다", "No application can open this file", "このファイルを開けるアプリがありません", "没有可以打开此文件的应用").into();
            }
            return;
        }
        let mut items: Vec<MenuItem> = list
            .iter()
            .map(|a| {
                let mut name = apps::app_name(a);
                if Some(a) == default.as_ref() {
                    name += tr(" (기본)", " (default)", " (既定)", "（默认）");
                }
                MenuItem::new(name, MenuAction::OpenWithApp(a.clone()))
            })
            .collect();
        if apps::CAN_SET_DEFAULT {
            let (ko, en, ja, zh) = apps::DEFAULT_SCOPE;
            items.push(MenuItem::sep());
            items.push(MenuItem::new(trf!("기본 앱으로 지정 ({ko})…", "Set Default App ({en})…", "既定のアプリに設定 ({ja})…", "设为默认应用（{zh}）…"), MenuAction::SetDefaultMenu));
        }
        self.menu_files = vec![file.to_path_buf()];
        let title = trf!("{} — 다른 앱으로 열기", "{} — Open With", "{} — このアプリで開く", "{} — 打开方式", nfc(&display_name(file)));
        self.dialog = Some(Dialog::Menu { title, items, sel: 0, at: None });
    }

    fn set_default_menu(&mut self) {
        let Some(file) = self.menu_files.first().cloned() else { return };
        let items: Vec<MenuItem> =
            apps::apps_for(&file).into_iter().map(|a| MenuItem::new(apps::app_name(&a), MenuAction::SetDefault(a))).collect();
        let (ko, en, ja, zh) = apps::DEFAULT_SCOPE;
        let title = trf!("기본 앱으로 지정 ({ko})", "Set Default App ({en})", "既定のアプリに設定 ({ja})", "设为默认应用（{zh}）");
        self.dialog = Some(Dialog::Menu { title, items, sel: 0, at: None });
    }

    pub fn settings_menu(&mut self) {
        self.settings_menu_at(None);
    }

    /// The settings menu; `sel` keeps the highlighted row when it is opened
    /// again after a toggle.
    fn settings_menu_at(&mut self, sel: Option<usize>) {
        let on = |l: Lang| if i18n::lang() == l { "  ●" } else { "" };
        let editor = match &self.st.settings.editor {
            Some(Editor::App(p)) => apps::app_name(p),
            Some(Editor::Command(c)) => trf!("{c} (터미널)", "{c} (terminal)", "{c} (ターミナル)", "{c}（终端）"),
            None => tr("없음 (내장 뷰어, 구문 색)", "none (built-in viewer, colored)", "なし (内蔵ビューア、色分け)", "无（内置查看器，语法着色）").to_string(),
        };
        let mut items = vec![MenuItem::new(tr("언어", "Language", "言語", "语言"), MenuAction::None)];
        for l in Lang::ALL {
            items.push(MenuItem::new(format!("  {}{}", l.native_name(), on(l)), MenuAction::Lang(l)));
        }
        items.extend(vec![
            MenuItem::sep(),
            MenuItem::new(trf!("보기 편집기: {editor}", "View editor: {editor}", "表示エディタ: {editor}", "查看编辑器：{editor}"), MenuAction::None),
            MenuItem::new(tr("  터미널 명령으로 지정…", "  Use a terminal command…", "  ターミナルのコマンドを指定…", "  使用终端命令…"), MenuAction::EditorCommand),
            MenuItem::new(tr("  앱으로 지정…", "  Use an application…", "  アプリを指定…", "  使用应用…"), MenuAction::EditorApp),
            MenuItem::new(tr("  해제", "  Clear", "  解除", "  清除"), MenuAction::ClearEditor),
            MenuItem::sep(),
        ]);
        let rel = self.st.settings.relative_dates;
        let dot = |b: bool| if b { "  ●" } else { "" };
        items.push(MenuItem::new(tr("날짜 표시", "Dates", "日付の表示", "日期显示"), MenuAction::None));
        items.push(MenuItem::new(format!("{}{}", tr("  날짜와 시간 (12/20 22:20)", "  Date and time (12/20 22:20)", "  日付と時刻 (12/20 22:20)", "  日期和时间 (12/20 22:20)"), dot(!rel)), MenuAction::RelativeDates(false)));
        items.push(MenuItem::new(format!("{}{}", tr("  지난 시간 (3d4h)", "  Time ago (3d4h)", "  経過時間 (3d4h)", "  距今时间 (3d4h)"), dot(rel)), MenuAction::RelativeDates(true)));
        items.push(MenuItem::sep());
        items.push(MenuItem::new(
            tr("표시할 칸  (Space 켜기/끄기 · ⇧↑↓ 순서)", "Columns  (Space on/off · ⇧↑↓ move)", "表示する列  (Space オン/オフ · ⇧↑↓ 並べ替え)", "显示的列  (Space 开关 · ⇧↑↓ 调整顺序)"),
            MenuAction::None,
        ));
        let cols = self.st.settings.columns;
        for name in cols.order {
            if matches!(name, "owner" | "group") && !mpp_sys::users::SHOW_OWNER {
                continue;
            }
            let label = match name {
                "size" => tr("크기", "Size", "サイズ", "大小"),
                "date" => tr("수정일", "Modified", "更新日", "修改日期"),
                "mode" => tr("권한", "Mode", "権限", "权限"),
                "group" => tr("그룹", "Group", "グループ", "组"),
                _ => tr("소유자", "Owner", "所有者", "所有者"),
            };
            let col = Col::from_name(name);
            let no_room = cols.get(name) && !self.shown_cols.iter().any(|v| v.contains(&col));
            let note = if no_room { tr("  (공간 부족)", "  (no room)", "  (幅が足りない)", "  （空间不足）") } else { "" };
            items.push(MenuItem::new(format!("  [{}] {label}{note}", if cols.get(name) { "x" } else { " " }), MenuAction::ToggleColumn(name)));
        }
        items.extend(vec![
            MenuItem::sep(),
            MenuItem::new(tr("휴지통 비우기…", "Empty Trash…", "ゴミ箱を空にする…", "清空回收站…"), MenuAction::EmptyTrash),
            MenuItem::new(tr("단축키 편집… (저장하면 바로 적용)", "Edit keys… (applied on save)", "キーを編集… (保存すると適用)", "编辑快捷键…（保存即生效）"), MenuAction::EditKeys),
        ]);
        let sel = sel.filter(|&i| items.get(i).is_some_and(MenuItem::selectable)).unwrap_or_else(|| items.iter().position(MenuItem::selectable).unwrap_or(0));
        self.dialog = Some(Dialog::Menu { title: tr("설정", "Settings", "設定", "设置").into(), items, sel, at: None });
    }

    fn context_menu(&mut self, at: (u16, u16)) {
        let targets = self.st.target_paths();
        let single_file = self.st.pane().targets().len() == 1 && self.st.pane().targets().first().is_some_and(|e| !e.is_dir());
        let mut items = Vec::new();
        if !targets.is_empty() {
            let n = targets.len();
            items.push(MenuItem::new(tr("열기", "Open", "開く", "打开"), MenuAction::Cmd(Command::Open)));
            if single_file {
                items.push(MenuItem::new(tr("다른 앱으로 열기…", "Open With…", "このアプリで開く…", "打开方式…"), MenuAction::Cmd(Command::OpenWith)));
                items.push(MenuItem::new(tr("내용 보기", "View", "内容を表示", "查看内容"), MenuAction::Cmd(Command::Preview)));
            }
            items.push(MenuItem::sep());
            let (copy, mv) = if self.st.one_pane {
                (trf!("{n}개 복사…", "Copy {n} to…", "{n} 件をコピー…", "复制 {n} 项到…"), trf!("{n}개 이동…", "Move {n} to…", "{n} 件を移動…", "移动 {n} 项到…"))
            } else {
                (trf!("{n}개 반대편으로 복사", "Copy {n} to other pane", "{n} 件を反対側へコピー", "复制 {n} 项到另一窗格"), trf!("{n}개 반대편으로 이동", "Move {n} to other pane", "{n} 件を反対側へ移動", "移动 {n} 项到另一窗格"))
            };
            items.push(MenuItem::new(copy, MenuAction::Cmd(Command::Copy)));
            items.push(MenuItem::new(mv, MenuAction::Cmd(Command::Move)));
            if n == 1 {
                items.push(MenuItem::new(tr("이름 변경", "Rename", "名前の変更", "重命名"), MenuAction::Cmd(Command::Rename)));
            }
            items.push(MenuItem::new(trf!("{n}개 휴지통으로 이동", "Move {n} to Trash", "{n} 件をゴミ箱へ", "将 {n} 项移到回收站"), MenuAction::Cmd(Command::Trash)));
            items.push(MenuItem::new(tr("경로 복사", "Copy path", "パスをコピー", "复制路径"), MenuAction::Cmd(Command::CopyPath)));
            items.push(MenuItem::sep());
        }
        items.push(MenuItem::new(tr("새 폴더", "New folder", "新規フォルダ", "新建文件夹"), MenuAction::Cmd(Command::NewFolder)));
        items.push(MenuItem::new(tr("상위 폴더", "Enclosing folder", "親フォルダ", "上级文件夹"), MenuAction::Cmd(Command::Parent)));
        items.push(MenuItem::new(tr("새로고침", "Refresh", "更新", "刷新"), MenuAction::Cmd(Command::Refresh)));
        items.push(MenuItem::sep());
        items.push(MenuItem::new(tr("휴지통 비우기…", "Empty Trash…", "ゴミ箱を空にする…", "清空回收站…"), MenuAction::EmptyTrash));
        self.dialog = Some(Dialog::Menu { title: String::new(), items, sel: 0, at: Some(at) });
    }

    fn activate_menu(&mut self, action: MenuAction) {
        let was_sel = match &self.dialog {
            Some(Dialog::Menu { sel, .. }) => Some(*sel),
            _ => None,
        };
        self.dialog = None;
        match action {
            MenuAction::Cmd(c) => self.run(c),
            MenuAction::OpenWithApp(app) => {
                if let Err(e) = apps::open_with(&self.menu_files, &app) {
                    self.alert(tr("열 수 없습니다", "Cannot open", "開けません", "无法打开"), &e.to_string());
                }
            }
            MenuAction::SetDefaultMenu => self.set_default_menu(),
            MenuAction::SetDefault(app) => {
                if let Some(file) = self.menu_files.first().cloned() {
                    self.dialog = Some(Dialog::ConfirmDefault { file, app, sel: 0 });
                }
            }
            MenuAction::Lang(l) => {
                let fx = self.st.set_language(l);
                self.apply(fx);
            }
            MenuAction::EditorCommand => {
                let fx = self.st.start_editor_command();
                self.apply(fx);
            }
            MenuAction::EditorApp => {
                let fx = self.st.start_editor_app();
                self.apply(fx);
            }
            MenuAction::ClearEditor => {
                let fx = self.st.set_editor(None);
                self.apply(fx);
            }
            MenuAction::EditKeys => self.edit_keys(),
            MenuAction::RelativeDates(on) => {
                self.st.settings.relative_dates = on;
                self.st.settings.save();
                self.settings_menu_at(was_sel);
            }
            MenuAction::ToggleColumn(name) => {
                self.st.settings.columns.toggle(name);
                self.st.settings.save();
                self.settings_menu_at(was_sel);
            }
            MenuAction::EmptyTrash => self.dialog = Some(Dialog::EmptyTrash { sel: 1 }),
            MenuAction::None => {}
        }
    }

    /// Run the file under the cursor in this terminal, in its folder (the
    /// working directory follows the active pane). Only programs: an
    /// executable file on macOS / Linux; .exe .com .bat .cmd .ps1 on Windows.
    /// `e` / F4: the file under the cursor in the editor.
    fn edit_cursor(&mut self) {
        let Some(e) = self.st.pane().cursor_entry().filter(|e| !e.is_parent()).cloned() else { return };
        if e.is_dir() {
            self.st.message = trf!("{}: 폴더는 편집할 수 없습니다", "{}: a folder cannot be edited", "{}: フォルダは編集できません", "{}：文件夹无法编辑", nfc(&e.name));
        } else {
            self.edit(&e.path);
        }
    }

    /// `~`: the active pane goes to the home folder, cursor on the folder
    /// it came from when that is directly inside home.
    fn go_home(&mut self) {
        let Some(home) = mpp_sys::dirs::home_dir() else { return };
        let pane = self.st.active;
        let here = self.st.pane().dir().to_path_buf();
        let from = here.strip_prefix(&home).ok().and_then(|r| r.components().next()).map(|c| c.as_os_str().to_string_lossy().into_owned());
        let fx = self.st.open_location(pane, &home, from.as_deref());
        self.apply(fx);
    }

    fn run_cursor(&mut self) {
        let Some(e) = self.st.pane().cursor_entry().cloned() else { return };
        let name = nfc(&e.name);
        if e.is_dir() {
            self.st.message = trf!("{name}: 폴더는 실행할 수 없습니다", "{name}: a folder cannot be run", "{name}: フォルダは実行できません", "{name}：文件夹无法运行");
            return;
        }
        match run_line(&e.path, e.mode) {
            Some(line) => {
                self.run_external = Some(line);
                self.pause_after = true;
            }
            None if cfg!(windows) => {
                self.st.message = trf!("{name}: 실행 파일이 아닙니다 (.exe .bat .cmd .ps1)", "{name}: not a program (.exe .bat .cmd .ps1)", "{name}: 実行ファイルではありません (.exe .bat .cmd .ps1)", "{name}：不是可执行文件（.exe .bat .cmd .ps1）")
            }
            None => {
                self.st.message = trf!("{name}: 실행 권한이 없습니다 (chmod +x)", "{name}: not executable (chmod +x)", "{name}: 実行権限がありません (chmod +x)", "{name}：没有执行权限（chmod +x）")
            }
        }
    }

    fn empty_trash(&mut self) {
        // Tests drive this dialog; they must never empty the real Trash.
        let result = if cfg!(test) { Err(std::io::Error::other("not in tests")) } else { mpp_sys::empty_trash() };
        match result {
            Ok(()) => {
                // What was trashed is gone: it can no longer be put back.
                if matches!(self.st.undo, Some((mpp_fs::Undo::Trashed(_), _))) {
                    self.st.undo = None;
                }
                self.st.message = tr("휴지통을 비웠습니다", "Trash emptied", "ゴミ箱を空にしました", "已清空回收站").into();
                self.st.reload_all();
            }
            Err(e) => self.alert(tr("휴지통을 비울 수 없습니다", "Cannot empty the Trash", "ゴミ箱を空にできません", "无法清空回收站"), &e.to_string()),
        }
    }

    fn set_default(&mut self, file: &Path, app: &Path) {
        let kind = apps::type_description(file).unwrap_or_else(|| display_name(file));
        let name = apps::app_name(app);
        self.st.message = match apps::set_default_app_for_type_of(file, app) {
            Ok(()) => trf!("{kind}: 기본 앱을 {name}(으)로 지정했습니다", "{kind}: default app is now {name}", "{kind}: 既定のアプリを {name} にしました", "{kind}：默认应用已设为 {name}"),
            Err(e) => trf!("기본 앱을 바꿀 수 없습니다: {e}", "Cannot change the default app: {e}", "既定のアプリを変更できません: {e}", "无法更改默认应用：{e}"),
        };
        let _ = apps::open_with(&[file.to_path_buf()], app);
    }

    /// Buttons of the confirm-style dialogs.
    fn buttons(d: &Dialog) -> Vec<String> {
        match d {
            Dialog::Confirm { op, .. } => {
                let verb = if op.plan.kind == OpKind::Copy { tr("복사", "Copy", "コピー", "复制") } else { tr("이동", "Move", "移動", "移动") };
                if op.conflicts > 0 {
                    vec![
                        trf!("{verb} (중복은 건너뛰기)", "{verb} (skip duplicates)", "{verb} (重複はスキップ)", "{verb}（跳过重名项）"),
                        trf!("{verb} (둘 다 보관)", "{verb} (keep both)", "{verb} (両方残す)", "{verb}（保留两者）"),
                        tr("취소", "Cancel", "キャンセル", "取消").into(),
                    ]
                } else {
                    vec![verb.into(), tr("취소", "Cancel", "キャンセル", "取消").into()]
                }
            }
            Dialog::Trash { .. } => vec![tr("휴지통으로 이동", "Move to Trash", "ゴミ箱に入れる", "移到回收站").into(), tr("취소", "Cancel", "キャンセル", "取消").into()],
            Dialog::ConfirmDefault { .. } => vec![tr("기본 앱으로 지정", "Set as Default", "既定にする", "设为默认").into(), tr("취소", "Cancel", "キャンセル", "取消").into()],
            Dialog::EmptyTrash { .. } => vec![tr("휴지통 비우기", "Empty Trash", "空にする", "清空").into(), tr("취소", "Cancel", "キャンセル", "取消").into()],
            Dialog::Alert { .. } => vec![tr("확인", "OK", "OK", "确定").into()],
            _ => vec![],
        }
    }

    fn press_button(&mut self, idx: usize) {
        let Some(d) = self.dialog.take() else { return };
        let n = Self::buttons(&d).len();
        if idx + 1 == n {
            // Last button is always Cancel / OK.
            return;
        }
        match d {
            Dialog::Confirm { op, .. } => {
                let conflict = if idx == 0 { Conflict::Skip } else { Conflict::KeepBoth };
                let fx = self.st.run_op(&op, conflict);
                self.apply(fx);
            }
            Dialog::Trash { .. } => {
                let fx = self.st.run_trash();
                self.apply(fx);
            }
            Dialog::ConfirmDefault { file, app, .. } => self.set_default(&file, &app),
            Dialog::EmptyTrash { .. } => self.empty_trash(),
            _ => {}
        }
    }

    // ----- keyboard ----------------------------------------------------------

    pub fn on_key(&mut self, ev: KeyEvent) {
        if !keys::is_press(&ev) {
            return;
        }
        self.check_keys();
        if self.splash_visible() {
            // Any key closes the notice and does nothing else.
            self.splash = false;
            return;
        }
        if let Some(v) = self.viewer.as_mut() {
            match v.key(ev) {
                crate::viewer::Outcome::Stay => {}
                crate::viewer::Outcome::Close => self.viewer = None,
                crate::viewer::Outcome::Edit => {
                    let p = v.path.clone();
                    self.edit(&p);
                }
            }
            return;
        }
        if self.dialog.is_some() {
            self.dialog_key(ev);
        } else if self.st.input.is_some() {
            self.input_key(ev);
        } else {
            match self.keymap.list_action(&ev) {
                Some(Action::Cmd(c)) => self.run(c),
                Some(Action::Quit) => self.quit = true,
                Some(Action::Settings) => self.settings_menu(),
                Some(Action::EmptyTrash) => self.dialog = Some(Dialog::EmptyTrash { sel: 1 }),
                Some(Action::Run) => self.run_cursor(),
                Some(Action::Home) => self.go_home(),
                Some(Action::Edit) => self.edit_cursor(),
                Some(Action::Input(_)) | None => {}
            }
        }
    }

    fn dialog_key(&mut self, ev: KeyEvent) {
        if matches!(self.dialog, Some(Dialog::Find)) {
            self.find_key(ev);
            return;
        }
        let Some(d) = self.dialog.as_mut() else { return };
        match d {
            Dialog::Help { scroll } => match ev.code {
                TK::Down | TK::Char('j') => *scroll = scroll.saturating_add(1),
                TK::Up | TK::Char('k') => *scroll = scroll.saturating_sub(1),
                TK::PageDown | TK::Char(' ') => *scroll = scroll.saturating_add(10),
                TK::PageUp => *scroll = scroll.saturating_sub(10),
                _ => self.dialog = None,
            },
            Dialog::Menu { items, sel, .. } => {
                // ⇧↑ / ⇧↓ on a column in settings moves it.
                if ev.modifiers.contains(KeyModifiers::SHIFT) && matches!(ev.code, TK::Up | TK::Down) {
                    let to = if ev.code == TK::Up { sel.checked_sub(1) } else { Some(*sel + 1) };
                    if let (Some(MenuAction::ToggleColumn(a)), Some(to)) = (items.get(*sel).map(|i| &i.action), to) {
                        if let Some(MenuAction::ToggleColumn(b)) = items.get(to).map(|i| &i.action) {
                            let (a, b) = (*a, *b);
                            self.st.settings.columns.swap(a, b);
                            self.st.settings.save();
                            self.settings_menu_at(Some(to));
                        }
                    }
                    return;
                }
                let n = items.len();
                let step = |from: usize, fwd: bool| -> usize {
                    let mut i = from;
                    for _ in 0..n {
                        i = if fwd { (i + 1) % n } else { (i + n - 1) % n };
                        if items[i].selectable() {
                            return i;
                        }
                    }
                    from
                };
                match ev.code {
                    TK::Down | TK::Tab => *sel = step(*sel, true),
                    TK::Up | TK::BackTab => *sel = step(*sel, false),
                    TK::Enter | TK::Char(' ') | TK::Right => {
                        let action = items.get(*sel).map(|i| i.action.clone()).unwrap_or(MenuAction::None);
                        self.activate_menu(action);
                    }
                    TK::Esc | TK::Left | TK::Char('q') => self.dialog = None,
                    _ => {}
                }
            }
            _ => {
                let n = Self::buttons(d).len();
                let sel = match d {
                    Dialog::Confirm { sel, .. } | Dialog::Trash { sel, .. } | Dialog::ConfirmDefault { sel, .. } | Dialog::EmptyTrash { sel } => Some(sel),
                    _ => None,
                };
                match ev.code {
                    TK::Left | TK::BackTab => {
                        if let Some(s) = sel {
                            *s = (*s + n - 1) % n;
                        }
                    }
                    TK::Right | TK::Tab => {
                        if let Some(s) = sel {
                            *s = (*s + 1) % n;
                        }
                    }
                    TK::Enter | TK::Char(' ') => {
                        let idx = sel.map(|s| *s).unwrap_or(0);
                        self.press_button(idx);
                    }
                    TK::Esc | TK::Char('n') | TK::Char('q') => self.dialog = None,
                    _ => {}
                }
            }
        }
    }

    fn delete_selection(&mut self) -> bool {
        if let Some((a, b)) = self.input_sel.take() {
            self.input.drain(a..b);
            self.input_cursor = a;
            return true;
        }
        false
    }

    fn input_key(&mut self, ev: KeyEvent) {
        let ctrl = ev.modifiers.contains(KeyModifiers::CONTROL) || ev.modifiers.contains(KeyModifiers::SUPER);
        self.input_note = None;
        if let Some(a) = self.keymap.input_action(&ev) {
            self.input_action(a);
            return;
        }
        let mut changed = false;
        match ev.code {
            TK::Enter => {
                let text = self.input_text();
                let fx = self.st.commit_input(&text);
                self.input.clear();
                self.input_sel = None;
                self.apply(fx);
                return;
            }
            TK::Esc => {
                let fx = self.st.cancel_input();
                self.input.clear();
                self.input_sel = None;
                self.apply(fx);
                return;
            }
            TK::Char(c) if !ctrl => {
                self.delete_selection();
                self.input.insert(self.input_cursor, c);
                self.input_cursor += 1;
                changed = true;
            }
            TK::Backspace => {
                if !self.delete_selection() && self.input_cursor > 0 {
                    self.input_cursor -= 1;
                    self.input.remove(self.input_cursor);
                }
                changed = true;
            }
            TK::Delete => {
                if !self.delete_selection() && self.input_cursor < self.input.len() {
                    self.input.remove(self.input_cursor);
                }
                changed = true;
            }
            TK::Left => {
                self.input_sel = None;
                self.input_cursor = self.input_cursor.saturating_sub(1);
            }
            TK::Right => {
                self.input_sel = None;
                self.input_cursor = (self.input_cursor + 1).min(self.input.len());
            }
            TK::Home => {
                self.input_sel = None;
                self.input_cursor = 0;
            }
            TK::End => {
                self.input_sel = None;
                self.input_cursor = self.input.len();
            }
            _ => {}
        }
        if changed {
            let text = self.input_text();
            let fx = self.st.input_changed(&text);
            self.apply(fx);
        }
    }

    /// Text pasted into the terminal (bracketed paste) goes to the input
    /// line. Files dropped from Finder onto the terminal also arrive as
    /// pasted paths: outside the input line they are copied into the active
    /// pane (after the usual confirmation).
    pub fn on_paste(&mut self, text: &str) {
        if self.dialog.is_some() || self.splash_visible() {
            return;
        }
        if self.st.input.is_none() {
            let paths: Vec<PathBuf> = split_shell_words(text).into_iter().map(PathBuf::from).filter(|p| p.exists()).collect();
            if !paths.is_empty() {
                let dest = self.st.pane().dir().to_path_buf();
                let fx = self.st.plan_drop(OpKind::Copy, &paths, &dest);
                self.apply(fx);
            }
            return;
        }
        {
            // A folder dropped from Finder arrives shell-escaped ("My\ Folder ").
            let mut text = text.to_string();
            if matches!(self.st.input, Some(InputKind::Path)) {
                let words = split_shell_words(&text);
                if words.len() == 1 && Path::new(&words[0]).exists() {
                    text = words[0].clone();
                } else {
                    text = text.trim().to_string();
                }
            }
            self.delete_selection();
            for c in text.chars().filter(|c| !c.is_control()) {
                self.input.insert(self.input_cursor, c);
                self.input_cursor += 1;
            }
            let t = self.input_text();
            let fx = self.st.input_changed(&t);
            self.apply(fx);
        }
    }

    // ----- mouse -------------------------------------------------------------

    pub fn on_mouse(&mut self, ev: MouseEvent) {
        if let Some(v) = self.viewer.as_mut() {
            match ev.kind {
                MouseEventKind::ScrollDown => v.wheel(true),
                MouseEventKind::ScrollUp => v.wheel(false),
                _ => {}
            }
            return;
        }
        let (x, y) = (ev.column, ev.row);
        let down = |b| matches!(ev.kind, MouseEventKind::Down(bb) if bb == b);
        if self.splash_visible() {
            if matches!(ev.kind, MouseEventKind::Down(_)) {
                self.splash = false;
            }
            return;
        }
        if self.dialog.is_some() {
            self.dialog_mouse(ev);
            return;
        }
        // Editing the path in a header: a click there moves the cursor.
        if matches!(self.st.input, Some(InputKind::Path)) && down(MouseButton::Left) {
            let h = self.hits.header[self.st.active];
            if contains(h, x, y) {
                self.input_sel = None;
                self.input_cursor = self.input_index_at(x.saturating_sub(h.x + 1) as usize);
                return;
            }
        }
        // A click outside the input line cancels typing first.
        if self.st.input.is_some() && matches!(ev.kind, MouseEventKind::Down(_)) {
            let fx = self.st.cancel_input();
            self.input.clear();
            self.apply(fx);
        }
        if down(MouseButton::Left) {
            if let Some(action) = self.hits.bar.iter().find(|(r, _)| contains(*r, x, y)).map(|(_, a)| *a) {
                match action {
                    BarAction::Cmd(c) => self.run(c),
                    BarAction::Settings => self.settings_menu(),
                    BarAction::Quit => self.quit = true,
                }
                return;
            }
        }
        for pane in 0..2 {
            if contains(self.hits.header[pane], x, y) && down(MouseButton::Left) {
                // Click the path: edit it in place (Enter goes there).
                let mut fx = self.st.focus(pane);
                fx.extend(self.st.start_path_edit());
                self.apply(fx);
                return;
            }
            let list = self.hits.list[pane];
            if !contains(list, x, y) {
                continue;
            }
            let row = self.offsets[pane] + (y - list.y) as usize;
            let row = (row < self.st.panes[pane].len()).then_some(row);
            match ev.kind {
                MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => {
                    let d = if ev.kind == MouseEventKind::ScrollDown { 3 } else { -3 };
                    self.st.panes[pane].move_cursor(d);
                }
                MouseEventKind::Down(MouseButton::Left) => {
                    let fx = self.st.focus(pane);
                    self.apply(fx);
                    let Some(row) = row else { return };
                    let m = ev.modifiers;
                    let toggle = m.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER) || x < list.x + 2;
                    if m.contains(KeyModifiers::SHIFT) {
                        let fx = self.st.click_check(pane, row, true);
                        self.apply(fx);
                    } else if toggle {
                        let fx = self.st.click_check(pane, row, false);
                        self.apply(fx);
                    } else {
                        let now = Instant::now();
                        let double = self
                            .last_click
                            .is_some_and(|(t, p, r)| p == pane && r == row && now.duration_since(t) < DOUBLE_CLICK);
                        self.st.set_cursor(pane, row);
                        if double {
                            self.last_click = None;
                            self.run(Command::Open);
                        } else {
                            self.last_click = Some((now, pane, row));
                        }
                    }
                }
                MouseEventKind::Down(MouseButton::Right) => {
                    let fx = self.st.context_select(pane, row);
                    self.apply(fx);
                    self.context_menu((x, y));
                }
                _ => {}
            }
            return;
        }
    }

    fn dialog_mouse(&mut self, ev: MouseEvent) {
        let (x, y) = (ev.column, ev.row);
        if matches!(self.dialog, Some(Dialog::Find)) {
            match ev.kind {
                MouseEventKind::Down(MouseButton::Left) => {
                    if let Some(idx) = self.hits.choices.iter().find(|(r, _)| contains(*r, x, y)).map(|(_, i)| *i) {
                        let now = Instant::now();
                        let double = self.last_click.is_some_and(|(t, p, r)| p == usize::MAX && r == idx && now.duration_since(t) < DOUBLE_CLICK);
                        if let Some(s) = self.find.as_mut() {
                            s.sel = idx;
                        }
                        self.last_click = Some((now, usize::MAX, idx));
                        if double {
                            self.last_click = None;
                            self.find_go();
                        }
                    } else if !contains(self.hits.dialog, x, y) {
                        self.find_key(KeyEvent::from(TK::Esc));
                    }
                }
                MouseEventKind::ScrollDown => self.find_move(3),
                MouseEventKind::ScrollUp => self.find_move(-3),
                _ => {}
            }
            return;
        }
        match ev.kind {
            MouseEventKind::Down(MouseButton::Left) | MouseEventKind::Down(MouseButton::Right) => {
                if let Some(idx) = self.hits.choices.iter().find(|(r, _)| contains(*r, x, y)).map(|(_, i)| *i) {
                    match self.dialog.as_ref() {
                        Some(Dialog::Menu { items, .. }) => {
                            let action = items[idx].action.clone();
                            self.activate_menu(action);
                        }
                        Some(_) => self.press_button(idx),
                        None => {}
                    }
                } else if !contains(self.hits.dialog, x, y) {
                    self.dialog = None;
                }
            }
            MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => {
                if let Some(Dialog::Help { scroll }) = self.dialog.as_mut() {
                    *scroll = if ev.kind == MouseEventKind::ScrollDown { scroll.saturating_add(2) } else { scroll.saturating_sub(2) };
                }
            }
            _ => {}
        }
    }

    // ----- drawing -----------------------------------------------------------

    pub fn draw(&mut self, f: &mut Frame) {
        self.hits = Hits::default();
        let area = f.area();
        if let Some(v) = self.viewer.as_mut() {
            v.draw(f, area);
            return;
        }
        let [main, info, status, bar] =
            Layout::vertical([Constraint::Min(3), Constraint::Length(1), Constraint::Length(1), Constraint::Length(1)]).areas(area);
        if self.st.one_pane {
            self.draw_pane(f, main, self.st.active);
        } else {
            // 2:1 gives the active pane two thirds; it follows Tab.
            let (a, b) = match (self.st.wide, self.st.active) {
                (false, _) => (1, 1),
                (true, 0) => (2, 1),
                (true, _) => (1, 2),
            };
            let [l, r] = Layout::horizontal([Constraint::Ratio(a, a + b), Constraint::Ratio(b, a + b)]).areas(main);
            self.draw_pane(f, l, 0);
            self.draw_pane(f, r, 1);
        }
        // Info line: only the active pane's cursor row, full path first.
        let p = self.st.pane();
        f.render_widget(Paragraph::new(info_line(p.entry(p.cursor()), mpp_sys::users::current_uid(), info.width as usize)), info);
        self.draw_status(f, status);
        self.draw_bar(f, bar);
        if let Some(d) = self.dialog.clone() {
            self.draw_dialog(f, area, &d);
        }
        if self.splash_visible() {
            draw_splash(f, area, &self.keymap);
        }
    }

    fn draw_pane(&mut self, f: &mut Frame, area: Rect, pane: usize) {
        if area.height < 3 {
            return;
        }
        let active = pane == self.st.active;
        let w = area.width as usize;
        // Header: the folder. The active pane is highlighted.
        let header = Rect { height: 1, ..area };
        let hstyle = if active {
            Style::new().bg(ACCENT).fg(Color::White).add_modifier(Modifier::BOLD)
        } else {
            Style::new().bg(Color::DarkGray).fg(Color::Gray)
        };
        self.hits.header[pane] = header;
        if active && matches!(self.st.input, Some(InputKind::Path)) {
            // The path being edited, in place of the header.
            let style = Style::new().bg(MINT).fg(Color::Black);
            f.render_widget(Paragraph::new("").style(style), header);
            let inner = Rect { x: header.x + 1, width: header.width.saturating_sub(2), ..header };
            self.draw_input_text(f, inner, style);
        } else {
            f.render_widget(Paragraph::new(fit(&format!(" {}", nfc(&self.st.pane_title(pane))), w)).style(hstyle), header);
        }

        // Columns. The name gets what this folder's longest name needs
        // (between NAME_FLOOR and NAME_CAP); the columns turned on in
        // settings are added in priority order while they fit: size, date,
        // permissions, owner. The info line below shows all of them for the
        // active pane's cursor row.
        let longest = {
            let p = &self.st.panes[pane];
            // Width of the raw name: decomposed Hangul is as wide as composed.
            (0..p.len()).filter_map(|i| p.entry(i)).map(|e| e.name.width() + usize::from(e.is_dir() || e.kind == EntryKind::Symlink)).max().unwrap_or(0)
        };
        let cols_on = columns_for(w, self.st.settings.columns, longest);
        self.shown_cols[pane] = cols_on.clone();
        let rel = self.st.settings.relative_dates;
        let name_w = w.saturating_sub(2 + cols_on.iter().map(|c| c.width() + 1).sum::<usize>());
        let cols = Rect { y: area.y + 1, height: 1, ..area };
        let mut ch = format!("  {}", fit(tr("이름", "Name", "名前", "名称"), name_w));
        for c in &cols_on {
            ch.push(' ');
            ch += &c.title(rel);
        }
        f.render_widget(Paragraph::new(fit(&ch, w)).style(Style::new().fg(Color::DarkGray).add_modifier(Modifier::UNDERLINED)), cols);

        let list = Rect { y: area.y + 2, height: area.height - 2, ..area };
        self.hits.list[pane] = list;
        let rows = list.height as usize;
        let me = mpp_sys::users::current_uid();
        let p = &self.st.panes[pane];
        let cursor = p.cursor();
        let off = &mut self.offsets[pane];
        if cursor < *off {
            *off = cursor;
        } else if rows > 0 && cursor >= *off + rows {
            *off = cursor + 1 - rows;
        }
        *off = (*off).min(p.len().saturating_sub(rows.max(1))).min(cursor);
        if p.is_empty() {
            let msg = if p.filter().is_empty() { tr("(비어 있음)", "(empty)", "(空)", "（空）") } else { tr("(일치하는 항목 없음)", "(no match)", "(一致なし)", "（无匹配项）") };
            f.render_widget(Paragraph::new(format!("  {msg}")).style(Style::new().fg(Color::DarkGray)), Rect { height: 1, ..list });
            return;
        }
        let mut lines = Vec::with_capacity(rows);
        for row in *off..(*off + rows).min(p.len()) {
            let Some(e) = p.entry(row) else { break };
            let checked = p.is_checked(row);
            let mut name = nfc(&e.name);
            let mut style = Style::new();
            match e.kind {
                EntryKind::Dir => {
                    name.push('/');
                    style = style.fg(Color::LightBlue).add_modifier(Modifier::BOLD);
                }
                EntryKind::Symlink => {
                    name.push('@');
                    style = style.fg(Color::Cyan);
                }
                _ => {}
            }
            if e.hidden {
                style = style.add_modifier(Modifier::DIM);
            }
            if checked {
                style = Style::new().fg(ORANGE).add_modifier(Modifier::BOLD);
            }
            let is_cursor = row == cursor;
            if is_cursor {
                style = if active {
                    style.bg(ACCENT).fg(if checked { Color::Yellow } else { Color::White })
                } else {
                    style.bg(Color::DarkGray)
                };
            }
            // Extra columns are quieter than the name, except an owner
            // other than you, which is worth noticing.
            let plain = !checked && !is_cursor;
            let mut spans = vec![Span::styled(format!("{}{}", if checked { "✓ " } else { "  " }, fit(&name, name_w)), style)];
            for c in &cols_on {
                let (text, st) = match c {
                    Col::Size => (right(&if e.is_dir() { "—".to_string() } else { crate::format::size(e.size) }, 8), style.remove_modifier(Modifier::BOLD)),
                    Col::Date => {
                        // A date with the year (not this year) is a shade quieter
                        // than one with the time, so recent items stand out.
                        let st = if plain && crate::format::other_year(e.modified) { style.remove_modifier(Modifier::BOLD).fg(Color::Gray) } else { style.remove_modifier(Modifier::BOLD) };
                        let text = if rel { right(&crate::format::age(e.modified), crate::format::date_width()) } else { fit(&crate::format::modified(e.modified), crate::format::date_width()) };
                        (text, st)
                    }
                    Col::Mode => (e.mode_string(), if plain { Style::new().fg(Color::DarkGray) } else { style.remove_modifier(Modifier::BOLD) }),
                    Col::Owner => {
                        let other = e.uid != me;
                        let st = if plain && other { Style::new().fg(Color::Yellow) } else if plain { Style::new().fg(Color::DarkGray) } else { style.remove_modifier(Modifier::BOLD) };
                        (fit(&mpp_sys::users::user_name(e.uid), OWNER_W), st)
                    }
                    Col::Group => {
                        let st = if plain { Style::new().fg(Color::DarkGray) } else { style.remove_modifier(Modifier::BOLD) };
                        (fit(&mpp_sys::users::group_name(e.gid), OWNER_W), st)
                    }
                };
                spans.push(Span::styled(" ", style));
                spans.push(Span::styled(text, st));
            }
            let used: usize = spans.iter().map(|s| s.content.width()).sum();
            if used < w {
                spans.push(Span::styled(" ".repeat(w - used), style));
            }
            lines.push(Line::from(spans));
        }
        f.render_widget(Paragraph::new(lines), list);
    }

    fn draw_status(&mut self, f: &mut Frame, area: Rect) {
        let Some(kind) = self.st.input.clone() else {
            f.render_widget(Paragraph::new(fit(&format!(" {}", nfc(&self.st.status())), area.width as usize)), area);
            return;
        };
        let prompt = match kind {
            InputKind::Filter { .. } => tr("필터 /", "Filter /", "フィルタ /", "筛选 /"),
            InputKind::Find => tr("찾기 (이름 일부, 하위 폴더 전체):", "Find (part of a name, all subfolders):", "検索 (名前の一部、すべてのサブフォルダ):", "查找（名称的一部分，所有子文件夹）："),
            InputKind::Path => tr("경로:", "Path:", "パス:", "路径："),
            InputKind::Rename { .. } => tr("새 이름:", "New name:", "新しい名前:", "新名称："),
            InputKind::NewFolder => tr("새 폴더:", "New folder:", "新規フォルダ:", "新建文件夹："),
            InputKind::Chmod { .. } => tr("권한 (755, u+x,go-w, -R 폴더 안까지):", "Permissions (755, u+x,go-w; -R for contents):", "権限 (755, u+x,go-w、-R で中まで):", "权限（755、u+x,go-w，-R 包括内容）："),
            InputKind::EditorCommand => tr("편집기 명령 ({}=파일, 비우면 해제):", "Editor command ({}=file, empty clears):", "エディタのコマンド ({}=ファイル、空欄で解除):", "编辑器命令（{}=文件，留空则清除）："),
            InputKind::EditorApp => tr("편집기 앱 이름 또는 경로:", "Editor app name or path:", "エディタのアプリ名またはパス:", "编辑器应用名称或路径："),
            InputKind::Destination { kind: OpKind::Copy } => tr("복사할 곳:", "Copy to:", "コピー先:", "复制到："),
            InputKind::Destination { kind: OpKind::Move } => tr("이동할 곳:", "Move to:", "移動先:", "移动到："),
        };
        if matches!(kind, InputKind::Path) {
            // The path is edited in the pane header; here, how to use it.
            let mut hint = tr(
                " 경로 편집: Enter 이동 · Esc 취소 · Ctrl-C 복사 · ⌘V 붙여넣기 · Ctrl-U 지우기",
                " Edit path: Enter go · Esc cancel · Ctrl-C copy · ⌘V paste · Ctrl-U clear",
                " パスを編集: Enter 移動 · Esc キャンセル · Ctrl-C コピー · ⌘V 貼り付け · Ctrl-U 消去",
                " 编辑路径：Enter 前往 · Esc 取消 · Ctrl-C 复制 · ⌘V 粘贴 · Ctrl-U 清除",
            )
            .to_string();
            if let Some(note) = self.input_note {
                hint = format!(" {note} ·{hint}");
            }
            f.render_widget(Paragraph::new(fit(&hint, area.width as usize)).style(Style::new().fg(MINT)), area);
            return;
        }
        let label = Span::styled(format!(" {prompt} "), Style::new().fg(Color::Black).bg(MINT).add_modifier(Modifier::BOLD));
        let lw = label.content.width() as u16 + 1;
        f.render_widget(Paragraph::new(Line::from(label)), area);
        let rest = Rect { x: area.x + lw, width: area.width.saturating_sub(lw), ..area };
        self.draw_input_text(f, rest, Style::new());
    }

    /// The input text in `area`, scrolled so the cursor is visible, with the
    /// real terminal cursor placed for the input method.
    fn draw_input_text(&mut self, f: &mut Frame, area: Rect, base: Style) {
        let avail = area.width as usize;
        if avail == 0 {
            return;
        }
        let widths: Vec<usize> = self.input.iter().map(|c| c.width().unwrap_or(0)).collect();
        // First visible char: keep the cursor inside the area.
        let mut start = 0;
        while start < self.input_cursor && widths[start..self.input_cursor].iter().sum::<usize>() >= avail {
            start += 1;
        }
        self.input_scroll = start;
        let sel = self.input_sel;
        let mut spans = Vec::new();
        let mut used = 0;
        let mut cur_x = area.x;
        for (i, c) in self.input.iter().enumerate().skip(start) {
            if used + widths[i] > avail {
                break;
            }
            let in_sel = sel.is_some_and(|(a, b)| i >= a && i < b);
            let st = if in_sel { base.add_modifier(Modifier::REVERSED) } else { base };
            spans.push(Span::styled(c.to_string(), st));
            if i < self.input_cursor {
                cur_x += widths[i] as u16;
            }
            used += widths[i];
        }
        f.render_widget(Paragraph::new(Line::from(spans)).style(base), area);
        // Real terminal cursor: the input method draws its composition here.
        if self.dialog.is_none() && !self.splash_visible() {
            f.set_cursor_position(Position { x: cur_x.min(area.right().saturating_sub(1)), y: area.y });
        }
    }

    /// The char index under display column `col` of the drawn input text.
    fn input_index_at(&self, col: usize) -> usize {
        let mut x = 0;
        for (i, c) in self.input.iter().enumerate().skip(self.input_scroll) {
            let w = c.width().unwrap_or(0);
            if col < x + w.div_ceil(2).max(1) {
                return i;
            }
            x += w;
        }
        self.input.len()
    }

    /// Bottom bar: (key label from the keymap, text, action). Actions
    /// without a key are left out.
    fn bar_items(&self) -> Vec<(String, &'static str, BarAction)> {
        use BarAction::Cmd as B;
        use Command as K;
        let items = [
            (Action::Cmd(K::Parent), tr("상위", "Up", "上へ", "上级"), B(K::Parent)),
            (Action::Cmd(K::EnterDir), tr("하위", "Into", "下へ", "进入"), B(K::EnterDir)),
            (Action::Cmd(K::ToggleCheck), tr("체크", "Check", "チェック", "勾选"), B(K::ToggleCheck)),
            (Action::Cmd(K::Preview), tr("보기", "View", "表示", "查看"), B(K::Preview)),
            (Action::Cmd(K::Copy), tr("복사", "Copy", "コピー", "复制"), B(K::Copy)),
            (Action::Cmd(K::Move), tr("이동", "Move", "移動", "移动"), B(K::Move)),
            (Action::Cmd(K::Rename), tr("이름", "Rename", "名前", "改名"), B(K::Rename)),
            (Action::Cmd(K::NewFolder), tr("새폴더", "MkDir", "新規", "新建"), B(K::NewFolder)),
            (Action::Cmd(K::Trash), tr("휴지통", "Trash", "ゴミ箱", "回收站"), B(K::Trash)),
            (Action::Cmd(K::Undo), tr("되돌리기", "Undo", "戻す", "撤销"), B(K::Undo)),
            (Action::Cmd(K::StartFilter), tr("필터", "Filter", "絞込", "筛选"), B(K::StartFilter)),
            (Action::Cmd(K::Find), tr("찾기", "Find", "検索", "查找"), B(K::Find)),
            (Action::Settings, tr("설정", "Setup", "設定", "设置"), BarAction::Settings),
            (Action::Cmd(K::Help), tr("도움말", "Help", "ヘルプ", "帮助"), B(K::Help)),
            (Action::Quit, tr("종료", "Quit", "終了", "退出"), BarAction::Quit),
        ];
        items.into_iter().filter_map(|(a, text, b)| Some((Some(self.keymap.label(a)).filter(|l| !l.is_empty())?, text, b))).collect()
    }

    fn draw_bar(&mut self, f: &mut Frame, area: Rect) {
        let mut spans = Vec::new();
        let mut x = area.x;
        for (key, label, action) in self.bar_items() {
            let w = (key.width() + label.width()) as u16;
            if x + w > area.right() {
                break;
            }
            spans.push(Span::styled(key, Style::new().fg(Color::Black).bg(Color::Cyan).add_modifier(Modifier::BOLD)));
            spans.push(Span::raw(label));
            spans.push(Span::raw(" "));
            self.hits.bar.push((Rect { x, y: area.y, width: w, height: 1 }, action));
            x += w + 1;
        }
        f.render_widget(Paragraph::new(Line::from(spans)), area);
    }

    fn draw_dialog(&mut self, f: &mut Frame, area: Rect, d: &Dialog) {
        match d {
            Dialog::Menu { title, items, sel, at } => self.draw_menu(f, area, title, items, *sel, *at),
            Dialog::Find => self.draw_find(f, area),
            Dialog::Help { scroll } => {
                let r = centered(area, 90, area.height.saturating_sub(2));
                f.render_widget(Clear, r);
                let block = Block::bordered()
                    .border_type(BorderType::Rounded)
                    .title(Span::styled(format!(" {} ", tr("mpp 키와 마우스", "mpp keys and mouse", "mpp のキーとマウス", "mpp 按键与鼠标")), Style::new().add_modifier(Modifier::BOLD)))
                    .title_bottom(Line::from(format!(" {} ", tr("↑↓ 스크롤 · 다른 키는 닫기", "↑↓ scroll · any other key closes", "↑↓ スクロール · 他のキーで閉じる", "↑↓ 滚动 · 按其他键关闭"))).right_aligned());
                f.render_widget(Paragraph::new(format!("{}\n{}", self.keymap.help(), i18n::mouse_help())).block(block).wrap(Wrap { trim: false }).scroll((*scroll, 0)), r);
                self.hits.dialog = r;
            }
            _ => {
                let (title, body) = match d {
                    Dialog::Confirm { op, .. } => {
                        let verb = if op.plan.kind == OpKind::Copy { tr("복사", "Copy", "コピー", "复制") } else { tr("이동", "Move", "移動", "移动") };
                        let n = op.plan.items.len();
                        let srcs: Vec<PathBuf> = op.plan.items.iter().map(|i| i.src.clone()).collect();
                        let mut body = trf!(
                            "출발지: {}\n도착지: {}\n\n{}",
                            "From: {}\nTo: {}\n\n{}", "元: {}\n先: {}\n\n{}", "从：{}\n到：{}\n\n{}",
                            nfc(&op.from.display().to_string()),
                            nfc(&op.plan.dest.display().to_string()),
                            names_preview(&srcs)
                        );
                        if op.conflicts > 0 {
                            body += &trf!("\n\n도착지에 같은 이름이 {}개 있습니다.", "\n\n{} items with the same name exist there.", "\n\n宛先に同じ名前の項目が {} 件あります。", "\n\n目标位置已有 {} 个同名项目。", op.conflicts);
                        }
                        (trf!("{n}개 {verb}", "{verb} {n} items", "{n} 件を{verb}", "{verb} {n} 项"), body)
                    }
                    Dialog::Trash { paths, .. } => (
                        trf!("{}개를 휴지통으로 이동", "Move {} items to the Trash", "{} 件をゴミ箱に入れる", "将 {} 项移到回收站", paths.len()),
                        if cfg!(windows) {
                            trf!("{}\n\n휴지통에서 복원할 수 있습니다.", "{}\n\nYou can restore them from the Recycle Bin.", "{}\n\nごみ箱から復元できます。", "{}\n\n可以从回收站还原。", names_preview(paths))
                        } else {
                            trf!("{}\n\n휴지통에서 되돌릴 수 있습니다(u).", "{}\n\nYou can put them back (u).", "{}\n\n元に戻せます (u)。", "{}\n\n可以撤销（u）。", names_preview(paths))
                        },
                    ),
                    Dialog::ConfirmDefault { file, app, .. } => {
                        let kind = apps::type_description(file).unwrap_or_else(|| display_name(file));
                        (
                            trf!("‘{kind}’ 파일을 항상 {}(으)로 열까요?", "Always open ‘{kind}’ files with {}?", "「{kind}」ファイルを常に {} で開きますか?", "始终用 {} 打开“{kind}”文件？", apps::app_name(app)),
                            if cfg!(target_os = "macos") {
                                tr("macOS 전체에 적용됩니다. Finder 등 다른 앱에서 열 때도 이 앱이 쓰입니다.", "This changes the setting for all of macOS, including Finder.", "macOS 全体に適用されます。Finder など他のアプリで開くときもこのアプリが使われます。", "将应用于整个 macOS。在访达等其他应用中打开时也会使用此应用。").into()
                            } else {
                                tr("이 사용자의 기본 앱이 바뀝니다. 파일 관리자 등 다른 앱에서도 이 앱이 쓰입니다.", "This changes your default app, in the file manager and other apps too.", "このユーザーの既定のアプリが変わります。ファイルマネージャなど他のアプリでもこのアプリが使われます。", "将更改当前用户的默认应用。文件管理器等其他应用也会使用此应用。").into()
                            },
                        )
                    }
                    Dialog::EmptyTrash { .. } => (
                        tr("휴지통을 비울까요?", "Empty the Trash?", "ゴミ箱を空にしますか?", "清空回收站？").into(),
                        tr(
                            "휴지통의 모든 항목이 완전히 삭제됩니다.\n되돌릴 수 없습니다.",
                            "Everything in the Trash will be deleted for good.\nThis cannot be undone.",
                            "ゴミ箱のすべての項目が完全に削除されます。\n元に戻せません。",
                            "回收站中的所有项目将被永久删除。\n此操作无法撤销。",
                        )
                        .into(),
                    ),
                    Dialog::Alert { title, body } => (title.clone(), body.clone()),
                    _ => return,
                };
                let sel = match d {
                    Dialog::Confirm { sel, .. } | Dialog::Trash { sel, .. } | Dialog::ConfirmDefault { sel, .. } | Dialog::EmptyTrash { sel } => *sel,
                    _ => 0,
                };
                self.draw_box(f, area, &title, &body, &Self::buttons(d), sel);
            }
        }
    }

    fn draw_box(&mut self, f: &mut Frame, area: Rect, title: &str, body: &str, buttons: &[String], sel: usize) {
        let width = 64.min(area.width.saturating_sub(4)).max(20);
        let inner_w = width.saturating_sub(4) as usize;
        let body_lines: usize = body.lines().map(|l| (l.width().max(1)).div_ceil(inner_w.max(1))).sum::<usize>().max(1);
        let height = (body_lines as u16 + 5).min(area.height.saturating_sub(2));
        let r = centered(area, width, height);
        f.render_widget(Clear, r);
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(Style::new().fg(Color::Cyan))
            .title(Span::styled(format!(" {} ", nfc(title)), Style::new().add_modifier(Modifier::BOLD)));
        let inner = block.inner(r);
        f.render_widget(block, r);
        let [text_area, button_area] = Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(inner);
        f.render_widget(Paragraph::new(nfc(body)).wrap(Wrap { trim: false }), Rect { x: text_area.x + 1, width: text_area.width.saturating_sub(2), ..text_area });
        // Buttons, right-aligned; the selected one highlighted.
        let labels: Vec<String> = buttons.iter().map(|b| format!(" {b} ")).collect();
        let total: u16 = labels.iter().map(|l| l.width() as u16 + 1).sum();
        let mut x = button_area.right().saturating_sub(total);
        let mut spans = Vec::new();
        for (i, l) in labels.iter().enumerate() {
            let w = l.width() as u16;
            let st = if i == sel { Style::new().bg(ACCENT).fg(Color::White).add_modifier(Modifier::BOLD) } else { Style::new().add_modifier(Modifier::REVERSED) };
            self.hits.choices.push((Rect { x, y: button_area.y, width: w, height: 1 }, i));
            spans.push(Span::styled(l.clone(), st));
            spans.push(Span::raw(" "));
            x += w + 1;
        }
        let start = button_area.right().saturating_sub(total);
        f.render_widget(Paragraph::new(Line::from(spans)), Rect { x: start, width: total.min(button_area.width), ..button_area });
        self.hits.dialog = r;
    }

    fn draw_find(&mut self, f: &mut Frame, area: Rect) {
        let r = centered(area, area.width.saturating_sub(4).max(20), area.height.saturating_sub(2).max(5));
        f.render_widget(Clear, r);
        self.hits.dialog = r;
        let Some(s) = self.find.as_mut() else { return };
        let n = s.len();
        let root = nfc(&crate::state::display_name(&s.root));
        let state = if !s.done() {
            trf!("검색 중… {}개 확인", "searching… {} checked", "検索中… {} 件確認", "正在查找… 已检查 {} 项", crate::format::bytes(s.scanned() as u64))
        } else if s.truncated() {
            trf!("{}개에서 멈춤", "stopped at {}", "{} 件で停止", "在 {} 项处停止", crate::format::bytes(n as u64))
        } else {
            tr("완료", "done", "完了", "完成").to_string()
        };
        let title = trf!(" 찾기 ‘{}’ · {} 아래 · {}개 ", " Find ‘{}’ in {} · {} found ", " 検索「{}」· {} 内 · {} 件 ", " 查找“{}” · 在 {} 中 · 找到 {} 项 ", s.query, root, crate::format::bytes(n as u64));
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(Style::new().fg(MINT))
            .title(Span::styled(title, Style::new().add_modifier(Modifier::BOLD)))
            .title_bottom(Line::from(format!(" {state} · {} ", tr("Enter 그 위치로 · Esc 닫기", "Enter go there · Esc close", "Enter その場所へ · Esc 閉じる", "Enter 前往 · Esc 关闭"))).right_aligned());
        let inner = block.inner(r);
        f.render_widget(block, r);
        let rows = inner.height as usize;
        self.find_rows = rows;
        if n == 0 {
            let msg = if s.done() { tr("찾은 항목이 없습니다", "Nothing found", "見つかりませんでした", "未找到任何项目") } else { tr("찾는 중…", "Searching…", "検索中…", "正在查找…") };
            f.render_widget(Paragraph::new(format!(" {msg}")).style(Style::new().fg(Color::DarkGray)), inner);
            return;
        }
        s.sel = s.sel.min(n - 1);
        if s.sel < s.off {
            s.off = s.sel;
        } else if rows > 0 && s.sel >= s.off + rows {
            s.off = s.sel + 1 - rows;
        }
        let q = crate::find::fold_query(&s.query);
        let w = inner.width as usize;
        let mut lines = Vec::with_capacity(rows);
        for (i, hit) in s.slice(s.off, rows).into_iter().enumerate() {
            let idx = s.off + i;
            let rel = hit.path.strip_prefix(&s.root).unwrap_or(&hit.path);
            let folder = rel.parent().map(|p| nfc(&p.to_string_lossy())).filter(|p| !p.is_empty());
            let name = nfc(&hit.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
            let selected = idx == s.sel;
            let base = if selected { Style::new().bg(ACCENT).fg(Color::White) } else { Style::new() };
            let name_style = if hit.is_dir { base.fg(if selected { Color::White } else { Color::LightBlue }).add_modifier(Modifier::BOLD) } else { base };
            let mut spans = vec![Span::styled(" ", base)];
            if let Some(folder) = folder {
                spans.push(Span::styled(format!("{folder}{}", std::path::MAIN_SEPARATOR), if selected { base } else { Style::new().fg(Color::DarkGray) }));
            }
            // The matching part of the name stands out.
            let chars: Vec<char> = name.chars().collect();
            match crate::find::match_range(&name, &q) {
                Some((a, b)) => {
                    spans.push(Span::styled(chars[..a].iter().collect::<String>(), name_style));
                    spans.push(Span::styled(chars[a..b].iter().collect::<String>(), name_style.fg(if selected { Color::Yellow } else { ORANGE }).add_modifier(Modifier::BOLD)));
                    spans.push(Span::styled(chars[b..].iter().collect::<String>(), name_style));
                }
                None => spans.push(Span::styled(name.clone(), name_style)),
            }
            if hit.is_dir {
                spans.push(Span::styled(std::path::MAIN_SEPARATOR_STR, name_style));
            }
            let used: usize = spans.iter().map(|sp| sp.content.width()).sum();
            if used > w {
                // Too long: show the end (the name), cut the folder part.
                let full: String = spans.iter().map(|sp| sp.content.as_ref()).collect();
                spans = vec![Span::styled(fit(&full, w), base)];
            } else {
                spans.push(Span::styled(" ".repeat(w - used), base));
            }
            let row = Rect { x: inner.x, y: inner.y + i as u16, width: inner.width, height: 1 };
            self.hits.choices.push((row, idx));
            lines.push(Line::from(spans));
        }
        f.render_widget(Paragraph::new(lines), inner);
    }

    fn draw_menu(&mut self, f: &mut Frame, area: Rect, title: &str, items: &[MenuItem], sel: usize, at: Option<(u16, u16)>) {
        let inner_w = items.iter().map(|i| i.label.width()).chain([title.width()]).max().unwrap_or(10) as u16 + 4;
        let width = inner_w.min(area.width.saturating_sub(2));
        let height = (items.len() as u16 + 2).min(area.height.saturating_sub(1));
        let r = match at {
            Some((x, y)) => Rect {
                x: x.min(area.right().saturating_sub(width)),
                y: y.min(area.bottom().saturating_sub(height)),
                width,
                height,
            },
            None => centered(area, width, height),
        };
        f.render_widget(Clear, r);
        let mut block = Block::bordered().border_type(BorderType::Rounded).border_style(Style::new().fg(Color::Cyan));
        if !title.is_empty() {
            block = block.title(Span::styled(format!(" {} ", nfc(title)), Style::new().add_modifier(Modifier::BOLD)));
        }
        let inner = block.inner(r);
        f.render_widget(block, r);
        let w = inner.width as usize;
        // On a short screen the list scrolls so the selected row stays visible.
        let rows = inner.height as usize;
        let top = if sel >= rows { sel + 1 - rows } else { 0 };
        let mut lines = Vec::new();
        for (i, it) in items.iter().enumerate().skip(top).take(rows) {
            let line = if it.label.is_empty() {
                Line::from(Span::styled("─".repeat(w), Style::new().fg(Color::DarkGray)))
            } else if !it.selectable() {
                Line::from(Span::styled(fit(&format!(" {}", it.label), w), Style::new().fg(Color::DarkGray)))
            } else {
                let st = if i == sel { Style::new().bg(ACCENT).fg(Color::White) } else { Style::new() };
                self.hits.choices.push((Rect { x: inner.x, y: inner.y + (i - top) as u16, width: inner.width, height: 1 }, i));
                Line::from(Span::styled(fit(&format!(" {}", nfc(&it.label)), w), st))
            };
            lines.push(line);
        }
        f.render_widget(Paragraph::new(lines), inner);
        self.hits.dialog = r;
    }
}

/// The name column never gets less than this before columns are added...
const NAME_FLOOR: usize = 12;
/// ...and a very long name does not hold back columns past this.
const NAME_CAP: usize = 32;
const OWNER_W: usize = 8;

/// Optional list columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Col {
    Size,
    Date,
    Mode,
    Owner,
    Group,
}

impl Col {
    /// From a `settings::Columns` name.
    fn from_name(name: &str) -> Col {
        match name {
            "size" => Col::Size,
            "date" => Col::Date,
            "mode" => Col::Mode,
            "group" => Col::Group,
            _ => Col::Owner,
        }
    }

    fn width(self) -> usize {
        match self {
            Col::Size => 8,
            Col::Date => crate::format::date_width(),
            Col::Mode => 10,
            Col::Owner | Col::Group => OWNER_W,
        }
    }

    /// `rel`: dates are shown as time ago.
    fn title(self, rel: bool) -> String {
        match self {
            Col::Size => right(tr("크기", "Size", "サイズ", "大小"), 8),
            Col::Date if rel => right(tr("지난 시간", "Age", "経過", "距今"), crate::format::date_width()),
            Col::Date => fit(tr("수정일", "Modified", "更新日", "修改日期"), crate::format::date_width()),
            Col::Mode => fit(tr("권한", "Mode", "権限", "权限"), 10),
            Col::Owner => fit(tr("소유자", "Owner", "所有者", "所有者"), OWNER_W),
            Col::Group => fit(tr("그룹", "Group", "グループ", "组"), OWNER_W),
        }
    }
}

/// The shell line that runs `path`, or None if it is not a program.
fn run_line(path: &Path, mode: u32) -> Option<String> {
    let s = path.to_string_lossy();
    if cfg!(windows) {
        if !mpp_sys::shell::safe_path(&s) {
            return None;
        }
        let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        let q = mpp_sys::shell::quote(&s);
        match ext.as_str() {
            "exe" | "com" | "bat" | "cmd" => Some(q),
            "ps1" => Some(format!("powershell -NoProfile -ExecutionPolicy Bypass -File {q}")),
            _ => None,
        }
    } else if mode & 0o111 != 0 {
        Some(mpp_sys::shell::quote(&s))
    } else {
        None
    }
}

/// Which of the columns turned on in settings fit in a pane `w` cells wide
/// whose longest name is `longest` cells: a column is added only while the
/// name keeps `longest` (clamped to NAME_FLOOR..=NAME_CAP) cells.
fn columns_for(w: usize, wanted: crate::settings::Columns, longest: usize) -> Vec<Col> {
    let min = longest.clamp(NAME_FLOOR, NAME_CAP);
    let mut on = Vec::new();
    let mut used = 2;
    // Which columns fit is decided in mpp's priority (size and date first);
    // they are then drawn in the order from settings (ls -l by default).
    for c in crate::settings::Columns::NAMES.map(Col::from_name) {
        if matches!(c, Col::Owner | Col::Group) && !mpp_sys::users::SHOW_OWNER {
            continue;
        }
        let want = match c {
            Col::Size => wanted.size,
            Col::Date => wanted.date,
            Col::Mode => wanted.mode,
            Col::Owner => wanted.owner,
            Col::Group => wanted.group,
        };
        if !want {
            continue;
        }
        if w >= used + c.width() + 1 + min {
            used += c.width() + 1;
            on.push(c);
        } else {
            break;
        }
    }
    on.sort_by_key(|c| wanted.order.iter().position(|n| Col::from_name(n) == *c));
    on
}

const INFO_OWNER: Color = Color::Indexed(179); // gold
const INFO_GROUP: Color = Color::Indexed(137); // tan
const INFO_SIZE: Color = Color::Indexed(114); // green
const INFO_DATE: Color = Color::Indexed(110); // sky blue

/// `drwxr-xr-x` with a color per kind of letter: type blue/cyan, r yellow,
/// w red, x green, s/t magenta, `-` dark.
fn mode_spans(mode: &str) -> Vec<Span<'static>> {
    mode.chars()
        .enumerate()
        .map(|(i, c)| {
            let fg = match (i, c) {
                (_, '-') => Color::DarkGray,
                (0, 'd') => Color::LightBlue,
                (0, 'l') => Color::Cyan,
                (0, _) => Color::LightMagenta,
                (_, 'r') => Color::Yellow,
                (_, 'w') => Color::LightRed,
                (_, 'x') => Color::LightGreen,
                _ => Color::LightMagenta, // s S t T
            };
            Span::styled(c.to_string(), Style::new().fg(fg))
        })
        .collect()
}

/// The info line under the panes: the active pane's cursor row, full path
/// first, then everything else.
/// `/Users/alice/Downloads/server.log  -rw-r--r-- alice staff  462,341 B  2026-12-20 22:20  읽기 전용`
/// When it does not fit, the middle of the path is cut so the details stay.
fn info_line(e: Option<&mpp_core::Entry>, me: u32, w: usize) -> Line<'static> {
    let quiet = Style::new().fg(Color::Gray);
    let Some(e) = e else { return Line::default() };
    // Each field its own color, so the line reads at a glance.
    let mut details = mode_spans(&e.mode_string());
    details.push(Span::raw(" "));
    if mpp_sys::users::SHOW_OWNER {
        let owner = mpp_sys::users::user_name(e.uid);
        // An owner other than you stands out.
        let ost = if e.uid != me { Style::new().fg(Color::LightMagenta).add_modifier(Modifier::BOLD) } else { Style::new().fg(INFO_OWNER) };
        details.push(Span::styled(owner, ost));
        details.push(Span::styled(format!(" {}", mpp_sys::users::group_name(e.gid)), Style::new().fg(INFO_GROUP)));
        details.push(Span::raw("  "));
    } else {
        details.push(Span::raw(" "));
    }
    if !e.is_dir() {
        details.push(Span::styled(crate::format::bytes(e.size), Style::new().fg(INFO_SIZE)));
        details.push(Span::styled(" B  ", quiet));
    }
    details.push(Span::styled(crate::format::full_time(e.modified), Style::new().fg(INFO_DATE)));
    if !mpp_sys::users::can_write(&e.path) {
        details.push(Span::styled(format!("  {}", tr("읽기 전용", "read-only", "読み取り専用", "只读")), Style::new().fg(Color::LightRed)));
    }
    if e.kind == EntryKind::Symlink || e.mode & 0o170000 == 0o120000 {
        if let Ok(t) = std::fs::read_link(&e.path) {
            details.push(Span::styled(format!("  → {}", nfc(&t.to_string_lossy())), Style::new().fg(Color::Cyan)));
        }
    }
    let mut path = nfc(&e.path.to_string_lossy());
    // Paths are written the OS's way (C:\a\b\ on Windows).
    if e.is_dir() {
        path.push(std::path::MAIN_SEPARATOR);
    }
    let dw: usize = details.iter().map(|s| s.content.width()).sum();
    // Keep at least 24 cells (or the whole path) for the path; the details
    // get the rest and are cut at the end if even that is not enough.
    let path_w = path.width().min(w.saturating_sub(dw + 3).max(24.min(path.width())));
    // The folders part of the path is quieter than the name itself.
    let shown = fit(&path, path_w);
    let name_st = Style::new().fg(if e.is_dir() { Color::LightBlue } else { Color::White }).add_modifier(Modifier::BOLD);
    let trimmed = shown.trim_end_matches(std::path::MAIN_SEPARATOR);
    let cut = trimmed.rfind(std::path::MAIN_SEPARATOR).map(|i| i + std::path::MAIN_SEPARATOR.len_utf8());
    let mut spans = vec![Span::raw(" ")];
    match cut {
        Some(i) if i < shown.len() => {
            spans.push(Span::styled(shown[..i].to_string(), Style::new().fg(Color::Gray)));
            spans.push(Span::styled(shown[i..].to_string(), name_st));
        }
        _ => spans.push(Span::styled(shown, name_st)),
    }
    spans.push(Span::raw("  "));
    spans.extend(details);
    let mut out = Vec::new();
    let mut left = w;
    for sp in spans {
        let cw = sp.content.width();
        if cw <= left {
            left -= cw;
            out.push(sp);
        } else {
            out.push(Span::styled(fit(&sp.content, left), sp.style));
            break;
        }
    }
    Line::from(out)
}

/// Split pasted text into words the way a shell would for dropped files:
/// spaces separate, backslash escapes, single and double quotes group.
///
/// On Windows `\` is the path separator, not an escape: terminals there drop
/// paths bare or in double quotes (`"C:\a b\f.txt"`).
pub fn split_shell_words(text: &str) -> Vec<String> {
    split_words(text, !cfg!(windows))
}

fn split_words(text: &str, backslash_escapes: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut has = false;
    let mut quote: Option<char> = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"'), '\\') | (None, '\\') if backslash_escapes => {
                if let Some(n) = chars.next() {
                    cur.push(n);
                    has = true;
                }
            }
            (Some(_), c) => cur.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                has = true;
            }
            (None, c) if c.is_whitespace() => {
                if has {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            (None, c) => {
                cur.push(c);
                has = true;
            }
        }
    }
    if has {
        out.push(cur);
    }
    out
}

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect { x: area.x + (area.width - w) / 2, y: area.y + (area.height - h) / 2, width: w, height: h }
}

fn names_preview(paths: &[PathBuf]) -> String {
    let mut v: Vec<String> = paths.iter().take(6).map(|p| nfc(&display_name(p))).collect();
    if paths.len() > 6 {
        v.push(trf!("외 {}개", "and {} more", "ほか {} 件", "还有 {} 项", paths.len() - 6));
    }
    v.join(", ")
}

#[cfg(test)]
thread_local! {
    /// Tests never touch the real pasteboard.
    static TEST_PASTEBOARD: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

#[cfg(test)]
fn copy_to_pasteboard(text: &str) {
    TEST_PASTEBOARD.with(|p| *p.borrow_mut() = text.to_string());
}

#[cfg(test)]
fn read_pasteboard() -> String {
    TEST_PASTEBOARD.with(|p| p.borrow().clone())
}

#[cfg(not(test))]
fn read_pasteboard() -> String {
    mpp_sys::clipboard::paste()
}

#[cfg(not(test))]
fn copy_to_pasteboard(text: &str) {
    mpp_sys::clipboard::copy(text)
}

/// The startup notice: logo, version, the keys to know.
fn draw_splash(f: &mut Frame, area: Rect, km: &Keymap) {
    let r = centered(area, 72, 16);
    f.render_widget(Clear, r);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(MINT))
        .style(Style::new().bg(Color::Indexed(17)).fg(Color::White));
    let inner = block.inner(r);
    f.render_widget(block, r);
    let m = Style::new().fg(Color::White).add_modifier(Modifier::BOLD);
    let p = Style::new().fg(MINT).add_modifier(Modifier::BOLD);
    let logo = [
        ("█▄ ▄█", " █▀▀▄ █▀▀▄"),
        ("█ ▀ █", " █▄▄▀ █▄▄▀"),
        ("█   █", " █    █   "),
    ];
    let mut lines = vec![Line::raw("")];
    for (a, b) in logo {
        lines.push(Line::from(vec![Span::raw("   "), Span::styled(a, m), Span::styled(b, p)]));
    }
    lines.push(Line::raw(""));
    lines.push(Line::from(vec![
        Span::styled("   mpp ", m),
        Span::raw(format!("v{} · {}", env!("CARGO_PKG_VERSION"), tr("키보드 중심 두 패널 파일 관리자", "keyboard-first two-pane file manager", "キーボード中心の 2 ペイン ファイルマネージャ", "以键盘为中心的双窗格文件管理器"))),
    ]));
    lines.push(Line::raw(""));
    // The keys shown are the current ones (the user may have changed them).
    let k = |a: Action, ko: &'static str, en: &'static str, ja: &'static str, zh: &'static str| {
        let l = km.label(a);
        if l.is_empty() { String::new() } else { format!("{l} {}", tr(ko, en, ja, zh)) }
    };
    let row = |items: Vec<String>| items.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
    use Command as K;
    for t in [
        row(vec![k(Action::Cmd(K::ToggleCheck), "체크", "check", "チェック", "勾选"), k(Action::Cmd(K::Copy), "복사", "copy", "コピー", "复制"), k(Action::Cmd(K::Move), "이동", "move", "移動", "移动"), k(Action::Cmd(K::StartFilter), "필터", "filter", "絞込", "筛选"), k(Action::Cmd(K::Find), "찾기", "find", "検索", "查找")]),
        row(vec![k(Action::Cmd(K::Open), "열기", "open", "開く", "打开"), k(Action::Cmd(K::OpenWith), "다른 앱으로", "open with", "アプリを選択", "打开方式"), k(Action::Cmd(K::Preview), "보기", "view", "表示", "查看"), k(Action::Cmd(K::Undo), "되돌리기", "undo", "元に戻す", "撤销")]),
        tr("클릭 커서 · Ctrl/⌥클릭 체크 · ⇧클릭 범위 · 오른쪽 클릭 메뉴", "click cursor · Ctrl/⌥-click check · ⇧-click range · right-click menu", "クリック カーソル · Ctrl/⌥クリック チェック · ⇧クリック 範囲 · 右クリック メニュー", "单击 光标 · Ctrl/⌥单击 勾选 · ⇧单击 范围 · 右键 菜单").to_string(),
        row(vec![k(Action::Settings, "설정", "settings", "設定", "设置"), k(Action::Cmd(K::Help), "도움말", "help", "ヘルプ", "帮助"), k(Action::Quit, "종료", "quit", "終了", "退出")]),
    ] {
        lines.push(Line::raw(format!("   {t}")));
    }
    lines.push(Line::raw(""));
    lines.push(Line::from(Span::styled(tr("아무 키나 누르면 닫힙니다", "Press any key to close", "何かキーを押すと閉じます", "按任意键关闭"), Style::new().fg(Color::Gray))).centered());
    f.render_widget(Paragraph::new(lines), inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::KeyEventKind;
    use ratatui::Terminal;
    use std::fs;

    fn app() -> (tempfile::TempDir, App) {
        let t = tempfile::tempdir().unwrap();
        let l = t.path().join("다운로드");
        let r = t.path().join("12월 장애");
        fs::create_dir_all(l.join("이전 자료")).unwrap();
        fs::create_dir(&r).unwrap();
        for n in ["결제-api.log", "결제-db.log", "결제-trace.zip", "결제-메모.md"] {
            fs::write(l.join(n), n).unwrap();
        }
        (t, App::new(State::new(l, r)))
    }

    fn render(a: &mut App) -> (Terminal<TestBackend>, String) {
        render_term(a, 140, 16)
    }

    fn render_at(a: &mut App, w: u16, h: u16) -> String {
        render_term(a, w, h).1
    }

    fn render_term(a: &mut App, w: u16, h: u16) -> (Terminal<TestBackend>, String) {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| a.draw(f)).unwrap();
        let buf = term.backend().buffer().clone();
        let mut s = String::new();
        for y in 0..buf.area.height {
            // A wide character fills two cells; skip the cell it covers.
            let mut skip = 0;
            for x in 0..buf.area.width {
                if skip > 0 {
                    skip -= 1;
                    continue;
                }
                let sym = buf[(x, y)].symbol();
                s.push_str(sym);
                skip = sym.width().saturating_sub(1);
            }
            s.push('\n');
        }
        (term, s)
    }

    fn key(a: &mut App, code: TK) {
        a.on_key(KeyEvent::new_with_kind(code, KeyModifiers::NONE, KeyEventKind::Press));
    }

    fn click(a: &mut App, x: u16, y: u16, mods: KeyModifiers, b: MouseButton) {
        a.on_mouse(MouseEvent { kind: MouseEventKind::Down(b), column: x, row: y, modifiers: mods });
    }

    #[test]
    fn settings_turn_columns_and_time_ago_on_and_off() {
        crate::i18n::set_lang(crate::i18n::Lang::En);
        let (_t, mut a) = app();
        let s = render_at(&mut a, 140, 16);
        assert!(s.contains("Modified") && s.contains("Size"));
        // Open settings, pick "[x] Size": the column goes, the menu stays on that row.
        key(&mut a, TK::Char('s'));
        let pick = |a: &mut App, want: &dyn Fn(&MenuAction) -> bool| {
            let Some(Dialog::Menu { items, sel, .. }) = &mut a.dialog else { panic!("no menu") };
            *sel = items.iter().position(|i| want(&i.action)).unwrap();
            let at = *sel;
            key(a, TK::Enter);
            at
        };
        let at = pick(&mut a, &|x| matches!(x, MenuAction::ToggleColumn("size")));
        assert!(!a.st.settings.columns.size);
        assert!(matches!(a.dialog, Some(Dialog::Menu { sel, .. }) if sel == at));
        // Time ago: the date column becomes "Age" with compact ages.
        pick(&mut a, &|x| matches!(x, MenuAction::RelativeDates(true)));
        assert!(a.st.settings.relative_dates);
        key(&mut a, TK::Esc);
        let s = render_at(&mut a, 140, 16);
        assert!(!s.contains("Size") && !s.contains("Modified") && s.contains("Age"), "{s}");
        let row = s.lines().find(|l| l.contains("결제-api.log")).unwrap();
        assert!(row.split_whitespace().any(|w| w.ends_with('s') && w.starts_with(|c: char| c.is_ascii_digit())), "{row}");
        // And back.
        key(&mut a, TK::Char('s'));
        pick(&mut a, &|x| matches!(x, MenuAction::RelativeDates(false)));
        pick(&mut a, &|x| matches!(x, MenuAction::ToggleColumn("size")));
        key(&mut a, TK::Esc);
        let s = render_at(&mut a, 140, 16);
        assert!(s.contains("Modified") && s.contains("Size"));
    }

    #[test]
    fn settings_say_which_columns_have_no_room() {
        crate::i18n::set_lang(crate::i18n::Lang::En);
        let (_t, mut a) = app();
        let label = |a: &App, name: &str| match &a.dialog {
            Some(Dialog::Menu { items, .. }) => items.iter().find(|i| matches!(i.action, MenuAction::ToggleColumn(n) if n == name)).map(|i| i.label.clone()).unwrap(),
            _ => panic!("no menu"),
        };
        // Two 30-cell panes: only size fits; mode is on but has no room.
        render_at(&mut a, 60, 16);
        key(&mut a, TK::Char('s'));
        assert!(label(&a, "mode").contains("(no room)"));
        assert!(!label(&a, "size").contains("(no room)"));
        key(&mut a, TK::Esc);
        // Wide: every column is drawn, no notes.
        render_at(&mut a, 200, 16);
        key(&mut a, TK::Char('s'));
        assert!(!label(&a, "mode").contains("(no room)"));
    }

    #[test]
    fn shift_arrows_reorder_columns_in_settings() {
        crate::i18n::set_lang(crate::i18n::Lang::En);
        let (_t, mut a) = app();
        key(&mut a, TK::Char('s'));
        // The default is the ls -l order. Select "Mode" (the first column)
        // and move it down twice.
        assert_eq!(a.st.settings.columns.order, ["mode", "owner", "group", "size", "date"]);
        if let Some(Dialog::Menu { items, sel, .. }) = &mut a.dialog {
            *sel = items.iter().position(|i| matches!(i.action, MenuAction::ToggleColumn("mode"))).unwrap();
        }
        let shift = |a: &mut App, code| a.on_key(KeyEvent::new(code, KeyModifiers::SHIFT));
        shift(&mut a, TK::Down);
        shift(&mut a, TK::Down);
        // It swaps with the rows shown: Windows has no owner or group rows.
        let moved = if mpp_sys::users::SHOW_OWNER { ["owner", "group", "mode", "size", "date"] } else { ["size", "owner", "group", "date", "mode"] };
        assert_eq!(a.st.settings.columns.order, moved);
        // The selection followed the moved column.
        let Some(Dialog::Menu { items, sel, .. }) = &a.dialog else { panic!() };
        assert!(matches!(items[*sel].action, MenuAction::ToggleColumn("mode")));
        // ⇧↑ at the top of the list, or on a non-column row, does nothing.
        shift(&mut a, TK::Up);
        shift(&mut a, TK::Up);
        shift(&mut a, TK::Up);
        assert_eq!(a.st.settings.columns.order, ["mode", "owner", "group", "size", "date"]);
        // Columns are drawn in the new order.
        let mut b = crate::settings::Columns::default();
        b.swap("size", "date");
        a.st.settings.columns = b;
        key(&mut a, TK::Esc);
        let s = render_at(&mut a, 200, 16);
        let head = s.lines().find(|l| l.contains("Modified")).unwrap();
        assert!(head.find("Modified").unwrap() < head.find("Size").unwrap(), "{head}");
    }

    #[test]
    fn three_gives_the_active_pane_two_thirds() {
        crate::i18n::set_lang(crate::i18n::Lang::En);
        let (_t, mut a) = app();
        // Where the right pane's path header starts on screen row 0.
        let split = |a: &mut App| {
            render_at(a, 120, 12);
            a.hits.header[1].x
        };
        assert_eq!(split(&mut a), 60);
        key(&mut a, TK::Char('3'));
        assert_eq!(split(&mut a), 80);
        // Tab: the right pane is active now, and wide.
        key(&mut a, TK::Tab);
        assert_eq!(split(&mut a), 40);
        key(&mut a, TK::Char('1'));
        assert!(a.st.one_pane);
        key(&mut a, TK::Char('2'));
        assert_eq!(split(&mut a), 60);
    }

    #[test]
    fn space_opens_the_built_in_viewer() {
        crate::i18n::set_lang(crate::i18n::Lang::En);
        let (t, mut a) = app();
        a.st.settings.editor = None;
        let dl = t.path().join("다운로드");
        fs::write(dl.join("app.yaml"), "name: demo\nport: 8080\n").unwrap();
        a.st.reload_all();
        let r = (0..a.st.pane().len()).find(|&i| a.st.pane().entry(i).unwrap().name == "app.yaml").unwrap();
        a.st.set_cursor(a.st.active, r);
        key(&mut a, TK::Char(' '));
        assert!(a.viewer.is_some());
        let s = render_at(&mut a, 80, 10);
        assert!(s.lines().next().unwrap().contains("YAML"), "{s}");
        assert!(s.contains("1 name: demo"), "{s}");
        // Keys go to the viewer (j scrolls, it does not move the list), q closes it.
        key(&mut a, TK::Char('q'));
        assert!(a.viewer.is_none());
        // e edits straight from the list: the editor from settings runs in the terminal.
        a.st.settings.editor = Some(Editor::Command("myedit".into()));
        key(&mut a, TK::Char('e'));
        let line = a.run_external.take().unwrap();
        assert!(line.starts_with("myedit ") && line.contains("app.yaml"), "{line}");
        let s = render_at(&mut a, 80, 10);
        assert!(s.contains("app.yaml"), "{s}");
    }

    #[test]
    #[cfg(unix)]
    fn x_runs_executables_only() {
        use std::os::unix::fs::PermissionsExt;
        crate::i18n::set_lang(crate::i18n::Lang::En);
        let (t, mut a) = app();
        let dl = t.path().join("다운로드");
        let script = dl.join("a-run.sh");
        fs::write(&script, "#!/bin/sh\necho hi\n").unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        a.st.reload_all();
        let row = |a: &App, n: &str| (0..a.st.pane().len()).find(|&i| a.st.pane().entry(i).unwrap().name == n).unwrap();
        // An executable: run it, then wait for Enter.
        let r = row(&a, "a-run.sh");
        a.st.set_cursor(a.st.active, r);
        key(&mut a, TK::Char('x'));
        assert_eq!(a.run_external.as_deref(), Some(mpp_sys::shell::quote(&script.to_string_lossy()).as_str()));
        assert!(a.pause_after);
        a.run_external = None;
        a.pause_after = false;
        // Not executable, or a folder: a message, nothing runs.
        let r = row(&a, "결제-api.log");
        a.st.set_cursor(a.st.active, r);
        key(&mut a, TK::Char('x'));
        assert!(a.run_external.is_none() && a.st.message.contains("not executable"), "{}", a.st.message);
        let r = row(&a, "이전 자료");
        a.st.set_cursor(a.st.active, r);
        key(&mut a, TK::Char('x'));
        assert!(a.run_external.is_none() && a.st.message.contains("folder"));
    }

    #[test]
    fn info_line_colors_each_field() {
        let (_t, a) = app();
        let p = a.st.pane();
        let e = (0..p.len()).filter_map(|i| p.entry(i)).find(|e| e.name == "결제-api.log").unwrap();
        let line = info_line(Some(e), mpp_sys::users::current_uid(), 200);
        let fg = |text: &str| line.spans.iter().find(|s| s.content == text).and_then(|s| s.style.fg);
        // The file name is bright, its folders quieter.
        assert_eq!(fg("결제-api.log"), Some(Color::White));
        let folders = line.spans.iter().find(|s| s.content.ends_with(std::path::MAIN_SEPARATOR)).unwrap();
        assert_eq!(folders.style.fg, Some(Color::Gray));
        // Mode letters by kind; size and date in their own colors.
        assert_eq!(fg("r"), Some(Color::Yellow));
        assert_eq!(fg("w"), Some(Color::LightRed));
        assert_eq!(fg(&crate::format::bytes(e.size)), Some(INFO_SIZE));
        assert_eq!(fg(&crate::format::full_time(e.modified)), Some(INFO_DATE));
    }

    #[test]
    fn long_menus_scroll_to_the_selection() {
        crate::i18n::set_lang(crate::i18n::Lang::En);
        let (_t, mut a) = app();
        key(&mut a, TK::Char('s'));
        // Select the last item on a 16-row screen: it must be drawn and clickable.
        if let Some(Dialog::Menu { items, sel, .. }) = &mut a.dialog {
            *sel = items.iter().rposition(MenuItem::selectable).unwrap();
        }
        let s = render_at(&mut a, 100, 16);
        assert!(s.contains("Edit keys"), "{s}");
        let last = match &a.dialog {
            Some(Dialog::Menu { sel, .. }) => *sel,
            _ => unreachable!(),
        };
        assert!(a.hits.choices.iter().any(|(_, i)| *i == last));
    }

    #[test]
    fn empty_trash_asks_with_cancel_first() {
        crate::i18n::set_lang(crate::i18n::Lang::En);
        let (_t, mut a) = app();
        // Plain Delete still moves to the Trash (after asking).
        key(&mut a, TK::Delete);
        assert!(matches!(a.dialog, Some(Dialog::Trash { .. })));
        key(&mut a, TK::Esc);
        a.on_key(KeyEvent::new(TK::Delete, KeyModifiers::SHIFT));
        assert!(matches!(a.dialog, Some(Dialog::EmptyTrash { sel: 1 })));
        let s = render_at(&mut a, 140, 16);
        assert!(s.contains("Empty the Trash?") && s.contains("cannot be undone"), "{s}");
        // Enter on the preselected Cancel closes it.
        key(&mut a, TK::Enter);
        assert!(a.dialog.is_none());
        // Choosing "Empty Trash" reaches the OS call, which test builds
        // refuse, so the real Trash is never touched here.
        a.on_key(KeyEvent::new(TK::Delete, KeyModifiers::SHIFT));
        key(&mut a, TK::Left);
        key(&mut a, TK::Enter);
        assert!(matches!(&a.dialog, Some(Dialog::Alert { body, .. }) if body.contains("not in tests")));
    }

    #[test]
    fn older_dates_are_a_shade_quieter() {
        crate::i18n::set_lang(crate::i18n::Lang::En);
        let (t, mut a) = app();
        let dl = t.path().join("다운로드");
        let old = fs::File::options().write(true).open(dl.join("결제-db.log")).unwrap();
        old.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_500_000_000)).unwrap();
        a.st.reload_all();
        let (term, s) = render_term(&mut a, 140, 16);
        let buf = term.backend().buffer();
        // The fg of the first digit of the date on the row naming `name`.
        let date_fg = |name: &str| {
            let y = s.lines().position(|l| l.contains(name)).unwrap() as u16;
            let x = (0..buf.area.width).find(|&x| buf[(x, y)].symbol() == "/" ).unwrap() - 2;
            buf[(x, y)].fg
        };
        assert_eq!(date_fg("결제-db.log"), Color::Gray);
        assert_ne!(date_fg("결제-api.log"), Color::Gray);
    }

    #[test]
    fn draws_headers_rows_status_and_bar() {
        crate::i18n::set_lang(crate::i18n::Lang::Ko);
        let (_t, mut a) = app();
        key(&mut a, TK::Down);
        key(&mut a, TK::Char('m'));
        let (_, s) = render(&mut a);
        assert!(s.contains("다운로드") && s.contains("12월 장애"), "{s}");
        assert!(s.contains("이전 자료/"), "{s}");
        assert!(s.contains("✓ 결제-api.log"), "{s}");
        assert!(s.contains("1개 체크"), "{s}");
        assert!(s.contains("←상위") && s.contains("→하위") && s.contains("Q종료"), "{s}");
    }

    #[test]
    fn every_language_draws_its_own_words() {
        use crate::i18n::{set_lang, Lang};
        for (l, check, quit, date, help) in [
            (Lang::En, "1 checked", "QQuit", "Modified", "mpp keys and mouse"),
            (Lang::Ko, "1개 체크", "Q종료", "수정일", "mpp 키와 마우스"),
            (Lang::Ja, "1 件チェック", "Q終了", "更新日", "mpp のキーとマウス"),
            (Lang::Zh, "已勾选 1 项", "Q退出", "修改日期", "mpp 按键与鼠标"),
        ] {
            set_lang(l);
            let (_t, mut a) = app();
            key(&mut a, TK::Down);
            key(&mut a, TK::Char('m'));
            let (_, s) = render(&mut a);
            assert!(s.contains(check) && s.contains(quit) && s.contains(date), "{l:?}\n{s}");
            key(&mut a, TK::Char('?'));
            let (_, s) = render(&mut a);
            assert!(s.contains(help), "{l:?}\n{s}");
        }
        set_lang(Lang::En);
    }

    #[test]
    fn rebound_keys_work_everywhere() {
        crate::i18n::set_lang(crate::i18n::Lang::Ko);
        let (_t, mut a) = app();
        a.keymap = crate::keymap::Keymap::from_text("copy = ctrl-c, cmd-c\nquit = q\ninput.paste = ctrl-v, cmd-v, ctrl-y\n").0;
        // The bar shows the new key; c alone no longer copies.
        let (_, s) = render(&mut a);
        assert!(s.contains("Ctrl-C복사"), "{s}");
        key(&mut a, TK::Down);
        key(&mut a, TK::Char('c'));
        assert!(a.dialog.is_none());
        a.on_key(KeyEvent::new(TK::Char('c'), KeyModifiers::CONTROL));
        assert!(matches!(a.dialog, Some(Dialog::Confirm { .. })), "Ctrl-C copies files now, not quit");
        assert!(!a.quit);
        key(&mut a, TK::Esc);
        // ⌘C (a terminal that passes ⌘) does the same.
        a.on_key(KeyEvent::new(TK::Char('c'), KeyModifiers::SUPER));
        assert!(matches!(a.dialog, Some(Dialog::Confirm { .. })));
        key(&mut a, TK::Esc);
        // Input line: ⌘C copies, Ctrl-Y (added) pastes, ⌘V too.
        key(&mut a, TK::Char('g'));
        let path = a.input_text();
        a.on_key(KeyEvent::new(TK::Char('c'), KeyModifiers::SUPER));
        assert_eq!(TEST_PASTEBOARD.with(|p| p.borrow().clone()), path);
        a.on_key(KeyEvent::new(TK::Char('u'), KeyModifiers::CONTROL)); // clear
        assert_eq!(a.input_text(), "");
        a.on_key(KeyEvent::new(TK::Char('y'), KeyModifiers::CONTROL));
        assert_eq!(a.input_text(), path);
        a.on_key(KeyEvent::new(TK::Char('v'), KeyModifiers::SUPER));
        assert_eq!(a.input_text(), format!("{path}{path}"), "⌘V must not type a 'v'");
        // The help screen lists the current keys.
        key(&mut a, TK::Esc);
        key(&mut a, TK::Char('?'));
        let (_, s) = render_term(&mut a, 140, 60);
        assert!(s.contains("Ctrl-C ⌘C") && s.contains("반대편으로 복사"), "{s}");
    }

    #[test]
    fn korean_input_keys_and_filter_line() {
        crate::i18n::set_lang(crate::i18n::Lang::Ko);
        let (_t, mut a) = app();
        key(&mut a, TK::Char('/'));
        for c in "결제".chars() {
            key(&mut a, TK::Char(c));
        }
        assert_eq!(a.st.pane().item_count(), 4);
        key(&mut a, TK::Enter);
        key(&mut a, TK::Char('ㅡ')); // M with the Korean input source on
        assert_eq!(a.st.pane().checked_count(), 1);
        let (_, s) = render(&mut a);
        assert!(s.contains("필터 ‘결제’"), "{s}");
    }

    #[test]
    fn rename_input_shows_decomposed_korean_names_composed() {
        let (t, _) = app();
        let dir = t.path().join("다운로드");
        let nfd: String = "39. 컨설팅.txt".nfd().collect();
        fs::write(dir.join(&nfd), "x").unwrap();
        let mut a = App::new(State::new(dir.clone(), t.path().to_path_buf()));
        a.splash = false;
        while a.st.pane().entry(a.st.pane().cursor()).is_some_and(|e| e.name != nfd) {
            key(&mut a, TK::Down);
        }
        key(&mut a, TK::Char('r'));
        let shown: String = a.input.iter().collect();
        assert_eq!(shown, "39. 컨설팅.txt");
        // The stem (without .txt) is selected, counted in composed chars.
        assert_eq!(a.input_sel, Some((0, "39. 컨설팅".chars().count())));
        let (_, s) = render(&mut a);
        assert!(s.contains("39. 컨설팅.txt"), "{s}");
        // Enter without changes: nothing is renamed and nothing fails.
        key(&mut a, TK::Enter);
        assert!(!a.st.message.contains("실패"), "{}", a.st.message);
        assert!(dir.join(&nfd).exists());
        // A real change keeps working.
        key(&mut a, TK::Char('r'));
        for _ in 0.."39. 컨설팅".chars().count() {
            key(&mut a, TK::Backspace);
        }
        a.input.splice(0..0, "40. 자문".chars());
        a.input_cursor = 0;
        a.input_sel = None;
        key(&mut a, TK::Enter);
        assert!(dir.join("40. 자문.txt").exists(), "{}", a.st.message);
    }

    #[test]
    fn find_by_part_of_a_name_and_jump_there() {
        crate::i18n::set_lang(crate::i18n::Lang::Ko);
        let (t, mut a) = app();
        let base = t.path().join("다운로드");
        fs::create_dir_all(base.join("이전 자료/2023")).unwrap();
        fs::write(base.join("이전 자료/2023/결제-old.log"), "x").unwrap();
        key(&mut a, TK::Char('f'));
        for c in "old".chars() {
            key(&mut a, TK::Char(c));
        }
        key(&mut a, TK::Enter);
        assert!(matches!(a.dialog, Some(Dialog::Find)));
        a.find.as_ref().unwrap().wait();
        let (_, s) = render(&mut a);
        let rel = ["이전 자료", "2023", "결제-old.log"].join(std::path::MAIN_SEPARATOR_STR);
        assert!(s.contains("찾기 ‘old’") && s.contains(&rel) && s.contains("완료"), "{s}");
        key(&mut a, TK::Enter);
        assert!(a.dialog.is_none());
        assert_eq!(a.st.pane().dir(), base.join("이전 자료/2023"));
        assert_eq!(a.st.pane().cursor_entry().unwrap().name, "결제-old.log");
        // f again offers the last text; Esc on an empty result closes.
        key(&mut a, TK::Char('f'));
        assert_eq!(a.input_text(), "old");
        a.input = "없는이름".chars().collect();
        key(&mut a, TK::Enter);
        a.find.as_ref().unwrap().wait();
        let (_, s) = render(&mut a);
        assert!(s.contains("찾은 항목이 없습니다"), "{s}");
        key(&mut a, TK::Esc);
        assert!(a.dialog.is_none());
    }

    #[test]
    fn click_the_header_to_edit_copy_and_paste_the_path() {
        crate::i18n::set_lang(crate::i18n::Lang::Ko);
        let (t, mut a) = app();
        let right = t.path().join("12월 장애");
        render(&mut a);
        // Click the right pane's header: it becomes active and editable,
        // showing the full path, all selected.
        let h = a.hits.header[1];
        click(&mut a, h.x + 3, h.y, KeyModifiers::NONE, MouseButton::Left);
        assert_eq!(a.st.active, 1);
        assert_eq!(a.st.input, Some(InputKind::Path));
        assert_eq!(a.input_text(), right.display().to_string());
        let (_, s) = render(&mut a);
        assert!(s.contains("경로 편집: Enter 이동"), "{s}");
        // Ctrl-C copies it.
        a.on_key(KeyEvent::new(TK::Char('c'), KeyModifiers::CONTROL));
        assert_eq!(TEST_PASTEBOARD.with(|p| p.borrow().clone()), right.display().to_string());
        assert_eq!(a.st.input, Some(InputKind::Path), "still editing");
        // Paste a folder dropped from Finder (shell-escaped) over the selection.
        let target = t.path().join("다운로드").join("이전 자료");
        a.on_paste(&format!("{} ", dropped(&target)));
        assert_eq!(a.input_text(), target.display().to_string());
        key(&mut a, TK::Enter);
        assert_eq!(a.st.panes[1].dir(), target);
        assert!(a.st.input.is_none());
        // Edit by hand: click in the header to place the cursor, type, Enter.
        render(&mut a);
        let h = a.hits.header[1];
        click(&mut a, h.x + 3, h.y, KeyModifiers::NONE, MouseButton::Left);
        key(&mut a, TK::End);
        for _ in 0.."/이전 자료".chars().count() {
            key(&mut a, TK::Backspace);
        }
        key(&mut a, TK::Enter);
        assert_eq!(a.st.panes[1].dir(), t.path().join("다운로드"));
        // A path that does not exist says so and stays put.
        click(&mut a, h.x + 3, h.y, KeyModifiers::NONE, MouseButton::Left);
        a.input = "/없는/경로".chars().collect();
        key(&mut a, TK::Enter);
        assert_eq!(a.st.panes[1].dir(), t.path().join("다운로드"));
        assert!(a.st.message.contains("경로가 없습니다"), "{}", a.st.message);
    }

    #[test]
    fn mouse_click_ctrl_shift_and_double_click() {
        let (_t, mut a) = app();
        render(&mut a);
        let list = a.hits.list[0];
        click(&mut a, list.x + 5, list.y + 1, KeyModifiers::NONE, MouseButton::Left);
        assert_eq!(a.st.pane().cursor(), 1);
        click(&mut a, list.x + 5, list.y + 3, KeyModifiers::SHIFT, MouseButton::Left);
        assert_eq!(a.st.pane().checked_count(), 3);
        // ⇧-click again on a checked row unchecks the range.
        click(&mut a, list.x + 5, list.y + 3, KeyModifiers::SHIFT, MouseButton::Left);
        assert_eq!(a.st.pane().checked_count(), 0);
        click(&mut a, list.x, list.y + 2, KeyModifiers::NONE, MouseButton::Left); // ✓ column
        assert_eq!(a.st.pane().checked_count(), 1);
        click(&mut a, list.x + 5, list.y + 4, KeyModifiers::CONTROL, MouseButton::Left);
        assert_eq!(a.st.pane().checked_count(), 2);
        // Double-click on the folder enters it.
        click(&mut a, list.x + 5, list.y, KeyModifiers::NONE, MouseButton::Left);
        click(&mut a, list.x + 5, list.y, KeyModifiers::NONE, MouseButton::Left);
        assert!(a.st.pane().dir().ends_with("이전 자료"));
    }

    #[test]
    fn clicking_the_bar_runs_commands() {
        let (_t, mut a) = app();
        render(&mut a);
        let at = |a: &App, act: BarAction| a.hits.bar.iter().find(|(_, x)| *x == act).map(|(r, _)| *r).unwrap();
        let r = at(&a, BarAction::Cmd(Command::EnterDir));
        click(&mut a, r.x, r.y, KeyModifiers::NONE, MouseButton::Left);
        assert!(a.st.pane().dir().ends_with("이전 자료"));
        let r = at(&a, BarAction::Cmd(Command::Parent));
        click(&mut a, r.x + 1, r.y, KeyModifiers::NONE, MouseButton::Left);
        assert!(a.st.pane().dir().ends_with("다운로드"));
        let r = at(&a, BarAction::Quit);
        click(&mut a, r.x, r.y, KeyModifiers::NONE, MouseButton::Left);
        assert!(a.quit);
    }

    #[test]
    fn move_with_confirm_dialog_by_keys_and_mouse() {
        let (_t, mut a) = app();
        key(&mut a, TK::Down);
        key(&mut a, TK::Char('v'));
        assert!(matches!(a.dialog, Some(Dialog::Confirm { .. })));
        // Esc cancels: nothing moved.
        key(&mut a, TK::Esc);
        assert_eq!(a.st.panes[1].item_count(), 0);
        key(&mut a, TK::Char('v'));
        render(&mut a);
        let (r, _) = a.hits.choices[0];
        click(&mut a, r.x, r.y, KeyModifiers::NONE, MouseButton::Left);
        assert_eq!(a.st.panes[1].item_count(), 1);
        // u undoes.
        key(&mut a, TK::Char('u'));
        assert_eq!(a.st.panes[1].item_count(), 0);
    }

    #[test]
    fn right_click_menu_and_settings_language() {
        let (_t, mut a) = app();
        render(&mut a);
        let list = a.hits.list[0];
        click(&mut a, list.x + 5, list.y + 2, KeyModifiers::NONE, MouseButton::Right);
        let Some(Dialog::Menu { items, .. }) = &a.dialog else { panic!("menu") };
        assert!(items.iter().any(|i| matches!(i.action, MenuAction::Cmd(Command::Rename))));
        key(&mut a, TK::Esc);
        key(&mut a, TK::Char('s'));
        let Some(Dialog::Menu { items, .. }) = &a.dialog else { panic!("settings") };
        let en = items.iter().position(|i| matches!(i.action, MenuAction::Lang(Lang::En))).unwrap();
        let action = items[en].action.clone();
        // Activate without saving to the real settings file.
        a.dialog = None;
        if let MenuAction::Lang(l) = action {
            a.st.set_language(l);
        }
        let (_, s) = render(&mut a);
        i18n::set_lang(Lang::Ko);
        assert!(s.contains("Name") && s.contains("Quit"), "{s}");
    }

    #[test]
    fn splash_swallows_the_first_key() {
        crate::i18n::set_lang(crate::i18n::Lang::Ko);
        let (_t, mut a) = app();
        a.splash = true;
        let (_, s) = render(&mut a);
        assert!(s.contains("아무 키나 누르면 닫힙니다"), "{s}");
        // No timer: it is still there however long it waits.
        let (_, s) = render(&mut a);
        assert!(a.splash_visible() && s.contains("아무 키나 누르면 닫힙니다"), "{s}");
        key(&mut a, TK::Char('m'));
        assert!(!a.splash_visible());
        assert_eq!(a.st.pane().checked_count(), 0, "the key only closed the notice");
    }

    /// `MPP_PREVIEW_DIR=<dir> cargo test -p mpp preview_screen -- --ignored --nocapture`
    /// prints the screen for a folder (development aid).
    #[test]
    #[ignore]
    fn preview_screen() {
        let dir = PathBuf::from(std::env::var("MPP_PREVIEW_DIR").expect("MPP_PREVIEW_DIR"));
        let right = dir.parent().unwrap().to_path_buf();
        let mut a = App::new(State::new(dir, right));
        if std::env::var("MPP_PREVIEW_EN").is_ok() {
            i18n::set_lang(Lang::En);
        }
        key(&mut a, TK::Down);
        key(&mut a, TK::Char('m'));
        key(&mut a, TK::Char('m'));
        let width: u16 = std::env::var("MPP_PREVIEW_W").ok().and_then(|v| v.parse().ok()).unwrap_or(110);
        if std::env::var("MPP_PREVIEW_ONE").is_ok() {
            key(&mut a, TK::Char('1'));
        }
        let mut term = Terminal::new(TestBackend::new(width, 24)).unwrap();
        if std::env::var("MPP_PREVIEW_HELP").is_ok() {
            println!("{}\n{}", a.keymap.help(), i18n::mouse_help());
            return;
        }
        if std::env::var("MPP_PREVIEW_EDIT").is_ok() {
            key(&mut a, TK::Char('g'));
            key(&mut a, TK::End);
        }
        if let Ok(q) = std::env::var("MPP_PREVIEW_FIND") {
            key(&mut a, TK::Char('f'));
            a.input = q.chars().collect();
            key(&mut a, TK::Enter);
            a.find.as_ref().unwrap().wait();
            key(&mut a, TK::Down);
            term.draw(|f| a.draw(f)).unwrap();
            let buf = term.backend().buffer().clone();
            println!("----- find");
            for y in 0..buf.area.height {
                let mut line = String::new();
                let mut skip = 0;
                for x in 0..buf.area.width {
                    if skip > 0 {
                        skip -= 1;
                        continue;
                    }
                    let sym = buf[(x, y)].symbol();
                    line.push_str(sym);
                    skip = sym.width().saturating_sub(1);
                }
                println!("{}", line.trim_end());
            }
            return;
        }
        for step in ["main", "dialog", "help"] {
            match step {
                "dialog" => key(&mut a, TK::Char('c')),
                "help" => {
                    a.dialog = None;
                    a.splash = true;
                }
                _ => {}
            }
            term.draw(|f| a.draw(f)).unwrap();
            let buf = term.backend().buffer().clone();
            println!("----- {step}");
            for y in 0..buf.area.height {
                let mut line = String::new();
                let mut skip = 0;
                for x in 0..buf.area.width {
                    if skip > 0 {
                        skip -= 1;
                        continue;
                    }
                    let sym = buf[(x, y)].symbol();
                    line.push_str(sym);
                    skip = sym.width().saturating_sub(1);
                }
                println!("{}", line.trim_end());
            }
        }
    }

    #[test]
    fn mode_and_owner_columns_only_when_wide() {
        crate::i18n::set_lang(crate::i18n::Lang::Ko);
        let all = crate::settings::Columns::default();
        // Drawn in ls -l order, but picked by priority: size and date first,
        // then mode, owner, group.
        let four = if mpp_sys::users::SHOW_OWNER { vec![Col::Mode, Col::Owner, Col::Size, Col::Date] } else { vec![Col::Mode, Col::Size, Col::Date] };
        let every = if mpp_sys::users::SHOW_OWNER { vec![Col::Mode, Col::Owner, Col::Group, Col::Size, Col::Date] } else { vec![Col::Mode, Col::Size, Col::Date] };
        // Name 20 cells: 2 + 20 + size 9 + date 12 + mode 11 + owner 9 + group 9.
        assert_eq!(columns_for(30, all, 20), vec![]);
        assert_eq!(columns_for(43, all, 20), vec![Col::Size, Col::Date]);
        assert_eq!(columns_for(54, all, 20), vec![Col::Mode, Col::Size, Col::Date]);
        assert_eq!(columns_for(63, all, 20), four);
        assert_eq!(columns_for(72, all, 20), every);
        // Short names leave room for all but the group in a ~60-cell pane;
        // the name never shrinks below NAME_FLOOR.
        assert_eq!(columns_for(60, all, 5), four);
        assert_eq!(columns_for(60, all, 5), columns_for(60, all, NAME_FLOOR));
        // A very long name does not hold back columns past NAME_CAP.
        assert_eq!(columns_for(120, all, 200), every);
        // Columns turned off in settings are skipped; the rest still fit by width.
        let no_size_mode = crate::settings::Columns { size: false, mode: false, ..all };
        assert_eq!(columns_for(40, no_size_mode, 20), vec![Col::Date]);
        let owner = if mpp_sys::users::SHOW_OWNER { vec![Col::Owner, Col::Group, Col::Date] } else { vec![Col::Date] };
        assert_eq!(columns_for(90, no_size_mode, 20), owner);
        let (_t, mut a) = app();
        let me = mpp_sys::users::user_name(mpp_sys::users::current_uid());
        // Two 30-cell panes: no room for the mode column...
        let s = render_at(&mut a, 60, 16);
        assert!(!s.contains("권한"), "{s}");
        // ...two 50-cell panes with short names: it fits. The info line has
        // it all, for the active pane only, starting with the full path.
        // The folder's mode depends on the umask.
        let mode = a.st.pane().entry(a.st.pane().cursor()).unwrap().mode_string();
        let s = render_at(&mut a, 100, 16);
        assert!(s.contains("권한"), "{s}");
        let info: Vec<&str> = s.lines().filter(|l| l.contains(&format!("  {mode}"))).collect();
        assert!(!info.is_empty(), "{s}");
        // The info line, not the folder's list row (which also shows the mode).
        let sep = std::path::MAIN_SEPARATOR;
        let info: Vec<&str> = info.into_iter().filter(|l| l.contains(&format!("{sep}이전 자료{sep}"))).collect();
        assert_eq!(info.len(), 1, "{s}");
        let owner = if mpp_sys::users::SHOW_OWNER { format!(" {me} ") } else { "  ".into() };
        assert!(info[0].contains(&format!("{sep}이전 자료{sep}  {mode}{owner}")), "{s}");
        // Wide enough: the whole path, from the root.
        let path = a.st.pane().entry(a.st.pane().cursor()).unwrap().path.clone();
        let s = render_at(&mut a, 240, 16);
        assert!(s.lines().any(|l| l.starts_with(&format!(" {}{sep}  {mode}{owner}", path.display()))), "{s}");
        // A narrow screen cuts the middle of the path, not the details.
        let s = render_at(&mut a, 60, 16);
        let info = s.lines().find(|l| l.contains(&mode)).unwrap();
        assert!(info.contains('…') && info.contains(&me), "{s}");
        // One pane, 100 cells: mode and owner columns appear.
        key(&mut a, TK::Char('1'));
        let s = render_at(&mut a, 100, 16);
        assert!(s.contains("권한") && (s.contains("소유자") || !mpp_sys::users::SHOW_OWNER), "{s}");
    }

    /// A path as the terminal pastes a dropped file: shell-escaped on
    /// macOS and Linux, double-quoted on Windows.
    fn dropped(p: &std::path::Path) -> String {
        let s = p.display().to_string();
        if cfg!(windows) {
            format!("\"{s}\"")
        } else {
            s.replace(' ', "\\ ")
        }
    }

    #[test]
    fn dropped_finder_paths_become_a_copy() {
        let (t, mut a) = app();
        let src = t.path().join("밖 파일.txt");
        fs::write(&src, "x").unwrap();
        // Finder drops paths shell-escaped.
        a.on_paste(&format!("{} ", dropped(&src)));
        assert!(matches!(&a.dialog, Some(Dialog::Confirm { op, .. }) if op.plan.kind == OpKind::Copy && op.plan.items.len() == 1));
        assert_eq!(split_words(r#"/a\ b '/c d' "/e""#, true), vec!["/a b", "/c d", "/e"]);
        assert_eq!(split_words(r#"C:\x\y "C:\a b\f.txt""#, false), vec![r"C:\x\y", r"C:\a b\f.txt"]);
    }

    #[test]
    fn fit_cuts_the_middle_by_display_width() {
        assert_eq!(fit("abc", 5), "abc  ");
        assert_eq!(fit("결제-trace.zip", 9).width(), 9);
        assert!(fit("결제-trace.zip", 9).contains('…'));
        assert!(fit("very-long-name.log", 10).ends_with(".log"));
    }

    /// Writes the README screenshots as SVG files:
    /// `MPP_SCREENSHOTS=docs/images cargo test -p mpp screenshots -- --ignored`.
    /// The demo folders go under `$MPP_DEMO_HOME` (default: a temp folder), so
    /// run it where that is a clean home such as /home/alice.
    #[test]
    #[ignore]
    fn screenshots() {
        use crate::i18n::{set_lang, Lang};
        use std::time::{Duration, SystemTime, UNIX_EPOCH};
        let Some(out) = std::env::var_os("MPP_SCREENSHOTS").map(std::path::PathBuf::from) else {
            return;
        };
        fs::create_dir_all(&out).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let home = std::env::var_os("MPP_DEMO_HOME").map(std::path::PathBuf::from).unwrap_or_else(|| tmp.path().to_path_buf());
        let dl = home.join("Downloads");
        let dst = home.join("Projects").join("December outage");
        let _ = fs::remove_dir_all(&dl);
        let _ = fs::remove_dir_all(home.join("Projects"));
        // 2026-12-20 09:00 UTC, minus a few minutes per file; two older ones.
        let base = UNIX_EPOCH + Duration::from_secs(1_797_757_200);
        let year_ago = base - Duration::from_secs(365 * 86_400);
        let files: &[(&str, usize, SystemTime)] = &[
            ("billing-api.log", 18_204_331, base - Duration::from_secs(60 * 47)),
            ("billing-db.log", 16_022_918, base - Duration::from_secs(60 * 46)),
            ("billing-trace.zip", 8_310_442, base - Duration::from_secs(60 * 44)),
            ("billing-notes.md", 4_120, base + Duration::from_secs(60 * 2)),
            ("server.log", 462_341, base + Duration::from_secs(60 * 80)),
            ("setup-guide.pdf", 2_410_008, year_ago),
            ("photo-0412.jpg", 3_204_117, year_ago + Duration::from_secs(86_400 * 30)),
        ];
        fs::create_dir_all(dl.join("old-reports")).unwrap();
        fs::create_dir_all(dl.join("invoices-2026").join("q4")).unwrap();
        fs::write(dl.join("invoices-2026").join("q4").join("billing-2026-12.csv"), "x").unwrap();
        fs::create_dir_all(&dst).unwrap();
        fs::write(dst.join("incident-timeline.md"), "# Timeline\n").unwrap();
        fs::File::options().write(true).open(dst.join("incident-timeline.md")).unwrap().set_modified(base - Duration::from_secs(60 * 90)).unwrap();
        for (name, size, t) in files {
            let f = fs::File::create(dl.join(name)).unwrap();
            f.set_len(*size as u64).unwrap();
            f.set_modified(*t).unwrap();
        }
        for d in [dl.join("old-reports"), dl.join("invoices-2026")] {
            if let Ok(f) = fs::File::open(&d) {
                let _ = f.set_modified(base - Duration::from_secs(86_400 * 2));
            }
        }
        let shot = |a: &mut App, name: &str, w: u16, h: u16| {
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            term.draw(|f| a.draw(f)).unwrap();
            let svg = crate::svg::render(term.backend().buffer(), "mpp");
            fs::write(out.join(format!("{name}.svg")), svg).unwrap();
        };
        let (w, h) = (118, 24);
        let fresh = || {
            let mut a = App::new(State::new(dl.clone(), dst.clone()));
            a.keymap = crate::keymap::Keymap::default();
            a
        };
        set_lang(Lang::En);

        // Two panes: api, db and trace checked, the cursor on the notes.
        let check_three = |a: &mut App| {
            for k in [TK::Down, TK::Down, TK::Char('m'), TK::Char('m'), TK::Down, TK::Char('m'), TK::Up, TK::Up] {
                key(a, k);
            }
        };
        let mut a = fresh();
        check_three(&mut a);
        shot(&mut a, "main", w, h);

        // Move confirmation.
        key(&mut a, TK::Char('v'));
        shot(&mut a, "move", w, h);
        key(&mut a, TK::Esc);

        // Right-click menu on a checked row: it acts on all three.
        let (_, s) = render_term(&mut a, w, h);
        let row = s.lines().position(|l| l.contains("billing-db.log")).unwrap() as u16;
        render_term(&mut a, w, h);
        click(&mut a, 12, row, KeyModifiers::NONE, MouseButton::Right);
        shot(&mut a, "menu", w, h);
        key(&mut a, TK::Esc);

        // One pane: permissions, owner and the info line.
        let mut a = fresh();
        key(&mut a, TK::Char('1'));
        for _ in 0..6 {
            key(&mut a, TK::Down);
        }
        shot(&mut a, "one-pane", w, h);

        // Find by part of a name, in every subfolder.
        let mut a = fresh();
        key(&mut a, TK::Char('f'));
        for c in "billing".chars() {
            key(&mut a, TK::Char(c));
        }
        key(&mut a, TK::Enter);
        a.find.as_ref().unwrap().wait();
        shot(&mut a, "find", w, h);

        // Help.
        let mut a = fresh();
        key(&mut a, TK::Char('?'));
        shot(&mut a, "help", w, 30);

        // The built-in viewer: an ActionBook and a Java file, colored.
        let checks = home.join("checks");
        let _ = fs::remove_dir_all(&checks);
        fs::create_dir_all(&checks).unwrap();
        let book = checks.join("disk-check.book");
        fs::write(
            &book,
            "/**\n * @name        = disk-check\n * @description = Disk usage of one path; warn above a limit.\n * @param       = path: string, optional, \"Path to check (default /)\"\n */\nimport os_basic;\n\nACTION \"disk check\" {\n  STEP \"usage\" (lock = \"disk\", timeout = 20) {\n    let path = param(\"path\", \"/\");\n    let used = disk_used_pct(path);   // from os_basic\n    if used >= 90 {\n      warn(\"disk almost full: \" + str(used) + \"%\");\n      report(\"disk\", { path: path, used: used, level: \"warn\" });\n    } else {\n      ok(\"disk fine\");\n    }\n  }\n  ROLLBACK {\n    log(\"nothing to undo\");\n  }\n}\n",
        )
        .unwrap();
        let mut a = fresh();
        a.viewer = Some(crate::viewer::Viewer::open(&book).unwrap());
        shot(&mut a, "viewer", w, h);
        let java = checks.join("Retry.java");
        fs::write(
            &java,
            "package io.example.ops;\n\nimport java.time.Duration;\n\n/** Retries a call with a growing delay. */\npublic final class Retry {\n    private static final int MAX = 5;\n\n    @FunctionalInterface\n    public interface Call<T> { T run() throws Exception; }\n\n    public static <T> T withBackoff(Call<T> call) throws Exception {\n        Duration wait = Duration.ofMillis(200);\n        for (int i = 1; ; i++) {\n            try {\n                return call.run();\n            } catch (Exception e) {\n                if (i == MAX) throw e;   // give up\n                Thread.sleep(wait.toMillis());\n                wait = wait.multipliedBy(2);\n            }\n        }\n    }\n}\n",
        )
        .unwrap();
        a.viewer = Some(crate::viewer::Viewer::open(&java).unwrap());
        shot(&mut a, "viewer-java", w, h);

        // Settings, then the same screen in other languages.
        let mut a = fresh();
        key(&mut a, TK::Char('s'));
        shot(&mut a, "settings", w, 30);
        for (l, name) in [(Lang::Ko, "korean"), (Lang::Ja, "japanese"), (Lang::Zh, "chinese")] {
            set_lang(l);
            let mut a = fresh();
            check_three(&mut a);
            shot(&mut a, name, w, h);
        }
        set_lang(Lang::En);
    }
}
