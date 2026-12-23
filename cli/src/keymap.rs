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

//! Hotkeys: every action, its default keys, and the user's keys file.
//!
//! One table (`ACTIONS`) is the single source for key handling, the help
//! screen, the bottom bar and the keys file template. The user's file
//! (`~/Library/Application Support/mpp/keys.ini`) holds lines like
//!
//! ```text
//! copy = c, f5
//! input.paste = ctrl-v, cmd-v
//! ```
//!
//! A line replaces that action's keys (an empty right side unbinds it).
//! Actions not in the file keep their defaults. When two actions claim the
//! same key, the one from the file wins.
//!
//! Keys typed with the Korean input source on arrive as Hangul jamo and are
//! matched as the Latin key in the same place (ㅡ → m), so bindings work
//! without switching the input source.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use mpp_core::Command;
use ratatui::crossterm::event::{KeyCode as TK, KeyEvent, KeyModifiers};
use unicode_width::UnicodeWidthStr;

use crate::i18n::tr;
use crate::trf;
use crate::keys::hangul_to_latin;

/// Editing keys of the input line (path, filter, rename...).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InputAction {
    Copy,
    Cut,
    Paste,
    SelectAll,
    Start,
    End,
    Clear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Cmd(Command),
    Settings,
    EmptyTrash,
    /// Run the file under the cursor in this terminal.
    Run,
    Home,
    Edit,
    Quit,
    Input(InputAction),
}

impl Action {
    fn is_input(self) -> bool {
        matches!(self, Action::Input(_))
    }
}

pub struct ActionDef {
    pub name: &'static str,
    pub action: Action,
    pub ko: &'static str,
    pub en: &'static str,
    pub ja: &'static str,
    pub zh: &'static str,
    pub defaults: &'static str,
}

const fn def(
    name: &'static str,
    action: Action,
    ko: &'static str,
    en: &'static str,
    ja: &'static str,
    zh: &'static str,
    defaults: &'static str,
) -> ActionDef {
    ActionDef { name, action, ko, en, ja, zh, defaults }
}

use Action::{Cmd as C, Input as I};
use Command as K;

/// A Mac keyboard has no Del key: its `delete` key sends Backspace, and the
/// real Del needs fn. That holds on Linux too, which is often reached over
/// ssh from a Mac. So on macOS and Linux Backspace means Trash and comes
/// first (the bar shows the first key), with `d`, ⌥⌫ and ⌘⌫ (when the
/// terminal passes ⌘ through) as well; `←` is the parent folder. Windows
/// keyboards have Del, which stays first there.
const TRASH_KEYS: &str = if cfg!(windows) { "delete, backspace, d, f8" } else { "backspace, d, alt-backspace, cmd-backspace, delete, f8" };
const EMPTY_TRASH_KEYS: &str = if cfg!(windows) { "shift-delete, shift-backspace" } else { "shift-backspace, alt-shift-backspace, cmd-shift-backspace, shift-delete" };

/// The bottom bar unless the keys file has a `bar = ...` line.
pub const BAR_DEFAULT: &str = "parent, enter_dir, toggle_check, view, copy, move, rename, new_folder, trash, undo, filter, find, settings, help, quit";

/// Short labels for the bottom bar (ko, en, ja, zh), by action name. Every
/// list action has one; input-line actions cannot go in the bar.
const SHORT: &[(&str, &str, &str, &str, &str)] = &[
    ("cursor_up", "위로", "CurUp", "上", "上移"),
    ("cursor_down", "아래로", "CurDn", "下", "下移"),
    ("cursor_up_fast", "5줄위", "Up5", "5行上", "上5行"),
    ("cursor_down_fast", "5줄아래", "Down5", "5行下", "下5行"),
    ("page_up", "앞쪽", "PgUp", "前頁", "上页"),
    ("page_down", "뒤쪽", "PgDn", "次頁", "下页"),
    ("cursor_home", "맨위", "Top", "先頭", "顶部"),
    ("cursor_end", "맨아래", "Bottom", "末尾", "底部"),
    ("parent", "상위", "Up", "上へ", "上级"),
    ("enter_dir", "하위", "Into", "下へ", "进入"),
    ("open", "열기", "Open", "開く", "打开"),
    ("open_with", "다른앱", "OpenWith", "アプリ", "打开方式"),
    ("view", "보기", "View", "表示", "查看"),
    ("switch_pane", "패널", "Pane", "切替", "切换"),
    ("one_pane", "한패널", "Single", "1画面", "单窗"),
    ("two_panes", "반반", "Halves", "半分", "均分"),
    ("wide_pane", "넓게", "Wide", "広く", "加宽"),
    ("toggle_check", "체크", "Check", "チェック", "勾选"),
    ("check_all", "전체", "All", "全選択", "全选"),
    ("escape", "해제", "Release", "解除", "取消"),
    ("filter", "필터", "Filter", "絞込", "筛选"),
    ("find", "찾기", "Find", "検索", "查找"),
    ("go_to_path", "경로", "Path", "パス", "路径"),
    ("copy", "복사", "Copy", "コピー", "复制"),
    ("move", "이동", "Move", "移動", "移动"),
    ("rename", "이름", "Rename", "名前", "改名"),
    ("chmod", "권한", "Perm", "権限", "权限"),
    ("new_folder", "새폴더", "MkDir", "新規", "新建"),
    ("trash", "휴지통", "Trash", "ゴミ箱", "回收站"),
    ("undo", "되돌리기", "Undo", "戻す", "撤销"),
    ("edit", "편집", "Edit", "編集", "编辑"),
    ("home", "홈", "Home", "ホーム", "主目录"),
    ("run", "실행", "Run", "実行", "运行"),
    ("empty_trash", "비우기", "Empty", "空にする", "清空"),
    ("hidden", "숨김", "Hidden", "隠し", "隐藏"),
    ("refresh", "새로고침", "Refresh", "更新", "刷新"),
    ("copy_path", "경로복사", "CopyPath", "パスコピー", "复制路径"),
    ("help", "도움말", "Help", "ヘルプ", "帮助"),
    ("settings", "설정", "Setup", "設定", "设置"),
    ("quit", "종료", "Quit", "終了", "退出"),
];

/// The bar label of an action in the current language.
pub fn short(a: Action) -> Option<&'static str> {
    let name = ACTIONS.iter().find(|d| d.action == a)?.name;
    SHORT.iter().find(|s| s.0 == name).map(|s| crate::i18n::tr(s.1, s.2, s.3, s.4))
}

/// The action a bar name stands for: the name the bar shows, in any of
/// mpp's languages (case ignored), or the action's name in this file.
fn bar_action(name: &str) -> Option<&'static ActionDef> {
    let lower = name.to_lowercase();
    let action_name = SHORT
        .iter()
        .find(|s| [s.1, s.2, s.3, s.4].iter().any(|n| n.to_lowercase() == lower))
        .map(|s| s.0)
        .unwrap_or(name);
    ACTIONS.iter().find(|d| d.name == action_name)
}

/// `bar = a, b, ...`. Unknown names and input-line actions are reported.
fn parse_bar(value: &str) -> Result<Vec<Action>, String> {
    let mut out = Vec::new();
    for name in value.split(',').map(str::trim).filter(|n| !n.is_empty()) {
        match bar_action(name) {
            Some(d) if !d.action.is_input() => out.push(d.action),
            Some(_) => return Err(trf!("입력줄 동작은 넣을 수 없습니다: ‘{name}’", "input-line actions cannot go in the bar: ‘{name}’", "入力行の動作は入れられません: 「{name}」", "输入行动作不能放入：“{name}”")),
            None => return Err(trf!("알 수 없는 동작 ‘{name}’", "unknown action ‘{name}’", "不明な動作「{name}」", "未知动作“{name}”")),
        }
    }
    Ok(out)
}

/// Every action, in help order. `defaults` uses the keys file syntax.
pub const ACTIONS: &[ActionDef] = &[
    def("cursor_up", C(K::CursorUp), "커서 위", "cursor up", "カーソル上", "光标上移", "up"),
    def("cursor_down", C(K::CursorDown), "커서 아래", "cursor down", "カーソル下", "光标下移", "down"),
    def("cursor_up_fast", C(K::CursorUpFast), "5줄 위", "5 rows up", "5 行上", "上移 5 行", "shift-up"),
    def("cursor_down_fast", C(K::CursorDownFast), "5줄 아래", "5 rows down", "5 行下", "下移 5 行", "shift-down"),
    def("page_up", C(K::PageUp), "한 쪽 위", "page up", "1 ページ上", "上一页", "pgup"),
    def("page_down", C(K::PageDown), "한 쪽 아래", "page down", "1 ページ下", "下一页", "pgdn"),
    def("cursor_home", C(K::CursorHome), "맨 위", "top", "先頭", "顶部", "home"),
    def("cursor_end", C(K::CursorEnd), "맨 아래", "bottom", "末尾", "底部", "end"),
    def("parent", C(K::Parent), "상위 폴더", "parent folder", "親フォルダ", "上级文件夹", "left"),
    def("enter_dir", C(K::EnterDir), "하위 폴더로", "into the folder", "フォルダに入る", "进入文件夹", "right"),
    def("open", C(K::Open), "열기 (폴더 진입, 파일은 기본 앱)", "open (folder: enter, file: default app)", "開く (フォルダは中へ、ファイルは既定のアプリ)", "打开（文件夹则进入，文件用默认应用）", "enter"),
    def("open_with", C(K::OpenWith), "다른 앱으로 열기 · 기본 앱 지정", "open with · set the default app", "このアプリで開く · 既定のアプリを設定", "打开方式 · 设置默认应用", "o, shift-enter"),
    def("view", C(K::Preview), "보기 (텍스트는 내장 뷰어·구문 색, 편집기를 정했으면 편집기 · 그 밖은 Quick Look·기본 앱)", "view (text: built-in colored viewer, or your editor if set · others: Quick Look or default app)", "表示 (テキストは内蔵ビューア・色分け、エディタ指定時はエディタ · その他は Quick Look・既定のアプリ)", "查看（文本用内置查看器并语法着色，设置了编辑器则用编辑器 · 其他用 Quick Look 或默认应用）", "space"),
    def("switch_pane", C(K::SwitchPane), "패널 교체", "switch pane", "ペイン切り替え", "切换窗格", "tab, shift-tab"),
    def("one_pane", C(K::OnePane), "한 패널", "one pane", "1 ペイン", "单窗格", "1"),
    def("two_panes", C(K::TwoPanes), "두 패널 (1:1)", "two panes (1:1)", "2 ペイン (1:1)", "双窗格 (1:1)", "2"),
    def("wide_pane", C(K::WidePane), "두 패널 (2:1, 작업 중인 패널이 넓게)", "two panes (2:1, the active one wide)", "2 ペイン (2:1、作業中のペインを広く)", "双窗格 (2:1，当前窗格较宽)", "3"),
    def("toggle_check", C(K::ToggleCheck), "체크하고 아래로", "check and move down", "チェックして下へ", "勾选并下移", "m"),
    def("check_all", C(K::CheckAll), "보이는 항목 전체 체크", "check all visible", "表示中の項目をすべてチェック", "勾选所有可见项", "ctrl-a"),
    def("escape", C(K::Escape), "한 단계 해제 (필터 → 체크)", "release one layer (filter → checks)", "1 段階解除 (フィルタ → チェック)", "逐层解除（筛选 → 勾选）", "esc"),
    def("filter", C(K::StartFilter), "이름 필터 (현재 폴더)", "name filter (this folder)", "名前フィルタ (このフォルダ)", "名称筛选（当前文件夹）", "/"),
    def("find", C(K::Find), "찾기 (이름 일부, 하위 폴더 전체)", "find (part of a name, all subfolders)", "検索 (名前の一部、すべてのサブフォルダ)", "查找（名称的一部分，所有子文件夹）", "f, ctrl-f"),
    def("go_to_path", C(K::GoToPath), "경로 편집 (패널 맨 위)", "edit the path (top of the pane)", "パスを編集 (ペイン上部)", "编辑路径（窗格顶部）", "g, ctrl-l"),
    def("copy", C(K::Copy), "반대편으로 복사", "copy to the other pane", "反対側へコピー", "复制到另一窗格", "c, f5"),
    def("move", C(K::Move), "반대편으로 이동", "move to the other pane", "反対側へ移動", "移动到另一窗格", "v, f6"),
    def("rename", C(K::Rename), "이름 변경", "rename", "名前の変更", "重命名", "r, f2"),
    def("chmod", C(K::Chmod), "권한 변경 (chmod: 755, u+x,go-w, 폴더 안까지는 -R)", "permissions (chmod: 755, u+x,go-w; -R for folder contents)", "権限の変更 (chmod: 755, u+x,go-w、フォルダの中まで -R)", "更改权限（chmod：755、u+x,go-w，-R 包括文件夹内容）", "p"),
    def("new_folder", C(K::NewFolder), "새 폴더", "new folder", "新規フォルダ", "新建文件夹", "n, f7"),
    def("trash", C(K::Trash), "휴지통으로", "move to Trash", "ゴミ箱へ", "移到回收站", TRASH_KEYS),
    def("undo", C(K::Undo), "되돌리기", "undo", "元に戻す", "撤销", "u, ctrl-z"),
    def("edit", Action::Edit, "편집 (설정의 편집기, 없으면 $VISUAL·$EDITOR·vi)", "edit (the editor from settings, else $VISUAL, $EDITOR, vi)", "編集 (設定のエディタ、なければ $VISUAL・$EDITOR・vi)", "编辑（设置中的编辑器，否则 $VISUAL、$EDITOR、vi）", "e, f4"),
    def("home", Action::Home, "홈 폴더로", "go to the home folder", "ホームフォルダへ", "转到主文件夹", "~"),
    def("run", Action::Run, "커서 파일 실행 (터미널에서, 끝나면 Enter로 복귀)", "run the file under the cursor (in the terminal; Enter to come back)", "カーソルのファイルを実行 (ターミナルで、終了後 Enter で戻る)", "运行光标处的文件（在终端中，结束后按 Enter 返回）", "x"),
    def("empty_trash", Action::EmptyTrash, "휴지통 비우기 (확인 후, 되돌릴 수 없음)", "empty the Trash (asks first; cannot be undone)", "ゴミ箱を空にする (確認あり、元に戻せない)", "清空回收站（会先确认，无法撤销）", EMPTY_TRASH_KEYS),
    def("hidden", C(K::ToggleHidden), "숨김 파일 보이기/감추기", "show/hide hidden files", "隠しファイルの表示/非表示", "显示/隐藏隐藏文件", "."),
    def("refresh", C(K::Refresh), "새로고침", "refresh", "更新", "刷新", "ctrl-r"),
    def("copy_path", C(K::CopyPath), "경로 복사", "copy path", "パスをコピー", "复制路径", "y"),
    def("help", C(K::Help), "도움말", "help", "ヘルプ", "帮助", "?, f1"),
    def("settings", Action::Settings, "설정 (언어, 편집기, 단축키)", "settings (language, editor, keys)", "設定 (言語、エディタ、キー)", "设置（语言、编辑器、快捷键）", "s"),
    def("quit", Action::Quit, "종료", "quit", "終了", "退出", "q, f10, ctrl-q, ctrl-c"),
    def("input.copy", I(InputAction::Copy), "입력줄: 복사 (선택, 없으면 전체)", "input: copy (selection or all)", "入力行: コピー (選択範囲、なければ全体)", "输入行：复制（选区，没有则全部）", "ctrl-c, cmd-c"),
    def("input.cut", I(InputAction::Cut), "입력줄: 잘라내기", "input: cut", "入力行: 切り取り", "输入行：剪切", "ctrl-x, cmd-x"),
    def("input.paste", I(InputAction::Paste), "입력줄: 붙여넣기", "input: paste", "入力行: 貼り付け", "输入行：粘贴", "ctrl-v, cmd-v"),
    def("input.select_all", I(InputAction::SelectAll), "입력줄: 전체 선택", "input: select all", "入力行: すべて選択", "输入行：全选", "cmd-a"),
    def("input.start", I(InputAction::Start), "입력줄: 처음으로", "input: to start", "入力行: 先頭へ", "输入行：移到开头", "ctrl-a, home"),
    def("input.end", I(InputAction::End), "입력줄: 끝으로", "input: to end", "入力行: 末尾へ", "输入行：移到末尾", "ctrl-e, end"),
    def("input.clear", I(InputAction::Clear), "입력줄: 모두 지우기", "input: clear", "入力行: すべて消去", "输入行：全部清除", "ctrl-u"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyName {
    Char(char),
    F(u8),
    Up,
    Down,
    Left,
    Right,
    Enter,
    Tab,
    Esc,
    Space,
    Backspace,
    Delete,
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
}

/// A key with modifiers. Letters are lowercase; for other characters the
/// shift needed to type them is implied (`?`, not `shift-/`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    pub key: KeyName,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub cmd: bool,
}

impl Chord {
    fn plain(key: KeyName) -> Chord {
        Chord { key, ctrl: false, alt: false, shift: false, cmd: false }
    }

    /// From a terminal key event; `None` for keys mpp does not bind.
    pub fn from_event(ev: &KeyEvent) -> Option<Chord> {
        let m = ev.modifiers;
        let mut c = Chord {
            key: KeyName::Esc,
            ctrl: m.contains(KeyModifiers::CONTROL),
            alt: m.contains(KeyModifiers::ALT),
            shift: m.contains(KeyModifiers::SHIFT),
            cmd: m.contains(KeyModifiers::SUPER),
        };
        c.key = match ev.code {
            TK::Char(' ') => KeyName::Space,
            TK::Char(ch) => {
                let ch = hangul_to_latin(ch).unwrap_or(ch);
                if ch.is_alphabetic() {
                    if ch.is_uppercase() {
                        c.shift = true;
                    }
                    KeyName::Char(ch.to_lowercase().next().unwrap_or(ch))
                } else {
                    c.shift = false;
                    KeyName::Char(ch)
                }
            }
            TK::F(n) => KeyName::F(n),
            TK::Up => KeyName::Up,
            TK::Down => KeyName::Down,
            TK::Left => KeyName::Left,
            TK::Right => KeyName::Right,
            TK::Enter => KeyName::Enter,
            TK::Tab => KeyName::Tab,
            TK::BackTab => {
                c.shift = true;
                KeyName::Tab
            }
            TK::Esc => KeyName::Esc,
            TK::Backspace => KeyName::Backspace,
            TK::Delete => KeyName::Delete,
            TK::Insert => KeyName::Insert,
            TK::Home => KeyName::Home,
            TK::End => KeyName::End,
            TK::PageUp => KeyName::PageUp,
            TK::PageDown => KeyName::PageDown,
            _ => return None,
        };
        Some(c)
    }

    /// Parse `ctrl-shift-c`, `cmd-v`, `f5`, `shift-up`, `?`, `-`, `ctrl--`.
    pub fn parse(s: &str) -> Result<Chord, String> {
        let s = s.trim();
        if s.is_empty() {
            return Err(tr("빈 키", "empty key", "キーが空です", "按键为空").into());
        }
        let mut c = Chord::plain(KeyName::Esc);
        let mut rest = s;
        // Modifiers, each followed by '-'; the last part is the key (which
        // may itself be '-').
        loop {
            let lower = rest.to_ascii_lowercase();
            let Some((head, _)) = lower.split_once('-') else { break };
            if rest.len() == head.len() + 1 {
                break; // "-" or "…-" at the end: the key is '-'
            }
            match head {
                "ctrl" | "control" => c.ctrl = true,
                "alt" | "opt" | "option" | "meta" => c.alt = true,
                "shift" => c.shift = true,
                "cmd" | "command" | "super" => c.cmd = true,
                _ => break,
            }
            rest = &rest[head.len() + 1..];
        }
        let lower = rest.to_ascii_lowercase();
        c.key = match lower.as_str() {
            "up" | "↑" => KeyName::Up,
            "down" | "↓" => KeyName::Down,
            "left" | "←" => KeyName::Left,
            "right" | "→" => KeyName::Right,
            "enter" | "return" => KeyName::Enter,
            "tab" => KeyName::Tab,
            "esc" | "escape" => KeyName::Esc,
            "space" | "spc" => KeyName::Space,
            "backspace" | "bs" => KeyName::Backspace,
            "delete" | "del" => KeyName::Delete,
            "insert" | "ins" => KeyName::Insert,
            "home" => KeyName::Home,
            "end" => KeyName::End,
            "pgup" | "pageup" => KeyName::PageUp,
            "pgdn" | "pagedown" => KeyName::PageDown,
            "comma" => KeyName::Char(','),
            "minus" => KeyName::Char('-'),
            "equal" => KeyName::Char('='),
            f if f.len() >= 2 && f.starts_with('f') && f[1..].chars().all(|d| d.is_ascii_digit()) => {
                let n: u8 = f[1..].parse().map_err(|_| trf!("알 수 없는 키 ‘{rest}’", "unknown key ‘{rest}’", "不明なキー「{rest}」", "未知按键“{rest}”"))?;
                if !(1..=20).contains(&n) {
                    return Err(trf!("알 수 없는 키 ‘{rest}’", "unknown key ‘{rest}’", "不明なキー「{rest}」", "未知按键“{rest}”"));
                }
                KeyName::F(n)
            }
            _ => {
                let mut chars = rest.chars();
                match (chars.next(), chars.next()) {
                    (Some(ch), None) => {
                        // In the file, case does not matter: "Cmd-V" = cmd-v.
                        // Write shift- for shift.
                        let ch = hangul_to_latin(ch).unwrap_or(ch);
                        if ch.is_alphabetic() {
                            KeyName::Char(ch.to_lowercase().next().unwrap_or(ch))
                        } else {
                            c.shift = false;
                            KeyName::Char(ch)
                        }
                    }
                    _ => return Err(trf!("알 수 없는 키 ‘{rest}’", "unknown key ‘{rest}’", "不明なキー「{rest}」", "未知按键“{rest}”")),
                }
            }
        };
        Ok(c)
    }

    /// Short label for the bar and help: `⌘C`, `Ctrl-Z`, `⇧↑`, `F5`, `M`.
    pub fn label(&self) -> String {
        let mut s = String::new();
        if self.ctrl {
            s += "Ctrl-";
        }
        if self.alt {
            s += "⌥";
        }
        if self.shift {
            s += "⇧";
        }
        if self.cmd {
            s += "⌘";
        }
        s += &match self.key {
            KeyName::Char(c) => c.to_uppercase().collect::<String>(),
            KeyName::F(n) => format!("F{n}"),
            KeyName::Up => "↑".into(),
            KeyName::Down => "↓".into(),
            KeyName::Left => "←".into(),
            KeyName::Right => "→".into(),
            KeyName::Enter => "Enter".into(),
            KeyName::Tab => "Tab".into(),
            KeyName::Esc => "Esc".into(),
            KeyName::Space => "Spc".into(),
            KeyName::Backspace => "⌫".into(),
            KeyName::Delete => "Del".into(),
            KeyName::Insert => "Ins".into(),
            KeyName::Home => "Home".into(),
            KeyName::End => "End".into(),
            KeyName::PageUp => "PgUp".into(),
            KeyName::PageDown => "PgDn".into(),
        };
        s
    }
}

fn parse_list(s: &str) -> Result<Vec<Chord>, String> {
    s.split(',').map(str::trim).filter(|k| !k.is_empty()).map(Chord::parse).collect()
}

/// The keys file next to the settings.
pub fn path() -> Option<PathBuf> {
    crate::session::support_dir().map(|d| path_in(&d))
}

/// `keys.ini`: the extension lets editors (vim, VS Code, ...) color it.
/// A `keys` file from before 0.1.9 is renamed to it.
fn path_in(dir: &Path) -> PathBuf {
    let file = dir.join("keys.ini");
    let old = dir.join("keys");
    if !file.exists() && old.is_file() {
        let _ = std::fs::rename(&old, &file);
    }
    file
}

pub struct Keymap {
    /// Keys of each action, in the order written (the first is shown).
    keys: HashMap<Action, Vec<Chord>>,
    list: HashMap<Chord, Action>,
    input: HashMap<Chord, Action>,
    /// The bottom bar, in order.
    bar: Vec<Action>,
    /// Where it was read from, and when that file last changed.
    file: Option<(PathBuf, Option<SystemTime>)>,
}

impl Default for Keymap {
    fn default() -> Self {
        Keymap::from_text("").0
    }
}

impl Keymap {
    /// Defaults with the user's lines on top. Returns problems found, one
    /// line each ("줄 3: ...").
    pub fn from_text(text: &str) -> (Keymap, Vec<String>) {
        let mut keys: HashMap<Action, Vec<Chord>> = HashMap::new();
        for d in ACTIONS {
            keys.insert(d.action, parse_list(d.defaults).expect("default keys parse"));
        }
        let mut warnings = Vec::new();
        let mut overridden: Vec<Action> = Vec::new();
        let mut bar = None;
        for (i, raw) in text.lines().enumerate() {
            let line = raw.split('#').next().unwrap_or("").trim();
            // '#' itself as a key: allow "x = #" by only cutting " #" comments.
            let line = if raw.trim_end().ends_with("= #") { raw.trim() } else { line };
            if line.is_empty() {
                continue;
            }
            let Some((name, value)) = line.split_once('=') else {
                warnings.push(trf!("줄 {}: ‘동작 = 키’ 형식이 아닙니다", "line {}: not ‘action = keys’", "{} 行目: 「動作 = キー」の形式ではありません", "第 {} 行：不是“动作 = 按键”格式", i + 1));
                continue;
            };
            let name = name.trim();
            if name == "bar" {
                match parse_bar(value) {
                    Ok(b) => bar = Some(b),
                    Err(e) => warnings.push(trf!("줄 {}: bar: {e}", "line {}: bar: {e}", "{} 行目: bar: {e}", "第 {} 行：bar：{e}", i + 1)),
                }
                continue;
            }
            let Some(d) = ACTIONS.iter().find(|d| d.name == name) else {
                warnings.push(trf!("줄 {}: 알 수 없는 동작 ‘{name}’", "line {}: unknown action ‘{name}’", "{} 行目: 不明な動作「{name}」", "第 {} 行：未知动作“{name}”", i + 1));
                continue;
            };
            match parse_list(value) {
                Ok(list) => {
                    keys.insert(d.action, list);
                    overridden.retain(|a| *a != d.action);
                    overridden.push(d.action);
                }
                Err(e) => warnings.push(trf!("줄 {}: {e}", "line {}: {e}", "{} 行目: {e}", "第 {} 行：{e}", i + 1)),
            }
        }
        // Build the lookup: defaults first, then the user's lines, so a key
        // the user gave to an action is taken away from its default owner.
        let mut list = HashMap::new();
        let mut input = HashMap::new();
        let order = ACTIONS.iter().map(|d| d.action).filter(|a| !overridden.contains(a)).chain(overridden.iter().copied());
        for a in order {
            let map = if a.is_input() { &mut input } else { &mut list };
            for c in &keys[&a] {
                if let Some(prev) = map.insert(*c, a) {
                    if prev != a && overridden.contains(&prev) {
                        let name = |x: Action| ACTIONS.iter().find(|d| d.action == x).map(|d| d.name).unwrap_or("?");
                        warnings.push(trf!(
                            "{}: ‘{}’과 ‘{}’에 같이 지정됨, 뒤의 것 사용",
                            "{}: bound to both ‘{}’ and ‘{}’, using the later",
                            "{}: 「{}」と「{}」の両方に割り当て、後者を使用",
                            "{}：同时绑定到“{}”和“{}”，使用后者",
                            c.label(),
                            name(prev),
                            name(a)
                        ));
                    }
                }
            }
        }
        // Keys taken over by another action are no longer that action's.
        for (a, ks) in keys.iter_mut() {
            let map = if a.is_input() { &input } else { &list };
            ks.retain(|c| map.get(c) == Some(a));
        }
        let bar = bar.unwrap_or_else(|| parse_bar(BAR_DEFAULT).expect("default bar parses"));
        (Keymap { keys, list, input, bar, file: None }, warnings)
    }

    /// Read the user's keys file (missing file: defaults).
    pub fn load_file(path: &Path) -> (Keymap, Vec<String>) {
        let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let (mut km, w) = Keymap::from_text(&text);
        km.file = Some((path.to_path_buf(), mtime));
        (km, w)
    }

    pub fn load() -> (Keymap, Vec<String>) {
        match path() {
            Some(p) => Keymap::load_file(&p),
            None => (Keymap::default(), Vec::new()),
        }
    }

    /// The file changed since it was read: read it again.
    pub fn reload_if_changed(&mut self) -> Option<Vec<String>> {
        let (path, mtime) = self.file.clone()?;
        let now = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if now == mtime {
            return None;
        }
        let (km, w) = Keymap::load_file(&path);
        *self = km;
        Some(w)
    }

    fn lookup(map: &HashMap<Chord, Action>, ev: &KeyEvent) -> Option<Action> {
        let c = Chord::from_event(ev)?;
        if let Some(a) = map.get(&c) {
            return Some(*a);
        }
        // "M" typed with shift or caps lock is still M.
        if c.shift && matches!(c.key, KeyName::Char(ch) if ch.is_alphabetic()) {
            return map.get(&Chord { shift: false, ..c }).copied();
        }
        None
    }

    /// The action of a key while browsing the list.
    pub fn list_action(&self, ev: &KeyEvent) -> Option<Action> {
        Keymap::lookup(&self.list, ev)
    }

    /// The action of a key in the input line.
    pub fn input_action(&self, ev: &KeyEvent) -> Option<InputAction> {
        match Keymap::lookup(&self.input, ev)? {
            Action::Input(a) => Some(a),
            _ => None,
        }
    }

    /// Label of the first key of an action ("" when unbound).
    pub fn label(&self, a: Action) -> String {
        self.keys.get(&a).and_then(|k| k.first()).map(Chord::label).unwrap_or_default()
    }

    pub fn labels(&self, a: Action) -> String {
        self.keys.get(&a).map(|k| k.iter().map(Chord::label).collect::<Vec<_>>().join(" ")).unwrap_or_default()
    }

    /// The bottom bar's actions, in order.
    pub fn bar(&self) -> &[Action] {
        &self.bar
    }

    /// The keys part of the help screen.
    pub fn help(&self) -> String {
        let pad = |s: &str, w: usize| format!("{s}{}", " ".repeat(w.saturating_sub(s.width())));
        let mut out = String::new();
        let section = |title: &str, input: bool, out: &mut String| {
            *out += title;
            *out += "\n";
            for d in ACTIONS.iter().filter(|d| d.action.is_input() == input) {
                let keys = self.labels(d.action);
                let keys = if keys.is_empty() { tr("(없음)", "(none)", "(なし)", "（无）").to_string() } else { keys };
                *out += &format!("  {} {}  [{}]\n", pad(&keys, 26), tr(d.ko, d.en, d.ja, d.zh), d.name);
            }
        };
        section(tr("키보드", "Keyboard", "キーボード", "键盘"), false, &mut out);
        out += "\n";
        section(tr("입력줄 (경로·필터·이름 변경 등)", "Input line (path, filter, rename...)", "入力行 (パス・フィルタ・名前の変更など)", "输入行（路径、筛选、重命名等）"), true, &mut out);
        out
    }
}

/// The keys file as mpp writes it the first time. `##` lines explain;
/// `#` lines are settings left off: every action with its default keys
/// (and its name on the bottom bar), so a new version's defaults still apply
/// to the actions the user has not changed. One blank line between actions.
pub fn template() -> String {
    let mut s = String::from(
        "## mpp keys\n\
         ##\n\
         ## Lines starting with ## explain. Lines starting with one # are settings left off:\n\
         ## every action is listed with its default keys that way. To change one, remove the #\n\
         ## in front of its line and edit the keys. Actions left off follow mpp's defaults, also\n\
         ## when a new version changes them. Applied on save.\n\
         ##\n\
         ## format: action = key, key, ...   (an empty right side unbinds the action)\n\
         ## modifiers: ctrl-  alt- (opt-)  shift-  cmd-     e.g. ctrl-c, cmd-v, shift-up, ctrl-shift-f\n\
         ## keys: a-z 0-9 symbols (? . / -) f1-f20 up down left right enter tab esc space\n\
         ##       backspace delete insert home end pgup pgdn comma\n\
         ## [bar: Copy] is the action's name on the bottom bar (search for what you see there).\n\
         ##\n\
         ## cmd- keys: most terminals keep ⌘C/⌘A for themselves. ⌘V always works (it arrives as\n\
         ##   a paste). For others, the terminal must send ⌘ with the kitty keyboard protocol\n\
         ##   (kitty, Ghostty, WezTerm...; unbind the key in the terminal first).\n\
         ##   Terminal.app does not pass ⌘ keys.\n\
         ##\n\
         ## Keys also work with the Korean input source on (ㅡ = m).\n",
    );
    for d in ACTIONS {
        let bar = SHORT.iter().find(|x| x.0 == d.name).map(|x| format!("  [bar: {}]", x.2)).unwrap_or_default();
        s += &format!("\n## {}{bar}\n# {} = {}\n", d.en, d.name, d.defaults);
    }
    s += "\n## bottom bar: the actions on the last line, in order, by the names above (the names the\n\
          ## bar shows, like Copy or Perm, work too). Those that do not fit the width are left out.\n";
    s += &format!("# bar = {BAR_DEFAULT}\n");
    s
}

/// Make sure the keys file exists (write the template); returns its path.
pub fn ensure_file() -> Option<PathBuf> {
    let p = path()?;
    if !p.exists() {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        std::fs::write(&p, template()).ok()?;
    }
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(code: TK, m: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, m)
    }

    fn list(km: &Keymap, code: TK, m: KeyModifiers) -> Option<Action> {
        km.list_action(&ev(code, m))
    }

    const N: KeyModifiers = KeyModifiers::NONE;

    #[test]
    fn defaults_cover_the_old_keys() {
        let km = Keymap::default();
        let cmd = |c| Some(C(c));
        assert_eq!(list(&km, TK::Char('ㅡ'), N), cmd(K::ToggleCheck));
        assert_eq!(list(&km, TK::Char('ㅊ'), N), cmd(K::Copy));
        assert_eq!(list(&km, TK::Char('M'), KeyModifiers::SHIFT), cmd(K::ToggleCheck));
        assert_eq!(list(&km, TK::Char('M'), N), cmd(K::ToggleCheck), "caps lock");
        assert_eq!(list(&km, TK::Char('z'), KeyModifiers::CONTROL), cmd(K::Undo));
        assert_eq!(list(&km, TK::Char('u'), N), cmd(K::Undo));
        assert_eq!(list(&km, TK::Delete, N), cmd(K::Trash));
        assert_eq!(list(&km, TK::Char('.'), N), cmd(K::ToggleHidden));
        assert_eq!(list(&km, TK::Enter, KeyModifiers::SHIFT), cmd(K::OpenWith));
        assert_eq!(list(&km, TK::Down, KeyModifiers::SHIFT), cmd(K::CursorDownFast));
        assert_eq!(list(&km, TK::Down, N), cmd(K::CursorDown));
        assert_eq!(list(&km, TK::Char('ㄹ'), N), cmd(K::Find));
        assert_eq!(list(&km, TK::Left, N), cmd(K::Parent));
        assert_eq!(list(&km, TK::Char('?'), KeyModifiers::SHIFT), cmd(K::Help));
        assert_eq!(list(&km, TK::BackTab, KeyModifiers::SHIFT), cmd(K::SwitchPane));
        assert_eq!(list(&km, TK::F(5), N), cmd(K::Copy));
        assert_eq!(list(&km, TK::Char('ㅂ'), N), Some(Action::Quit));
        assert_eq!(list(&km, TK::Char('c'), KeyModifiers::CONTROL), Some(Action::Quit));
        assert_eq!(list(&km, TK::Char('x'), N), Some(Action::Run));
        assert_eq!(list(&km, TK::Char('~'), KeyModifiers::SHIFT), Some(Action::Home));
        assert_eq!(list(&km, TK::Char('~'), N), Some(Action::Home));
        assert_eq!(list(&km, TK::Char('e'), N), Some(Action::Edit));
        assert_eq!(list(&km, TK::F(4), N), Some(Action::Edit));
        assert_eq!(list(&km, TK::Char('ㅌ'), N), Some(Action::Run));
        // Trash without a Del key (Mac keyboards): d, ⌥⌫; empty with ⌥⇧⌫.
        assert_eq!(list(&km, TK::Char('d'), N), cmd(K::Trash));
        assert_eq!(list(&km, TK::Delete, N), cmd(K::Trash));
        assert_eq!(list(&km, TK::Delete, KeyModifiers::SHIFT), Some(Action::EmptyTrash));
        if !cfg!(windows) {
            assert_eq!(list(&km, TK::Backspace, KeyModifiers::ALT), cmd(K::Trash));
            assert_eq!(list(&km, TK::Backspace, KeyModifiers::ALT | KeyModifiers::SHIFT), Some(Action::EmptyTrash));
            assert_eq!(km.label(cmd(K::Trash).unwrap()), "⌫");
        }
        // Backspace (the Mac delete key) is Trash; ← is the parent folder.
        assert_eq!(list(&km, TK::Backspace, N), cmd(K::Trash));
        assert_eq!(list(&km, TK::Char('z'), N), None);
        // The input line has its own keys: Ctrl-C copies there.
        assert_eq!(km.input_action(&ev(TK::Char('c'), KeyModifiers::CONTROL)), Some(InputAction::Copy));
        assert_eq!(km.input_action(&ev(TK::Char('v'), KeyModifiers::SUPER)), Some(InputAction::Paste));
        assert_eq!(km.input_action(&ev(TK::Char('m'), N)), None);
    }

    #[test]
    fn user_lines_replace_and_take_keys_over() {
        crate::i18n::set_lang(crate::i18n::Lang::Ko);
        let (km, w) = Keymap::from_text(
            "# 주석\n\
             copy = ctrl-c, cmd-c   # 파일 복사를 Ctrl-C로\n\
             quit = q, f10\n\
             refresh =\n\
             find = ctrl-shift-f\n",
        );
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(list(&km, TK::Char('c'), KeyModifiers::CONTROL), Some(C(K::Copy)));
        assert_eq!(list(&km, TK::Char('c'), KeyModifiers::SUPER), Some(C(K::Copy)));
        assert_eq!(list(&km, TK::Char('c'), N), None, "c no longer copies");
        assert_eq!(list(&km, TK::F(5), N), None);
        assert_eq!(list(&km, TK::Char('r'), KeyModifiers::CONTROL), None, "unbound");
        assert_eq!(list(&km, TK::Char('F'), KeyModifiers::CONTROL | KeyModifiers::SHIFT), Some(C(K::Find)));
        assert_eq!(km.label(C(K::Copy)), "Ctrl-C");
        assert_eq!(km.labels(C(K::Copy)), "Ctrl-C ⌘C");
        // A key given to another action leaves its default owner.
        let (km, _) = Keymap::from_text("undo = m\n");
        assert_eq!(list(&km, TK::Char('m'), N), Some(C(K::Undo)));
        assert_eq!(km.label(C(K::ToggleCheck)), "");
        assert!(km.help().contains("(없음)"));
    }

    #[test]
    fn bad_lines_are_reported_and_skipped() {
        crate::i18n::set_lang(crate::i18n::Lang::Ko);
        let (km, w) = Keymap::from_text("copy = ctrl-qq\nflyaway = x\nnonsense\nmove = x\nrename = x\n");
        assert_eq!(w.len(), 4, "{w:?}");
        assert!(w[0].starts_with("줄 1") && w[1].contains("flyaway") && w[2].starts_with("줄 3"));
        assert_eq!(list(&km, TK::Char('c'), N), Some(C(K::Copy)), "a bad line keeps the default");
        assert_eq!(list(&km, TK::Char('x'), N), Some(C(K::Rename)), "the later line wins");
    }

    #[test]
    fn parse_and_label() {
        let p = |s| Chord::parse(s).unwrap();
        assert_eq!(p("ctrl-shift-c").label(), "Ctrl-⇧C");
        assert_eq!(p("Cmd-V").label(), "⌘V");
        assert_eq!(p("-").key, KeyName::Char('-'));
        assert_eq!(p("ctrl--").label(), "Ctrl--");
        assert_eq!(p("shift-up").label(), "⇧↑");
        assert_eq!(p("F12").label(), "F12");
        assert_eq!(p("ㅊ"), p("c"));
        assert_eq!(p("comma").key, KeyName::Char(','));
        assert!(Chord::parse("f99").is_err());
        assert!(Chord::parse("hyper-x").is_err());
    }

    #[test]
    fn keys_file_is_ini_and_an_old_one_is_renamed() {
        let t = tempfile::tempdir().unwrap();
        assert_eq!(path_in(t.path()), t.path().join("keys.ini"));
        std::fs::write(t.path().join("keys"), "quit = x\n").unwrap();
        let p = path_in(t.path());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "quit = x\n");
        assert!(!t.path().join("keys").exists());
        // Both there: the new one wins, the old one is left alone.
        std::fs::write(t.path().join("keys"), "old").unwrap();
        assert_eq!(std::fs::read_to_string(path_in(t.path())).unwrap(), "quit = x\n");
        assert!(t.path().join("keys").exists());
    }

    #[test]
    fn template_binds_nothing_and_a_line_uncommented_changes_one_action() {
        let t = template();
        assert!(t.lines().all(|l| l.is_empty() || l.starts_with('#')), "only comments");
        assert!(t.contains(&format!("\n# trash = {TRASH_KEYS}\n")), "defaults shown");
        // The user uncomments one line and edits it.
        let edited = t.replace(&format!("# trash = {TRASH_KEYS}"), "trash = f8");
        let (km, w) = Keymap::from_text(&edited);
        assert!(w.is_empty(), "{w:?}");
        for d in ACTIONS {
            let want = if d.name == "trash" { Chord::parse("f8").unwrap().label() } else { Keymap::default().labels(d.action) };
            assert_eq!(km.labels(d.action), want, "{}", d.name);
        }
    }

    #[test]
    fn bar_line_picks_the_bottom_bar() {
        assert_eq!(Keymap::default().bar().len(), 15);
        let (km, w) = Keymap::from_text("bar = view, chmod, wide_pane, quit\n");
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(km.bar(), [Action::Cmd(Command::Preview), Action::Cmd(Command::Chmod), Action::Cmd(Command::WidePane), Action::Quit]);
        // The names the bar shows, in any language and any case, mean the same.
        let want = Keymap::from_text("bar = parent, enter_dir, settings\n").0.bar().to_vec();
        for line in ["bar = Up, Into, Setup", "bar = up, INTO, setup", "bar = 상위, 하위, 설정", "bar = 上へ, 下へ, 設定", "bar = 上级, 进入, 设置"] {
            let (km, w) = Keymap::from_text(line);
            assert!(w.is_empty(), "{line}: {w:?}");
            assert_eq!(km.bar(), want, "{line}");
        }
        // No bar name stands for two actions, in any language.
        let mut seen = std::collections::HashMap::new();
        for s in SHORT {
            for n in [s.1, s.2, s.3, s.4] {
                let prev = seen.insert(n.to_lowercase(), s.0);
                assert!(prev.is_none() || prev == Some(s.0), "{n}: {prev:?} and {}", s.0);
            }
        }
        // The template pairs each action with its bar name, one blank line apart.
        let t = template();
        assert!(t.contains("\n\n## copy to the other pane  [bar: Copy]\n# copy = c, f5\n\n"), "{t}");
        assert!(t.contains("[bar: Perm]\n# chmod = p\n"));
        assert!(t.lines().all(|l| l.is_empty() || l.starts_with("## ") || l == "##" || l.starts_with("# ")), "## explains, # is a setting");
        assert!(t.lines().filter(|l| l.starts_with("# ")).all(|l| l[2..].contains(" =") || l[2..].ends_with('=')), "every # line is a setting");
        let (km, w) = Keymap::from_text("bar =\n");
        assert!(w.is_empty() && km.bar().is_empty(), "an empty bar is allowed");
        for bad in ["bar = view, nope", "bar = input.copy"] {
            let (km, w) = Keymap::from_text(bad);
            assert_eq!(w.len(), 1, "{bad}");
            assert_eq!(km.bar().len(), 15, "a bad line keeps the default bar");
        }
        // Every list action has a bar label; input actions do not.
        for d in ACTIONS {
            assert_eq!(short(d.action).is_some(), !d.action.is_input(), "{}", d.name);
        }
    }

    #[test]
    fn template_is_the_defaults() {
        let (km, w) = Keymap::from_text(&template());
        assert!(w.is_empty(), "{w:?}");
        for d in ACTIONS {
            assert_eq!(km.labels(d.action), Keymap::default().labels(d.action), "{}", d.name);
        }
    }
}
