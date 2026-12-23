# Using mpp

[Install](INSTALL.md)

mpp is a two-pane file manager for the terminal: pick files in one pane, look at the destination in the other,
copy or move. Press `?` inside for the keys and mouse actions currently in effect.

## Start

```sh
mpp                      # current folder on the left, last session on the right
mpp ~/Downloads          # a folder
mpp ~/Downloads ~/Work   # both panes
mpp ./server.log         # its folder, cursor on the file
mpp --keys               # path of your keys file, keys.ini (created with the defaults commented out)
mpp --version
```

Quit with `q` (or F10, Ctrl-Q, Ctrl-C). Both folders are restored next time.

## The screen

- Each pane shows its **full path** on top (blue in the active pane; click it to edit). `Tab` switches panes.
- The name column takes what the folder's longest name needs; the other columns fill the rest as far as they fit, picked
  in this order: size, date, permission, owner, group. They are drawn as `ls -l` draws them: permission, owner, group,
  size, date. The **info line** below the panes shows everything about the cursor row.
- Folders end in `/`, links in `@`; the cursor is the blue row, checks are orange ✓.
- The date column shows the time for items from this year and the year for older ones; dates with a year are a shade grayer, so recent items stand out.
- mpp's working directory follows the active pane: switching panes or folders changes it, so commands started from
  mpp (your editor, `less`) start in that folder.

## Cursor and checks

The one rule to know: **actions apply to the checked items if there are any, otherwise to the cursor row.**
Every confirmation shows the names and the count before anything happens.

| Key | Action |
|---|---|
| `M` | check and move down |
| `Ctrl-A` | check all visible |
| `Esc` | release one layer: filter → checks |

## Moving around

| Key | Action |
|---|---|
| `↑` `↓` / `⇧↑` `⇧↓` | one row / five rows |
| `PgUp` `PgDn` `Home` `End` | page, top, bottom |
| `→` / `←` | into the folder / parent (cursor on the folder you left) |
| `~` | home folder |
| `Enter` | enter a folder, open a file with its default app |
| `Tab` | switch pane |
| `1` / `2` / `3` | one pane / two even panes (1:1) / two panes with the active one two thirds wide (2:1, follows `Tab`); kept for the next start |
| `g`, `Ctrl-L`, click the path | type a path; a file path opens its folder with the cursor on it |
| `.` | show / hide hidden files |
| `Ctrl-R` | refresh |

## Filter and find

- `/` **filter** the current folder as you type; `Esc` clears it.
- `f` **find** by part of a name in all subfolders (background, case-insensitive, shallow results first). Enter on a
  result goes there. Symlinks are not followed and other disks are not entered.

## File operations

| Key | Action |
|---|---|
| `C` (F5) | copy to the other pane |
| `V` (F6) | move to the other pane |
| `R` (F2) | rename |
| `N` (F7) | new folder |
| `p` | permissions (chmod) of the checked items or the cursor item |
| `⌫` (Backspace, the Mac `delete` key), `d`, `⌥⌫`, `⌘⌫`, `Del` (F8); on Windows `Del` first | move to Trash (asks first) |
| `u`, `Ctrl-Z` | undo |
| `⌥⇧⌫`, `⌘⇧⌫`, `⇧Del` (`⇧⌫` where the terminal tells Shift apart); on Windows `⇧Del` | empty the Trash (asks first, Cancel preselected) |
| `y` | copy path to the clipboard |

- Copy and move are **always confirmed**; name clashes are counted and you choose to skip or keep both.
- `p` opens the input line with the current mode in octal (when all targets share one). Type an octal mode (`755`,
  `0644`) or a symbolic one like `chmod` takes (`u+x`, `go-w`, `a=rX`, `u=rw,go=r`); put `-R` before or after it to
  change everything inside folders too. Links are left alone. On Windows only read-only exists: it follows the
  owner's write bit (`444` sets it, `644` clears it). `u` puts the old modes back.
- mpp **never overwrites silently**: renames fail if the name exists, copies are built under a temporary name first,
  and an item that changed since you confirmed is skipped.
- **There is no permanent delete key.** Deleting always means the Trash.
- A Mac keyboard has no Del key: its `delete` key arrives as Backspace, which moves to the Trash like Del (`←` is the
  parent folder). This is the same on Linux, which is often used over ssh from a Mac, so the bar shows `⌫` there too. `⌘⌫` works in terminals that pass ⌘ through (kitty keyboard protocol).
- **Empty Trash** (`⇧Del` / `⌥⇧⌫`, the right-click menu or settings) deletes everything in the Trash for good, after a
  confirmation where Cancel is preselected. On macOS it goes through Finder (the first time, macOS asks whether your
  terminal may control Finder); on Linux it empties the home Trash and the Trash folders on mounted drives; on
  Windows the Recycle Bin of every drive. Items emptied this way can no longer be undone.
- **Undo** (`u`) reverses moves, renames, Trash moves, new (empty) folders and copies (the copy goes to the Trash).
  On Windows, restore trashed items from the Recycle Bin.

## Open and view

| Key | Action |
|---|---|
| `Enter` | open with the default app |
| `o`, `⇧Enter` | open with another app; optionally make it the default for that type (macOS, Linux) |
| `Space` | view: text in the built-in viewer (colored), others in Quick Look (macOS) or the default app |
| `e`, `F4` | edit in your editor from settings, else `$VISUAL`, `$EDITOR`, `vi` (Notepad on Windows) |
| `x` | run the file under the cursor in this terminal, in its folder; shows the exit code and waits for `Enter` |

`x` runs programs only: a file with the executable bit on macOS and Linux (`chmod +x`), `.exe` `.com` `.bat` `.cmd`
`.ps1` on Windows.

### The viewer

`Space` on a text file opens mpp's own read-only viewer, full screen, with syntax colors, line numbers and search.

| Key | Action |
|---|---|
| `↑` `↓`, `j` `k`, wheel | scroll a line (three with the wheel) |
| `Space` `PgDn` `f` / `PgUp` `b` | page down / up (`d` `u`: half a page) |
| `g` `Home` / `G` `End` | top / end of the file |
| `/` text `Enter`, `n` / `N` | search, next / previous match (case-insensitive unless the text has a capital) |
| `w` | wrap long lines on/off (`←` `→` scroll sideways when off) |
| `#` | line numbers on/off |
| `e` (F4) | edit: your editor from settings, else `$VISUAL`, `$EDITOR`, `vi` (Notepad on Windows); the viewer reloads after |
| `q` `Esc` (F3) | close |

Colors come from the Sublime Text grammars that `bat` uses, about 200 languages: C, C++, Java, Kotlin, Python, Go,
Rust, JavaScript/TypeScript, shell, SQL, XML/HTML, YAML, JSON, TOML, INI and `.conf`, Java `.properties`, Dockerfile,
nginx, Markdown, logs, diffs and more. The language is picked by file name (`Dockerfile`, `.bashrc`), extension, then the
first line (`#!/bin/sh`, `<?xml`). VIRCA files are built in, with the colors of the VIRCA vim syntax:
ActionBook (`.book`, `.act`), ActionFlow (`.flow`) and ActionPage (`.page`, `.actdoc`).
The viewer reads up to 64 MB; files over 1 MB, or with lines over 10,000 characters, are shown without colors.

To use your editor instead, choose it in `s` Settings: a terminal command (`nvim`, `less +G {}` where `{}` is the file)
or a GUI app. `Space` then opens text there.

## Mouse

| Action | Result |
|---|---|
| click | move the cursor |
| click the path on top | edit it in place, Enter goes there |
| double-click | open |
| click the ✓ column, Ctrl/⌥-click | toggle check |
| ⇧-click | check a range (⇧-click the same row again: uncheck) |
| right-click | menu |
| wheel | scroll |
| click the key bar | run that action |
| drop files from a file manager | copy into the active pane (confirmed) |

## Input line (rename, path, filter, find)

`Ctrl-C` copy (selection or all) · `Ctrl-X` cut · `Ctrl-V` or terminal paste · `Ctrl-A`/`Home`, `Ctrl-E`/`End` ·
`Ctrl-U` clear · `Enter` confirm · `Esc` cancel.

## Settings (`s`)

- **Language**: English, 한국어, 日本語, 中文 (Simplified). The first time, mpp follows your locale (`LC_ALL`, `LANG`,
  then the OS's preferred language) and falls back to English. A change applies at once and is saved.
- **Dates follow the language**:

  | Language | List (this year) | List (older) | Info line |
  |---|---|---|---|
  | English (US order) | `12/20 22:20` | `12/20/2025` | `Dec 20, 2026 22:20:05.123` |
  | 한국어, 日本語, 中文 | `12-20 22:20` | `2025-12-20` | `2026-12-20 22:20:05.123` |

  The info line shows the time to the millisecond.

- **Dates**: *Date and time* (above) or *Time ago*: how long since the change, compact, in the two largest units
  (`42s`, `3m20s`, `5d4h`, `1mo10d`, `2y3mo`; y = 365 days, mo = 30 days). The info line always shows the exact time.
- **Columns**: turn Size, Modified, Mode, Owner and Group on or off (`Space`), and move the selected one up or down with
  `⇧↑` / `⇧↓`: the order is their order on screen, left to right (`ls -l` order by default). When space is short they
  are still dropped from the end of size, date, mode, owner, group.
  The name is always shown first. A column that is on appears
  when there is room next to the folder's longest name (at least 12, at most 32 cells for names); one that has no
  room in either pane is marked *(no room)* in this menu.
- **View editor**: a terminal command or an application, or none.
- **Empty Trash…** and **Edit keys** (opens the keys file; saving applies it). The file, `keys.ini`, lists every
  action with its default keys commented out: remove the `#` in front of a line and edit its keys to change that
  action. Actions left commented follow mpp's defaults, also when a new version changes them.
- In the file, `##` lines explain and `#` lines are settings left off; each action is one block with its name on the
  bottom bar, e.g. `## copy to the other pane  [bar: Copy]` above `# copy = c, f5`. Search for what the bar shows
  to find an action.
- The bottom bar is the `bar` line at the end of the same file: action names in order, for example
  `bar = view, copy, move, chmod, trash, find, wide_pane, quit`. The names the bar shows work too (`Perm`, and in
  the language mpp is set to: `권한`, `権限`, `权限`). Actions without a key and those past the screen width are left
  out, and a click runs the action.

## Changing keys

Every key can be changed. Edit the file `mpp --keys` prints (it starts with every default written out); saving applies it.

```text
# action = key, key, ...   (an empty right side unbinds the action)
copy = c, f5, ctrl-c
input.paste = ctrl-v, cmd-v
```

Modifiers: `ctrl-` `alt-` (`opt-`) `shift-` `cmd-`. Keys: `a`–`z`, `0`–`9`, symbols, `f1`–`f20`, `up` `down` `left`
`right` `enter` `tab` `esc` `space` `backspace` `delete` `insert` `home` `end` `pgup` `pgdn` `comma`.
Keys keep working with the Korean input source on (ㅡ = M, ㅊ = C, …). On macOS, ⌘V always works (it arrives as a
paste); other ⌘ keys need a terminal that sends them with the kitty keyboard protocol.

## FAQ

- **I can't see hidden files.** Press `.`. Items with the hidden flag (`/usr` and `~/Library` on macOS) and hidden or
  system items on Windows count as hidden too.
- **Korean (or other) file names look broken.** mpp composes decomposed (NFD) names on screen. If they still look
  wrong, check that the terminal font has those characters.
- **Single-letter keys don't work while typing Japanese or Chinese.** The input method uses the keys for composing.
  Switch to English input for commands; Korean input works without switching.
- **macOS won't open my Downloads folder.** The first time, macOS asks whether the terminal app that started mpp may
  access it. If you denied it, allow the terminal app in System Settings ▸ Privacy & Security ▸ Files and Folders.
- **On Linux, Enter doesn't open files.** Install `xdg-utils` and run mpp in a desktop session. Over ssh, use `Space`
  (the built-in viewer).
- **Dates look different from what I expect.** Dates follow the UI language (see Settings). English uses the US month/day order with a 24-hour clock.
