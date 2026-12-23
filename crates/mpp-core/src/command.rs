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

//! Key routing and the Esc layer order.
//!
//! Single-letter commands are decided by **physical key position** (the UI
//! layer translates a macOS keyCode into [`KeyCode::Letter`]), so they work
//! with the Korean input source on. In text input mode every key belongs to
//! the text field: no command fires, so typing `v` while renaming never moves
//! a file.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyCode {
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
    Return,
    Tab,
    Escape,
    Space,
    Backspace,
    /// A letter key by physical (ANSI) position, always uppercase ASCII.
    Letter(char),
    Digit(u8),
    Slash,
    Period,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub code: KeyCode,
    pub cmd: bool,
    pub shift: bool,
}

impl Key {
    pub const fn plain(code: KeyCode) -> Self {
        Key { code, cmd: false, shift: false }
    }
    pub const fn cmd(code: KeyCode) -> Self {
        Key { code, cmd: true, shift: false }
    }
    pub const fn shift(code: KeyCode) -> Self {
        Key { code, cmd: false, shift: true }
    }
    pub const fn cmd_shift(code: KeyCode) -> Self {
        Key { code, cmd: true, shift: true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    CursorUp,
    CursorDown,
    /// ⇧↑ / ⇧↓: move several rows at once (FAST_STEP).
    CursorUpFast,
    CursorDownFast,
    PageUp,
    PageDown,
    CursorHome,
    CursorEnd,
    /// ← : go to the parent folder.
    Parent,
    /// → : enter the folder under the cursor (files: nothing).
    EnterDir,
    /// Return: enter folder or open file with the default macOS app.
    Open,
    /// ⇧Return: choose the application to open the file with.
    OpenWith,
    SwitchPane,
    OnePane,
    TwoPanes,
    /// Two panes, the active one two thirds wide.
    WidePane,
    /// Change permissions of the targets.
    Chmod,
    ToggleCheck,
    CheckAll,
    Escape,
    Preview,
    StartFilter,
    /// Find by part of a name in all subfolders.
    Find,
    GoToPath,
    Copy,
    Move,
    Rename,
    NewFolder,
    Trash,
    Undo,
    ToggleHidden,
    Refresh,
    CopyPath,
    Help,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputMode {
    /// Browsing the list: single-letter commands are live.
    List,
    /// A text field has focus (filter, path, rename, new folder).
    Text,
}

#[derive(Debug, Default)]
pub struct CommandRouter;

/// Rows moved by ⇧↑ / ⇧↓.
pub const FAST_STEP: isize = 5;

impl CommandRouter {
    pub fn route(&self, key: Key, mode: InputMode) -> Option<Command> {
        if mode == InputMode::Text {
            return None;
        }
        use Command::*;
        use KeyCode as K;
        let c = match (key.cmd, key.shift, key.code) {
            (false, false, K::Up) => CursorUp,
            (false, false, K::Down) => CursorDown,
            (false, true, K::Up) => CursorUpFast,
            (false, true, K::Down) => CursorDownFast,
            (false, false, K::PageUp) | (true, false, K::Up) => PageUp,
            (false, false, K::PageDown) | (true, false, K::Down) => PageDown,
            (false, false, K::Home) => CursorHome,
            (false, false, K::End) => CursorEnd,
            (false, false, K::Left) => Parent,
            (false, false, K::Right) => EnterDir,
            (false, false, K::Return) => Open,
            (false, true, K::Return) => OpenWith,
            (false, false, K::Tab) => SwitchPane,
            (false, false, K::Escape) => Escape,
            (false, false, K::Space) => Preview,
            (false, false, K::Slash) => StartFilter,
            (false, false, K::Letter('F')) | (true, false, K::Letter('F')) => Find,
            (false, true, K::Slash) => Help,
            (false, false, K::Letter('M')) => ToggleCheck,
            (false, false, K::Letter('C')) => Copy,
            (false, false, K::Letter('V')) => Move,
            (false, false, K::Letter('R')) => Rename,
            (false, false, K::Letter('N')) => NewFolder,
            (true, false, K::Digit(1)) => OnePane,
            (true, false, K::Digit(2)) => TwoPanes,
            (true, false, K::Digit(3)) => WidePane,
            (true, false, K::Letter('A')) => CheckAll,
            (true, false, K::Letter('L')) => GoToPath,
            (true, false, K::Letter('Z')) => Undo,
            (true, false, K::Letter('R')) => Refresh,
            (true, false, K::Backspace) => Trash,
            (true, true, K::Period) => ToggleHidden,
            (true, true, K::Letter('C')) => CopyPath,
            _ => return None,
        };
        Some(c)
    }
}

/// What is currently open, from the outermost layer inward.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UiLayers {
    pub dialog: bool,
    pub preview: bool,
    pub input: bool,
    pub filter: bool,
    pub checks: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EscapeLayer {
    Dialog,
    Preview,
    Input,
    Filter,
    Checks,
}

impl UiLayers {
    /// Esc releases exactly one layer, in this order:
    /// dialog → preview → input → filter → checks.
    /// The filter goes before the checks so one Esc never throws away a
    /// carefully built selection.
    pub fn escape_target(&self) -> Option<EscapeLayer> {
        if self.dialog {
            Some(EscapeLayer::Dialog)
        } else if self.preview {
            Some(EscapeLayer::Preview)
        } else if self.input {
            Some(EscapeLayer::Input)
        } else if self.filter {
            Some(EscapeLayer::Filter)
        } else if self.checks {
            Some(EscapeLayer::Checks)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: CommandRouter = CommandRouter;

    #[test]
    fn single_letters_by_physical_key() {
        let k = |c| Key::plain(KeyCode::Letter(c));
        assert_eq!(R.route(k('M'), InputMode::List), Some(Command::ToggleCheck));
        assert_eq!(R.route(k('C'), InputMode::List), Some(Command::Copy));
        assert_eq!(R.route(k('V'), InputMode::List), Some(Command::Move));
        assert_eq!(R.route(k('Q'), InputMode::List), None);
    }

    #[test]
    fn text_mode_disables_every_command() {
        for code in [
            KeyCode::Letter('V'),
            KeyCode::Letter('M'),
            KeyCode::Return,
            KeyCode::Escape,
            KeyCode::Space,
        ] {
            assert_eq!(R.route(Key::plain(code), InputMode::Text), None);
            assert_eq!(R.route(Key::cmd(code), InputMode::Text), None);
        }
    }

    #[test]
    fn modifier_commands() {
        assert_eq!(R.route(Key::cmd(KeyCode::Backspace), InputMode::List), Some(Command::Trash));
        assert_eq!(R.route(Key::plain(KeyCode::Backspace), InputMode::List), None);
        assert_eq!(R.route(Key::cmd_shift(KeyCode::Period), InputMode::List), Some(Command::ToggleHidden));
        assert_eq!(R.route(Key::cmd_shift(KeyCode::Letter('C')), InputMode::List), Some(Command::CopyPath));
        assert_eq!(R.route(Key::cmd(KeyCode::Letter('C')), InputMode::List), None);
        assert_eq!(R.route(Key::shift(KeyCode::Slash), InputMode::List), Some(Command::Help));
        assert_eq!(R.route(Key::cmd(KeyCode::Digit(3)), InputMode::List), Some(Command::WidePane));
    }

    #[test]
    fn escape_order_filter_before_checks() {
        let all = UiLayers { dialog: true, preview: true, input: true, filter: true, checks: true };
        assert_eq!(all.escape_target(), Some(EscapeLayer::Dialog));
        let fc = UiLayers { filter: true, checks: true, ..Default::default() };
        assert_eq!(fc.escape_target(), Some(EscapeLayer::Filter));
        let c = UiLayers { checks: true, ..Default::default() };
        assert_eq!(c.escape_target(), Some(EscapeLayer::Checks));
        assert_eq!(UiLayers::default().escape_target(), None);
    }
}
