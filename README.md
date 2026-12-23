# mpp

A keyboard-first, two-pane file manager for the terminal.
Written in Rust. Runs on **macOS** (Apple silicon), **Linux** (x86_64 / arm64) and **Windows**.

**[Download](https://sjkimwhatap.github.io/mpp/)** · [Install](docs/INSTALL.md) · [Usage](docs/USAGE.md) · [Changelog](CHANGELOG.md)

![mpp: two panes, three files checked to move into the other pane](docs/images/main.svg)

```sh
mpp                      # current folder on the left, last session on the right
mpp ~/Downloads          # a folder
mpp ~/Downloads ~/Work   # both panes
mpp ./server.log         # its folder, cursor on the file
mpp --keys               # path of your hotkeys file
```

## A note on MDIR

mpp is made with respect for MDIR, the DOS file manager created in Korea in the early 1990s, and for its developer.
mpp is an independent implementation and is not affiliated with MDIR.

## Features

- Two panes; cursor and checks are separate (check with `M`, act on checked items or the cursor row).
- Copy / move to the other pane (always confirmed), rename, new folder, permissions (chmod), move to Trash, **undo**.
  File operations never overwrite silently: no-replace renames, exclusive creates, identity checks before every step.
- `/` filters the current folder as you type; `f` **finds** by part of a name in all subfolders (in the background).
- Open with the default app (`Enter`), choose another app and set it as the default (`o`),
  view text in the **built-in viewer** with syntax colors for ~200 languages and the VIRCA ActionBook / ActionFlow /
  ActionPage files (`Space`), everything else in Quick Look / the default app.
- Full path at the top of each pane — click it to edit, copy or paste a path.
- Info line with permissions, owner, group, exact size and time; size, date, mode, owner and group columns as room allows (choose them in settings).
- Mouse: click, double-click, `⇧`-click ranges, right-click menu, wheel, clickable shortcut bar.
- English (default), Korean, Japanese and Chinese UI, with dates in each language's format. Keys keep working with the Korean input source on (ㅡ = M, ㅊ = C, …),
  and decomposed (NFD) Hangul file names are shown composed.
- **Every hotkey can be changed** in a plain text file, applied on save.

## Tour

### Two panes, cursor and checks

The left pane is active (blue path bar). The cursor (blue row) and the checks (orange ✓) are separate:
`M` checks the cursor row and moves down, so you can check several files and still look around.
Commands act on the checked items, or on the cursor row when nothing is checked. The info line shows the
cursor item's full path, permissions, owner, exact size and time; the status line shows the checked count,
their total size and where `C` / `V` would send them.

### Copy and move — always confirmed

`C` copies and `V` moves the checked items to the other pane. A dialog shows what goes where; `Enter`
confirms, `Esc` cancels. Nothing is overwritten silently: if a name already exists, mpp asks.
`u` undoes the last copy, move, rename, new folder, permission change or Trash.

![Move 3 items to the other pane](docs/images/move.svg)

### Right-click menu

Right-click a row for the commands that apply to it. On a checked row the menu acts on all checked items
("Copy 3 to other pane"). The shortcut bar at the bottom is clickable too.

![Right-click menu on three checked files](docs/images/menu.svg)

### Find in all subfolders

`f` finds by part of a name in the current folder and every folder below it, in the background, so you
can keep working. The matched part is highlighted; `Enter` jumps to the file in its folder.

![Find "billing" in Downloads](docs/images/find.svg)

### One pane with details

`1` shows one wide pane with permission, owner and group columns, `2` two even panes, `3` two panes where the active
one takes two thirds of the width (it follows `Tab`). The layout is kept for the next start.
`/` filters the current folder as you type; `.` shows hidden files.

![One pane with permission and owner columns](docs/images/one-pane.svg)

### Built-in viewer

`Space` on a text file opens it full screen with syntax colors, line numbers and search (`/`, `n`, `N`); `w` wraps long
lines, `e` opens your editor, `q` closes. Colors come from the grammars `bat` uses (C, Java, Python, Go, XML, YAML,
JSON, INI/`.conf`, `.properties`, shell, SQL, Markdown, logs and ~190 more) plus the VIRCA ActionBook (`.book` `.act`),
ActionFlow (`.flow`) and ActionPage (`.page` `.actdoc`) grammars, in the same colors as the VIRCA vim syntax.

![The viewer on an ActionBook file](docs/images/viewer.svg)

![The viewer on a Java file](docs/images/viewer-java.svg)

### Settings and languages

`s` opens settings: the language, dates as *date and time* or *time ago* (`5d4h`), which columns to show and in what order
(size, modified, mode, owner, group), an editor for `Space` instead of the built-in viewer,
**Empty Trash…**, and **Edit keys…** to change any hotkey.

![Settings](docs/images/settings.svg)

The UI follows your system language — English, Korean, Japanese or Chinese — with dates in that
language's style. Choose another in settings; it is remembered.

| 한국어 | 日本語 | 中文 |
|---|---|---|
| ![Korean](docs/images/korean.svg) | ![Japanese](docs/images/japanese.svg) | ![Chinese](docs/images/chinese.svg) |

### Help

`?` (or `F1`) lists every key and mouse action with your current bindings.

![Help screen](docs/images/help.svg)

## Common tasks

| To… | Do |
|---|---|
| Copy some files to another folder | open the folder in the other pane (`Tab`, then `g` to type a path), come back with `Tab`, check with `M`, press `C`, `Enter` |
| Move everything matching a pattern | `/` and type part of the name, `Ctrl-A` to check all shown, `V`, `Enter` |
| Find a file somewhere below | `f`, type part of the name, `Enter`, then `Enter` on a result to go there |
| Undo a mistake | `u` (or `Ctrl-Z`); moving to Trash can be undone on macOS and Linux (on Windows, restore from the Recycle Bin) |
| Rename | `R` (or `F2`), edit, `Enter` |
| Make a script executable, or close files to others | `p`, type `u+x` (or `755`, `go-rwx`; `-R 755` for a folder and everything inside), `Enter` |
| Open with another app, and make it the default | `o`, pick the app, answer "Always open … files with it?" (macOS, Linux) |
| Copy the full path of a file | `y`, or click the path bar at the top and copy |
| Jump to a folder by path | `g` (or click the path bar), type or paste, `Enter` |
| Choose what the bottom bar shows | `s` → Edit keys, uncomment the `bar = ...` line at the end and list actions, e.g. `bar = view, copy, move, chmod, trash, find, quit` (each action in the file shows its bar name: `[bar: Perm]`) |
| Use a Ctrl/⌘ key you like | `s` → **Edit keys…**, change the line, save |

More in the [usage guide](docs/USAGE.md), including the mouse, the input line and the FAQ.

## Keys

| Key | Action |
|---|---|
| ↑ ↓ · ⇧↑ ⇧↓ · PgUp PgDn · Home End | move (⇧: 5 rows) |
| ←, → | parent folder, into folder |
| ~ | home folder |
| Enter, o, x | open, open with, run the file in the terminal |
| Space | view (built-in viewer: `/` search, `w` wrap, `e` edit, `q` close) |
| e (F4) | edit in your editor (`$EDITOR`, else vi) |
| Tab, 1 / 2 / 3 | switch pane, one pane / 1:1 / 2:1 (active pane wide) |
| M, Ctrl-A, Esc | check, check all, release one layer |
| /, f, g | filter, find, edit path |
| C V R N (F5 F6 F2 F7) | copy, move, rename, new folder |
| p | permissions (chmod) |
| ⌫ (Mac delete), d, ⌥⌫, Del (F8) | Trash (asks first) |
| u (Ctrl-Z) | undo |
| ⌥⇧⌫, ⇧Del | empty the Trash (asks first) |
| . , Ctrl-R, y | hidden files, refresh, copy path |
| s, ? (F1), q (F10) | settings, help, quit |

### Custom hotkeys

Open **s → Edit keys** (or run `mpp --keys` for the path). The first time, mpp writes a file listing every
action with its default keys. Lines you change override the defaults; saving applies them immediately.

```text
copy = ctrl-c, cmd-c          # copy files with Ctrl-C / ⌘C (plain c is released)
quit = q, f10
input.copy = ctrl-c, cmd-c    # input line copy / paste
input.paste = ctrl-v, cmd-v
refresh =                     # empty: unbound
```

Modifiers: `ctrl- alt- shift- cmd-`. ⌘V always works (it arrives as a paste). Other ⌘ keys reach mpp only if
the terminal sends them with the kitty keyboard protocol (kitty, Ghostty, WezTerm… with the terminal's own
binding removed); Terminal.app keeps them for itself.

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/SJKimWhaTap/mpp/main/scripts/install.sh | sh   # macOS, Linux
irm https://raw.githubusercontent.com/SJKimWhaTap/mpp/main/scripts/install.ps1 | iex          # Windows PowerShell
```

Or download an archive from the [download page](https://sjkimwhatap.github.io/mpp/) / GitHub releases
(details: [docs/INSTALL.md](docs/INSTALL.md)):

| Platform | Archive |
|---|---|
| macOS, Apple silicon | `mpp-<version>-macos-arm64.tar.gz` |
| Linux x86_64 (amd64) | `mpp-<version>-linux-amd64.tar.gz` (static, any distribution) |
| Linux arm64 (aarch64) | `mpp-<version>-linux-arm64.tar.gz` (static, any distribution) |
| Windows x64 / arm64 | `mpp-<version>-windows-amd64.zip`, `…-windows-arm64.zip` |

Pushing a `v*` tag builds all of them and publishes the release ([docs/RELEASING.md](docs/RELEASING.md)).

## Build

Requires Rust (stable).

```sh
cargo test --workspace
cargo run -p mpp -- ~/Downloads
cargo install --path cli         # installs `mpp` into ~/.cargo/bin
```

If your `cargo` is an x86_64 build (e.g. Homebrew's) running under Rosetta, linking fails; use
`scripts/cargo`, which calls the native `stable-aarch64-apple-darwin` toolchain.

## Layout

| Crate | Role |
|---|---|
| `crates/mpp-core` | pane state (cursor, checks, filter, sort), commands — no UI, no unsafe |
| `crates/mpp-fs` | listing, safe copy / move / trash / rename / new folder, undo |
| `crates/mpp-sys` | the OS layer, one module per OS: Trash, no-replace rename, copy with metadata, file types and apps, users, clipboard |
| `cli` (`mpp`) | terminal UI (ratatui + crossterm), keymap, find, settings, session |

Settings, session and keys: `~/Library/Application Support/mpp/` (macOS), `$XDG_CONFIG_HOME/mpp` or
`~/.config/mpp` (Linux), `%APPDATA%\mpp` (Windows).

## Platforms

One repository and one workspace: the UI and core are shared, and everything OS-specific lives in
`mpp-sys`. Intel Macs are not a target.

| | macOS | Linux | Windows |
|---|---|---|---|
| Trash, undo | Trash, undoable | freedesktop Trash (same as GNOME Files, Dolphin), undoable | Recycle Bin; restore from there |
| Rename without replacing | `renamex_np` | `renameat2(RENAME_NOREPLACE)` | `MoveFileExW` |
| Copy | `copyfile` (clones, xattrs, ACL) | data, mode, times, xattrs | `CopyFileExW` |
| Open / Open With | Launch Services | `xdg-open`, `.desktop` files, `xdg-mime` | shell, system "Open with" |
| Space on non-text | Quick Look | default app | default app |
| Clipboard | pbcopy | wl-copy / xclip / xsel, else OSC 52 | Win32 clipboard |
| Owner and group columns | yes | yes | not shown |

On Linux without a desktop session (ssh, console), opening files in GUI apps is not available;
viewing text, copying paths (through OSC 52) and all file operations work.

## License

Copyright 2026 held by the developer, SungJo Kim (sjkim@whatap.io). Apache License 2.0 — see [LICENSE](LICENSE) and [NOTICE](NOTICE).
