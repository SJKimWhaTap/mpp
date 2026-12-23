# Changelog

All notable changes to mpp. Versions follow [Semantic Versioning](https://semver.org/).
The section for a version becomes the text of its GitHub release.

## [Unreleased]

## [0.1.11] - 2026-12-22

### Changed
- A new keys file is easier to read: `##` lines explain, `#` lines are settings left off, one blank line between
  actions, and each action shows its name on the bottom bar (`## copy to the other pane  [bar: Copy]`). The help
  screen shows each action's name in the file.
- The `bar` line also takes the names the bar shows (`Perm`, and in Korean, Japanese and Chinese).

## [0.1.10] - 2026-12-22

### Added
- The bottom bar can be chosen: a `bar = view, copy, chmod, ...` line in `keys.ini` lists its actions in order. Every
  action (other than the input line ones) has a short name for it, and a click on the bar runs any of them.

## [0.1.9] - 2026-12-22

### Changed
- The keys file is now `keys.ini`, so editors such as vim and VS Code color it (comments, action names, keys).
  An existing `keys` file is renamed on the first start.
- A new keys file lists the default keys commented out, so actions you have not changed follow new defaults. A file
  written by an older version still pins every action to the keys of that version (for example `trash = delete, f8`
  from before 0.1.5 keeps Backspace from moving to Trash on macOS and Linux): delete the lines you did not change, or
  delete the file and let mpp write a new one.

## [0.1.8] - 2026-12-22

### Added
- `p`: change permissions (chmod) of the checked items or the cursor item: octal (`755`) or symbolic (`u+x,go-w`,
  `a=rX`), `-R` for folder contents, undo with `u`. On Windows it sets or clears read-only.

## [0.1.7] - 2026-12-22

### Added
- `3`: two panes where the active one takes two thirds of the width (2:1, follows `Tab`), next to `1` (one pane)
  and `2` (1:1). The layout is kept for the next start.

### Changed
- Releases no longer wait for GitHub's macOS runner: Linux and Windows are published first and the macOS archive
  is attached when its build runs (or with `scripts/release-macos.sh` from a Mac). Until then the install script and
  the download page give Macs the newest release that has a macOS build.
- The startup notice stays until a key is pressed (or a click) instead of closing after 8 seconds.

## [0.1.6] - 2026-12-22

### Added
- Built-in viewer for `Space` on text files: full screen, read-only, with syntax colors, line numbers, search (`/` `n`
  `N`, smartcase), wrap on/off (`w`), `e` to edit and reload, `less`/vim keys. Colors for ~200 languages from the
  grammars `bat` uses (C, Java, Python, Go, XML, YAML, JSON, INI/`.conf`, `.properties`, shell, SQL, Markdown, logs...)
  and the VIRCA ActionBook (`.book` `.act`), ActionFlow (`.flow`) and ActionPage (`.page` `.actdoc`) grammars, in the
  colors of the VIRCA vim syntax. Your editor from settings still takes over when set.
- `e` (F4) edits the file under the cursor: the editor from settings, else `$VISUAL`, `$EDITOR`, `vi` (Notepad on
  Windows).

### Changed
- Without an editor in settings, `Space` uses the built-in viewer instead of `less` (Notepad on Windows).

## [0.1.5] - 2026-12-22

### Added
- `~` goes to the home folder.
- A Group column next to Owner, on by default; turn it off or move it in settings like the others.

### Changed
- Columns are drawn in `ls -l` order by default (mode, owner, group, size, date). Which columns fit a narrow pane is
  still decided by size, date, mode, owner, group. A saved custom order is kept.
- Linux uses the same Trash keys as macOS (`⌫` first, `d`, `⌥⌫`): it is often reached over ssh from a Mac keyboard,
  which has no Del. Windows keeps `Del` first.

## [0.1.4] - 2026-12-22

### Added
- Trash keys for keyboards without Del: Backspace (the Mac `delete` key) and `d` everywhere, `⌥⌫` / `⌘⌫` on a Mac
  (empty the Trash: `⌥⇧⌫`).
- `x` runs the file under the cursor in the terminal, in its folder, then shows the exit code and waits for Enter.

### Changed
- Backspace no longer goes to the parent folder (use `←`); it moves to the Trash, after asking.
- The info line colors each field: the file name, permission letters, owner, group, size and date.

## [0.1.3] - 2026-12-22

### Changed
- Korean, Japanese and Chinese dates use dashes (`2025-12-20`, `12-20 22:20`); English keeps slashes.
- The info line shows the time to the millisecond: `2026-12-20 22:20:05.123`, in English `Dec 20, 2026 22:20:05.123`.

## [0.1.2] - 2026-12-22

### Added
- Reorder columns in settings with `⇧↑` / `⇧↓`.

### Changed
- The name column is sized to the folder's longest name, so the columns turned on in settings get the rest of the
  width; a column with no room is marked "(no room)" in settings.

## [0.1.1] - 2026-12-22

### Added
- Empty Trash (`⇧Del`, right-click menu, settings), confirmed with Cancel preselected.
- Settings: dates as "time ago" (`5d4h`, `2y3mo`), and which columns to show (size, modified, mode, owner).
- mpp's working directory follows the active pane.

### Changed
- Korean dates as `2025/12/20` and `12/20 22:20`.
- Dates from other years are a shade grayer than this year's.
- Long menus scroll to the selected item on small screens.

## [0.1.0] - 2026-12-21

First public release.

### Added
- Two-pane terminal file manager: cursor and checks kept apart, copy / move to the other pane (always confirmed),
  rename, new folder, move to Trash, undo.
- Safe file operations: renames that never replace, exclusive creates, identity checks before every step.
- Filter (`/`) and find in all subfolders (`f`).
- Open with the default app, Open With, view (`Space`), editable path header, info line with permissions and owner.
- Mouse support, English / Korean / Japanese / Chinese UI with per-language date formats (24-hour clock), Korean input source keys, NFD file names shown composed.
- Every hotkey configurable in a text file, applied on save.
- Platforms: macOS (Apple silicon), Linux x86_64 and arm64 (static), Windows x64 and arm64.
