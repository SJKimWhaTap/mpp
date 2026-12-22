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

//! mpp — keyboard-first two-pane file manager for the terminal (macOS, Linux, Windows).
//!
//! ```text
//! mpp                         current folder on the left
//! mpp ~/Downloads             a folder
//! mpp ~/Downloads ~/Documents both panes
//! mpp ./server.log            its folder, cursor on the file
//! ```

mod find;
mod format;
mod highlight;
mod i18n;
mod keymap;
mod keys;
mod session;
mod settings;
mod state;
#[cfg(test)]
mod svg;
mod tui;
mod viewer;

use std::io::{stdout, IsTerminal};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event,
    KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};
use ratatui::DefaultTerminal;

fn usage() -> &'static str {
    i18n::tr(
        "사용법: mpp [왼쪽 경로] [오른쪽 경로]\n\n\
         mpp                   현재 폴더를 왼쪽에 열기 (오른쪽은 지난번 폴더)\n\
         mpp ~/Downloads       지정 폴더 열기\n\
         mpp A B               양쪽 폴더를 한 번에 지정\n\
         mpp ./server.log      그 폴더를 열고 파일에 커서\n\n\
         mpp --keys            단축키 파일 경로 (없으면 기본값으로 만듦)\n\n\
         실행 중 ? 로 키와 마우스 도움말, q 로 종료",
        "usage: mpp [left path] [right path]\n\n\
         mpp                   current folder on the left (right: last session)\n\
         mpp ~/Downloads       open a folder\n\
         mpp A B               both panes\n\
         mpp ./server.log      its folder, cursor on the file\n\n\
         mpp --keys            path of the keys file (created with defaults)\n\n\
         Press ? inside for keys and mouse, q to quit",
        "使い方: mpp [左のパス] [右のパス]\n\n\
         mpp                   現在のフォルダを左に開く (右は前回のフォルダ)\n\
         mpp ~/Downloads       指定したフォルダを開く\n\
         mpp A B               両方のペインを指定\n\
         mpp ./server.log      そのフォルダを開き、ファイルにカーソル\n\n\
         mpp --keys            キーファイルのパス (なければ既定値で作成)\n\n\
         実行中は ? でキーとマウスのヘルプ、q で終了",
        "用法：mpp [左侧路径] [右侧路径]\n\n\
         mpp                   在左侧打开当前文件夹（右侧为上次的文件夹）\n\
         mpp ~/Downloads       打开指定文件夹\n\
         mpp A B               同时指定两侧文件夹\n\
         mpp ./server.log      打开其所在文件夹并将光标放在该文件上\n\n\
         mpp --keys            快捷键文件路径（不存在则用默认值创建）\n\n\
         运行中按 ? 查看按键和鼠标帮助，按 q 退出",
    )
}

fn initial_lang(settings: &settings::Settings) -> i18n::Lang {
    if let Some(l) = settings.lang {
        return l;
    }
    // The first locale variable that is set decides, as in POSIX; C/POSIX
    // or a language mpp lacks falls through to the OS's preferred languages.
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(v) = std::env::var(var) {
            if v.is_empty() {
                continue;
            }
            if let Some(l) = i18n::Lang::from_tag(&v) {
                return l;
            }
            break;
        }
    }
    let langs = mpp_sys::preferred_languages();
    i18n::Lang::from_preferred(langs.iter().map(String::as_str))
}

fn enter_screen(keyboard_flags: bool) -> std::io::Result<()> {
    terminal::enable_raw_mode()?;
    execute!(stdout(), EnterAlternateScreen, EnableMouseCapture, EnableBracketedPaste)?;
    if keyboard_flags {
        // Lets terminals that support it report ⇧Return distinctly.
        let _ = execute!(stdout(), PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES));
    }
    Ok(())
}

fn leave_screen(keyboard_flags: bool) {
    if keyboard_flags {
        let _ = execute!(stdout(), PopKeyboardEnhancementFlags);
    }
    let _ = execute!(stdout(), DisableBracketedPaste, DisableMouseCapture, LeaveAlternateScreen);
    let _ = terminal::disable_raw_mode();
}

/// Leave the screen, run a shell command in this terminal (editor, pager),
/// then come back.
fn run_external(term: &mut DefaultTerminal, line: &str, kb: bool, pause: bool) {
    leave_screen(kb);
    let status = mpp_sys::shell::command(line).status();
    if pause {
        // Keep the program's output on screen until Enter.
        let code = match &status {
            Ok(s) => s.code().map_or_else(|| s.to_string(), |c| c.to_string()),
            Err(e) => e.to_string(),
        };
        print!(
            "\n[{}] {}",
            crate::trf!("종료 코드 {code}", "exit {code}", "終了コード {code}", "退出码 {code}"),
            i18n::tr("Enter를 누르면 mpp로 돌아갑니다", "Press Enter to return to mpp", "Enter で mpp に戻ります", "按 Enter 返回 mpp")
        );
        let _ = std::io::Write::flush(&mut std::io::stdout());
        let mut s = String::new();
        let _ = std::io::stdin().read_line(&mut s);
    }
    let _ = enter_screen(kb);
    let _ = term.clear();
    if let Err(e) = status {
        eprintln!("{e}");
    }
}

fn run(app: &mut tui::App) -> std::io::Result<()> {
    let kb = terminal::supports_keyboard_enhancement().unwrap_or(false);
    let mut term = ratatui::init();
    // ratatui::init entered raw mode and the alternate screen; add the rest.
    let _ = enter_screen(kb);
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        leave_screen(kb);
        prev(info);
    }));
    let result = (|| -> std::io::Result<()> {
        while !app.quit {
            app.sync_cwd();
            term.draw(|f| app.draw(f))?;
            let timeout = match app.splash_until {
                Some(t) => t.saturating_duration_since(Instant::now()).max(Duration::from_millis(10)),
                // A running find fills its list in the background: redraw often.
                None if app.searching() => Duration::from_millis(100),
                // "Time ago" dates count seconds.
                None if app.st.settings.relative_dates => Duration::from_secs(1),
                None => Duration::from_secs(3600),
            };
            if event::poll(timeout)? {
                match event::read()? {
                    Event::Key(k) => app.on_key(k),
                    Event::Mouse(m) => app.on_mouse(m),
                    Event::Paste(p) => app.on_paste(&p),
                    _ => {}
                }
            } else if app.splash_until.is_some_and(|t| Instant::now() >= t) {
                app.splash_until = None;
            }
            if let Some(line) = app.run_external.take() {
                let pause = std::mem::take(&mut app.pause_after);
                run_external(&mut term, &line, kb, pause);
                // e.g. the keys file was just edited
                app.check_keys();
            }
        }
        Ok(())
    })();
    leave_screen(kb);
    ratatui::restore();
    result
}

fn main() -> ExitCode {
    let settings = settings::Settings::load();
    i18n::set_lang(initial_lang(&settings));

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{}", usage());
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "--keys") {
        // Where the hotkeys live (written with every default if missing).
        match keymap::ensure_file() {
            Some(p) => {
                println!("{}", p.display());
                let (_, w) = keymap::Keymap::load_file(&p);
                for line in w {
                    eprintln!("{line}");
                }
            }
            None => return ExitCode::FAILURE,
        }
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "-V" || a == "--version") {
        println!("mpp {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if !stdout().is_terminal() {
        eprintln!("{}", i18n::tr("mpp는 터미널에서 실행해야 합니다", "mpp must run in a terminal", "mpp はターミナルで実行してください", "mpp 必须在终端中运行"));
        return ExitCode::FAILURE;
    }
    if args.len() > 2 {
        eprintln!("{}", usage());
        return ExitCode::FAILURE;
    }

    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
    let saved = session::load();
    let req = session::from_args(&args);
    for p in req.left.iter().chain(req.right.iter()) {
        if !p.is_dir() {
            eprintln!("{}", trf!("경로가 없습니다: {}", "No such folder: {}", "フォルダがありません: {}", "文件夹不存在：{}", p.display()));
            return ExitCode::FAILURE;
        }
    }
    let left = req.left.clone().unwrap_or_else(|| cwd.clone());
    let right = req.right.clone().or_else(|| saved.map(|(_, r)| r)).unwrap_or_else(|| cwd.clone());

    let mut st = state::State::new(left.clone(), right);
    st.settings = settings;
    if let Some(name) = &req.cursor {
        st.open_location(0, &left, Some(name));
    }
    let mut app = tui::App::new(st);
    let (keys, problems) = keymap::Keymap::load();
    app.keymap = keys;
    if !problems.is_empty() {
        app.st.message = trf!("단축키 파일 문제 {}건: {}", "{} problems in the keys file: {}", "キーファイルの問題 {} 件: {}", "快捷键文件有 {} 处问题：{}", problems.len(), problems.join(" · "));
    }
    if std::env::var_os("MPP_NO_SPLASH").is_none() {
        app.splash_until = Some(Instant::now() + tui::SPLASH);
    }
    let result = run(&mut app);
    session::save(app.st.panes[0].dir(), app.st.panes[1].dir());
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mpp: {e}");
            ExitCode::FAILURE
        }
    }
}
