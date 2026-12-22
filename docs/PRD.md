# mpp · A keyboard-first file manager for the terminal

Product plan · 2026-12-22

> Type `mpp` in a terminal and that folder opens. Scan with the arrow keys, check the files you need, and move them while you can see where they are going.

## 0. Name and terms

### Product name

The product is called **mpp** everywhere, on screen and as an identifier.

| Where | Value | Notes |
|---|---|---|
| Display name, documents | mpp | |
| Command | `mpp` (always), `m` (optional alias) | See chapter 6. The command is the mpp screen |
| Cargo workspace, crates | `mpp`, `mpp-*` | |
| Settings folder | `~/Library/Application Support/mpp/` · `~/.config/mpp` · `%APPDATA%\mpp` | macOS · Linux · Windows |
| Environment variables | `MPP_*` | |
| Repository | https://github.com/SJKimWhaTap/mpp | Apache License 2.0, Copyright 2026 held by the developer, SungJo Kim (sjkim@whatap.io) |
| Homebrew formula | `mpp` | later |

- `.mpp` is Microsoft Project's file extension, so mpp never uses it as a file extension.

### Terms

| Term | Meaning |
|---|---|
| Cursor | The one row currently pointed at. Shown with a row background color. |
| Check | An item chosen as a target. Shown with a check mark and its own color. |
| Visible items | Items that appear in the list after the filter and the hidden-file setting |
| Targets | All checked items if there are any, otherwise the cursor item |

## 1. Product direction

mpp is built around a short command, a file list you take in at a glance, and key handling that becomes muscle memory. To these it adds, naturally, each OS's Trash, default-app associations, preview (Quick Look on macOS), the mouse and Korean input. It works with the same screen and the same keys on macOS, Linux and Windows.

**First users** are developers and operators who switch often between the terminal and a GUI file manager (Finder, GNOME Files, Explorer). They use the same tool on Linux servers over ssh. The first use case is checking downloaded logs and archives and sorting them into per-customer work folders. The same moves also organize photos, receipts and documents.

**Product principles**

- Before pressing a key, you can see at the bottom of the screen what it will do.
- You can tell by eye the file under the cursor from the files that will be acted on.
- The last operation can be undone with u.
- Quit and reopen, and the location and sort order you were working with are still there.
- File names, paths and operation history stay on the machine. The first version works without accounts or servers.

## 2. The first three minutes

1. Running `mpp` in a terminal shows the current folder on the left and the recent destination on the right. The user goes to the Downloads folder on the left and a work folder on the right. On macOS, protected folders such as Downloads show a system permission prompt once.
2. On the left the user presses `/` and types `billing`. Only items in the current folder whose names contain that text remain.
3. `Return` confirms the filter and `Space` previews a log. Closing it with `Esc` returns to the same row.
4. `Tab` goes to the right pane, into the `December outage` folder, and back to the left.
5. `M` checks three files. The bottom shows **3 checked · 42 MB → December outage**.
6. `V` shows the source, the destination and the number of files. `Return` approves the move. If names clash, the user picks how to handle those items.
7. When done, the newly arrived files are briefly highlighted on the right. Only failed items keep a mark on the left. The status line briefly shows "u undo move".

From the next run on, `mpp .` in a terminal opens the current directory on the left and reuses the last destination on the right.

## 3. Screen design

### Main screen

mpp runs **full screen inside the terminal** (on the alternate screen buffer, so the terminal's previous content returns on exit). The two panes split the screen in half. The screen is redrawn immediately when the terminal is resized.

| Area | Example | Behavior |
|---|---|---|
| Pane header | /Users/alice/Downloads | Each pane shows the **full path** of its folder on top. The active pane's header has a blue background. **Clicking it activates that pane and turns the header into a path editor** (all text selected). Edit and press Enter to go to that folder (for a file path, open its folder with the cursor on the file); Esc cancels. Ctrl-C copies the path; terminal paste (⌘V, Ctrl-Shift-V) and folders dropped from a file manager insert a path. A path that does not exist is reported and nothing moves. g and Ctrl-L open the same editor |
| Left pane | Downloads · by name ↑ | The folder being worked on. |
| Right pane | December outage · by date ↓ | The destination folder. Tab makes it the source. |
| Info line | /Users/alice/Downloads/server.log  -rw-r--r-- alice staff  462,341 B  2026-12-20 22:20  read-only | One line across the full width under the panes. Shows **only the cursor item of the active pane** (never the inactive pane). Full path first, then permissions, owner, group, exact byte count and modification time. When space runs out, the middle of the path is shortened to keep the details. An owner other than me is yellow, items I cannot write show "read-only" (red), links show their target |
| Status line | 3 checked · 42 MB · filter 'billing' | Always shows the check count and the filter state. |
| Key bar | ←Up →Down M Check Spc View C Copy V Move R Rename N NewDir Del Trash u Undo / Filter s Settings ? Help q Quit | Clicking an item runs it too. |
| Operation area | Move 2/3 · 31 MB · Stop | Shown only while an operation runs. The result can be expanded afterwards. |

### One pane, for example

| Check | Name | Size | Modified |
|:---:|---|---:|---|
| | 📁 Old material | — | 12/18 09:10 |
| ✓ | billing-api.log | 18 MB | 12/20 08:45 |
| ✓ | billing-db.log | 16 MB | 12/20 08:46 |
| ✓ | billing-trace.zip | 8 MB | 12/20 08:48 |
| | **billing-notes.md** | 4 KB | 12/20 09:02 |

Here the cursor is on the notes file shown in bold. Pressing V now moves only the three checked files. On the real screen the cursor is a row background, and checked items have a check mark and their own color.

### The mpp look

- Default colors are the terminal's own background and text colors. Folders are bold blue (with `/` after the name), links cyan (`@`), checks an orange ✓, the cursor a blue row background. Only the 256-color palette is used, so Terminal.app looks the same. An optional **Classic Blue** theme (navy background) comes later.
- The font is the terminal's. Columns of mixed Korean and English names are aligned by terminal display width (Korean characters take two cells), not by character count. NFD file names (common on macOS, and on Linux files copied from macOS) are composed to NFC only when drawn, so Hangul jamo do not fall apart.
- Name sorting is a natural sort similar to Finder's `localizedStandardCompare`, with the same rules on every OS. `file2` comes before `file10`.
- Columns are chosen to fit the pane width. File names keep at least 20 cells; the remaining width adds **size → date → permissions → owner** in that order. Permission and owner columns appear only when at least 28 cells remain for the name (about 70 cells of pane width: two panes in a wide terminal, or one-pane mode). Narrow panes drop them in reverse order. What is dropped can be read on the info line.
- Permissions are the 10 characters of `ls -l` (`drwxr-xr-x`, setuid and sticky included); the owner is cut to 8 cells. Permission and owner columns are dimmed; only an owner other than me stands out in yellow.
- File names are shortened in the middle, keeping the extension.
- In one-pane mode the list takes the full width. Copy and move ask for the destination path in the input line; nothing is sent to the hidden pane automatically.

## 4. Keyboard rules

Every core action works on a MacBook's built-in keyboard without Fn or a numeric keypad. Terminals do not pass ⌘ keys to programs, so Ctrl or single-letter keys are used instead of ⌘. F keys in parentheses are alternatives for people used to other two-pane file managers.

| Key | Function | Details |
|---|---|---|
| ↑ / ↓ | Move the cursor | Checks are kept |
| ⇧↑ / ⇧↓ | Fast move | Five rows. Checks are kept (range checks use ⇧-click) |
| ← / Backspace | Parent folder | Back in the parent, the cursor returns to the folder just left. An active filter is cleared first |
| → | Into a folder | Only when the cursor is on a folder. Does nothing on a file (Return opens) |
| Enter | Open | Folders are entered; files open in the OS default app |
| o (⇧Enter where the terminal supports it) | Open With | Pick from the apps that can open the file; the choice can become the default for that type (macOS, Linux). On Windows, the system "Open with" dialog |
| Tab | Switch pane | Each pane keeps its own cursor and scroll position |
| 1 / 2 | One pane / two panes | The hidden pane keeps its path |
| M | Toggle check | Checks or unchecks the current item and moves down one row |
| Ctrl-A | Check all | Visible items only |
| Esc | Release the current state | One layer at a time: dialog → preview → input → filter → checks |
| Space | View | Text-like files open in the registered preferred editor (otherwise `less`; Notepad on Windows); other files in Quick Look (macOS) or the default app |
| / | Name filter | Searches the current folder only. Return confirms the filter |
| f / Ctrl-F | Find | Searches all subfolders of the active pane's folder by part of a name (see "Find") |
| g / Ctrl-L | Type a path | Edits the active pane header. Absolute paths, relative paths and ~/ are supported |
| C / V (F5 / F6) | Copy / move to the other pane | A destination confirmation comes first |
| R (F2) | Rename | One item only. The name without its extension is selected first |
| N (F7) | New folder | The cursor goes to the new folder |
| Del (F8) | Move to Trash | Confirms the count and names. There is no permanent delete key |
| u / Ctrl-Z | Undo | Undoes the last operation (chapter 5). Also restores released checks |
| . | Toggle hidden files | Applies to the current pane |
| Ctrl-R | Refresh | Keeps the cursor on the same item when possible |
| y | Copy path | Several files are copied one per line |
| ? (F1) | Key help | All keys and mouse actions |
| s | Settings | Language, view editor |
| q (F10, Ctrl-C) | Quit | Saves both folders as the session |

### Custom hotkeys

- Every key action has a name (`copy`, `find`, `input.paste`, …) and the user can rebind it. The file is `keys` in the settings folder (chapter 0), one `action = key, key, ...` per line. Settings (`s`) ▸ Edit keys opens it (the first time it writes a file listing every action with its default keys), and saving applies it while mpp runs. `mpp --keys` prints the file's path.
- Only actions written in the file change; the rest keep their defaults. An empty right side unbinds the action. When one key is bound to two actions, the one written in the file wins. Invalid lines are skipped and reported on the status line with their line numbers.
- List keys and input-line keys (`input.copy/cut/paste/select_all/start/end/clear`) are separate groups. Defaults: in the list, Ctrl-C quits; in the input line, Ctrl-C and ⌘C copy, Ctrl-V and ⌘V paste, Ctrl-X and ⌘X cut.
- Key notation: modifiers `ctrl- alt- shift- cmd-` plus a key name. Letters are case-insensitive; Korean jamo stand for the English key in the same position.
- ⌘ keys arrive only if the terminal passes them. ⌘V always works as the terminal's paste. Other ⌘ keys need a terminal that reports them with the kitty keyboard protocol (kitty, Ghostty, WezTerm, …) with the terminal's own binding removed. Not possible in Terminal.app. Linux and Windows have no ⌘ key, so Ctrl combinations are used.
- The help screen and the key bar are drawn from the current keymap.

### Find

- Finds names that contain the typed text anywhere. Case and Korean NFC/NFD differences are ignored. The next find starts with the previous query filled in.
- Searches all subfolders of the active pane's folder **shallowest first** (breadth first) in the background, showing results as soon as they are found. Shows the number of items checked; Esc stops at any time.
- Links are not followed, other volumes are not entered (`find -xdev`), and the inside of packages such as app bundles is skipped. Hidden items are searched only while the pane shows hidden files.
- At most 5,000 results. Beyond that the search stops and suggests a narrower query.
- Results window: paths relative to the start folder, with the match highlighted. ↑↓, ⇧↑↓, PgUp/PgDn, Home/End, wheel and click. Enter or double-click opens the folder holding that item in the active pane with the cursor on it.
- Later: content search, regular expressions, indexed search (Spotlight `mdfind`), results as a pane list to check and copy directly.

### Open and view

| Action | Program used | Where it is set |
|---|---|---|
| **Open** (Enter) | The default app the OS associates with the file type | **The same settings as the OS.** Launch Services on macOS, `xdg-open` and `mimeapps.list` on Linux, shell file associations on Windows. Changing the default app in mpp (o → "Set Default App") changes it system-wide on macOS and for the user on Linux, and changes made in other apps apply in mpp too. On Windows mpp does not change default apps (Settings ▸ Default apps) |
| **View** (Space) | One **preferred editor** registered by the user | mpp settings (`s`). A terminal command (e.g. `nvim`, `less +G {}`) or an app (e.g. VS Code, BBEdit). The first time a command is entered, `$VISUAL`/`$EDITOR` is suggested |

- View uses the preferred editor only for text-like files (logs, source code, JSON, Markdown, …). macOS decides by file type (UTType, `public.text`) and reads the start of files with unknown types (`.rs`, `README`, …). Linux and Windows read the first 8 KB (no NUL, valid UTF-8). Images, archives, PDFs and the like open in Quick Look on macOS and in the default app on Linux and Windows. Without a registered editor, text is shown with `less` (Notepad on Windows).
- On Linux without a desktop session (`DISPLAY`, `WAYLAND_DISPLAY`; e.g. ssh or the console), GUI apps are not launched and the reason is shown. Viewing and editing inside the terminal and all file operations still work.
- A terminal-command editor runs **in the same terminal**: mpp steps aside, the editor runs, and mpp's screen returns when the editor exits.
- When changing a default app, the confirmation states its scope (macOS: "Applies to all of macOS"; Linux: "Changes this user's default app").

### Mouse

The keyboard comes first, but every basic task must also be possible with the mouse alone.

| Action | Result |
|---|---|
| Click | Move the cursor (checks unchanged) |
| Double-click | Open (folders are entered) |
| Ctrl/⌥-click, click the ✓ column | Toggle that item's check (the cursor stays) |
| ⇧-click | Check from the cursor to the clicked row (existing checks kept). ⇧-clicking the same row again releases the range just checked |
| Wheel | Scroll |
| Key bar | Clicking any item (← Up, → Down, M Check, C Copy, …) runs that command |
| Right-click | Menu: Open, Open With, View, copy/move to the other pane, Rename, Trash, Copy Path, New Folder, Parent Folder. Opened on a checked row it applies to all checked items; on an unchecked row, to that item only (released checks come back with u) |
| Drop from a file manager | Files dropped onto the terminal window from Finder or another file manager arrive as a paste of their paths. mpp takes it as a **copy** into the active pane and shows the confirmation |

- Moving up and down the folder tree uses the ←/→ keys, `←Up`/`→Down` in the key bar, or the right-click menu.
- Some terminals use ⌥-click or ⇧-click for text selection, and then mpp never receives them. Use the ✓ column or Ctrl-click instead. Dragging out of the terminal (mpp → file manager) is impossible in a terminal and is not offered.

### Language and startup notice

- Help, status, confirmations and menus are available in **English (default), Korean, Japanese and Simplified Chinese**. At first mpp follows the locale environment (`LC_ALL`, `LC_MESSAGES`, `LANG`), then the OS preferred language (macOS preferred languages, Linux `LANGUAGE`, the Windows user locale), and falls back to English. Changing it in `s` Settings applies immediately and is saved.
- Dates and times follow the language: English uses the US month/day order with a 24-hour clock (`12/20/2026 22:20`), Korean `2026. 12. 20. 22:20`, Japanese `2026/12/20 22:20`, Chinese `2026-12-20 22:20`. The list column is short (`12/20 22:20` this year, `12/20/2025` for older items in English). Sizes use decimal units and byte counts use comma separators in every language.
- On start, a notice box (logo, version, key keys) shows for 8 seconds. Any key closes it immediately and that key is not run as a command. A click closes it too.

### Rules that avoid input conflicts

In **list navigation**, single-letter commands are decided by key position. Terminals send characters, not key positions, so jamo typed with the Korean input source on (ㅡ, ㅊ, ㅍ, …) are mapped to the English key in the same position on the 2-set Korean layout (M, C, V, …). While the terminal is composing Hangul a key may arrive late, so the help recommends English input. To start typing text, press / or g first.

In **text input**, all single-letter commands are off. The input line opens in place of the status line and the real terminal cursor sits at the input position, so Hangul composition appears there. Pressing v during a rename must never move a file. Paste (⌘V) reaches the input line as the terminal's paste.

**Checks** are per pane. Changing folders releases that pane's checks. Items hidden by a filter or the hidden-file setting are unchecked and the number released is shown, so an operation never applies to items you cannot see. Changing only the sort order keeps checks, matched by file identity. When many checks are released at once, the status line shows "12 checks released · u to restore".

## 5. Safe file operations

The target list and the destination are fixed when an operation is requested. Even if the user moves elsewhere during the operation, the targets do not change. The first version runs one write operation at a time.

A **file identity** is the pair of volume identifier and file resource identifier (inode; volume serial and file index on Windows). It is used for keeping checks, blocking circular operations and detecting outside changes.

| Situation | Handling |
|---|---|
| Name clash | Skip by default. Keep both adds a number before the extension. Overwrite and folder merge are not in the first version |
| Move into the same folder | Blocked before running, explaining it is the same path |
| Copy or move into its own subfolder | Blocked by checking real paths and file identities |
| Cross-volume move | The first version supports copy only. After checking the copy, the user can send the original to the Trash |
| Missing permission or disk full | Show the failed items, the cause and how to retry. Originals are kept |
| No Trash available | Stop and explain why (e.g. on Linux, no Trash folder can be created on that volume; on Windows, network drives have no Recycle Bin). Never delete permanently on its own |
| Symbolic links | Copy and move handle the link itself. Target folders are not followed recursively |
| Interrupted | Stops at the next item after the current file finishes. Done and pending items are listed separately |
| Another app changes a file | The file identity is checked again right before acting. If the item was replaced, it is skipped and reported |

### Atomicity rules

- Copies are written under a temporary name in the destination and receive their final name only after success. A partly written temporary file is removed when the copy fails.
- Final naming and moves within a volume never replace: `renamex_np(RENAME_EXCL)` on macOS, `renameat2(RENAME_NOREPLACE)` on Linux, `MoveFileExW` without the replace flag on Windows. If a file with the same name appears between the check and the action, nothing is overwritten and the item fails.
- On Linux file systems without `RENAME_NOREPLACE` (some network and FUSE file systems), files are renamed through an exclusive hard link; where that is impossible too, the rename is refused rather than risking an overwrite.
- After an abnormal exit, the next run offers to clean up only temporary items confirmed to have been made by mpp. Temporary names carry an mpp-specific prefix and the operation ID.

### Metadata preservation

What a copy preserves differs per OS.

- macOS: `copyfile(COPYFILE_ALL | COPYFILE_CLONE)`. Within an APFS volume the copy is a clone: instant and using no space. Extended attributes, Finder tags, ACLs, creation and modification dates and the quarantine attribute are preserved.
- Linux: after copying the content, permission bits, access and modification times and extended attributes (where possible) are carried over. File systems that cannot store modes (FAT, exFAT) still get a good copy. Symbolic links are copied as links.
- Windows: `CopyFileExW` (never overwriting, copying links as links) preserves attributes and the modification time. Folders get the read-only attribute and modification time.

Attributes that could not be preserved are reported as warnings in the operation result.

### Undo (u, Ctrl-Z)

The first version undoes **only the last operation**. Undo follows the same safety rules as above.

| Operation | How it is undone |
|---|---|
| Move within a volume, rename | Moved back to the original path. If something with the same name now sits there, that item is skipped and reported |
| New folder | Moved to the Trash, only if still empty |
| Move to Trash | Restored from where it went in the Trash to the original location (on Linux the `.trashinfo` is cleaned up too). On Windows the location in the Recycle Bin is unknown, so mpp does not undo it and the confirmation says to restore from the Recycle Bin |
| Copy | The copies are moved to the Trash (never deleted permanently) |

**Example result** · 8 of 10 moved / 1 name clash / 1 permission denied. From the failure list the user can open the folder or retry only the failed items.

## 6. Working with the terminal

The command is `mpp`. If no command or alias named `m` exists, `m` can be installed as an extra alias (optional). An existing `m` is never overwritten; tools such as Homebrew's m-cli use that name. Example commands:

~~~sh
mpp                         # open the current directory on the left
mpp ~/Downloads             # open a folder
mpp ~/Downloads ~/Documents # both panes at once
mpp ./server.log            # open the parent folder with the cursor on the file
mpp "고객 자료"             # a relative path with spaces and Korean
mpp --keys                  # print the keys file path
~~~

- Running `mpp` shows the screen inside that terminal; `q` returns to the shell. Relative paths are resolved from the shell's current directory.
- Without paths, the left pane is the current folder and the right pane is the right folder from the last session.
- Run outside a terminal (a pipe, a script), mpp does not draw a screen and exits with an error.
- On macOS, protected folders (Downloads, Documents, Desktop, external volumes) show a system permission prompt on first access. For a denied path, mpp explains why and where the system setting is.
- Installation is a single executable (one-line install script, GitHub release binaries, `cargo install`, later a Homebrew formula). There is no app bundle.
- Making the shell change to the folder last shown in mpp (`cd` integration) will come later as a shell function. The first version offers copy path (y).

## 7. Implementation

### Technology

A **terminal app** written in **Rust**. Targets: macOS 14+ on **Apple silicon** (`aarch64-apple-darwin`; Intel Macs are not supported), **Linux x86_64 and arm64** (statically linked with musl, so independent of distribution and glibc version), and **Windows x64 and arm64**. The screen is built with **ratatui** (drawing) and **crossterm** (key, mouse and paste input). Verified in Terminal.app, iTerm2, Ghostty and WezTerm (macOS), GNOME Terminal, Konsole and over ssh (Linux), and Windows Terminal.

Why a terminal app:

- Used right where you work: type `mpp` in a terminal and it appears in place; quit and you are back in the shell.
- No app bundle or URL handoff needed. One executable to distribute.
- Editors and pagers can run in the same terminal and come back.

OS-specific features are wrapped by `mpp-sys`. On macOS it calls the Trash (NSFileManager), file type detection (UTType) and default-app lookup and change (Launch Services) through objc2, and `copyfile` and `renamex_np` through libc; open and Quick Look use `open(1)` and `qlmanage`. The Linux and Windows counterparts are in the "Platforms" table below.

Main crates: `ratatui`, `crossterm` (as re-exported by ratatui), `unicode-width`, `unicode-normalization`, `objc2`, `objc2-foundation`, `objc2-app-kit` (for Launch Services), `objc2-uniform-type-identifiers`, `block2` (all macOS), `libc` (macOS, Linux), `windows-sys` (Windows).

### Workspace layout

Core logic without UI lives in separate crates and is tested on its own. The screen is also tested by drawing it to ratatui's TestBackend without a real terminal.

~~~
mpp/
├─ crates/
│  ├─ mpp-core/   # PaneState, check set, filter and sort, CommandRouter, undo records
│  ├─ mpp-fs/     # DirectoryReader, FileOperationQueue, conflicts and interruption
│  └─ mpp-sys/    # OS layer: macos/ linux/ windows/ (shared unix/) — Trash, no-replace rename, copy,
│                 #   file types and default apps, users, clipboard, settings folder
└─ cli/           # the mpp executable: terminal screen (ratatui), keys and mouse, state, settings
~~~

| Component | Crate | Responsibility |
|---|---|---|
| App (terminal screen) | cli | Drawing panes, dialogs and menus, handling keys, mouse and paste, mouse hit testing, session restore |
| PaneState | mpp-core | Path, list, cursor, check set, filter, sort, scroll position |
| CommandRouter | mpp-core | Hotkeys per input state. Menus and the mouse run the same commands |
| DirectoryReader | mpp-fs | Background listing, cancelling earlier requests, dropping stale responses |
| FileOperationQueue | mpp-fs | Pre-checks, conflicts, running copy/move/Trash, collecting results, recording undo |
| State (controller) | cli | Pure Rust state that turns command results into effects (open a dialog, open a file, …) |

### Platforms

| Platform | Status | Release artifact |
|---|---|---|
| macOS (Apple silicon, 14+) | Implemented | `aarch64-apple-darwin` |
| Linux x86_64 / arm64 | Implemented | `x86_64-` / `aarch64-unknown-linux-musl` (static) |
| Windows x64 / arm64 | Implemented (compiled and tested in CI; not yet tried on real machines) | `x86_64-` / `aarch64-pc-windows-msvc` |
| Intel Mac | Not a target (not supported) | — |

- **One repository, one Cargo workspace** builds macOS, Linux and Windows together. The TUI (ratatui + crossterm) and the core crates (`mpp-core`, `mpp-fs`) are shared by every OS.
- Code that differs per OS sits behind **the platform crate `mpp-sys`**. Inside, `#[cfg(target_os = "...")]` selects a module per OS (macos, linux, windows, and shared unix), each exporting the same function names. All `unsafe` code stays in this crate.

| Feature | macOS | Linux | Windows |
|---|---|---|---|
| Trash | NSFileManager (undoable) | freedesktop Trash specification (`~/.local/share/Trash`; other volumes `$top/.Trash-$uid`, only if owned by the user and closed to others), undoable | Recycle Bin via `SHFileOperationW`, asking before any permanent delete; refused on network drives. Location unknown, so not undoable in mpp |
| File types, default apps | UTType, Launch Services | `xdg-mime`, `.desktop` files; defaults set per user | No list or change; the system "Open with" dialog |
| Open | `open(1)` | `xdg-open` | `ShellExecute` |
| View (Quick Look counterpart) | `qlmanage` | Text in the editor or `less`, others in the default app | Text in the editor, others in the default app |
| Copy with metadata | `copyfile(COPYFILE_ALL \| COPYFILE_CLONE)` | Content copy + permissions, times and extended attributes | `CopyFileExW` + attributes |
| Rename without replacing | `renamex_np(RENAME_EXCL)` | `renameat2(RENAME_NOREPLACE)` | `MoveFileExW` (without the replace flag) |
| Owner and permissions | POSIX permissions, owner and group | POSIX permissions, owner and group | Read-only attribute shown as permissions, no owner column. Hidden and system attributes count as hidden |
| Clipboard | pbcopy / pbpaste | wl-copy, xclip, xsel, otherwise OSC 52 | Win32 clipboard |
| Settings folder | `~/Library/Application Support/mpp` | `$XDG_CONFIG_HOME/mpp` (`~/.config/mpp`) | `%APPDATA%\mpp` |
| Outside change detection | FSEvents | inotify | `ReadDirectoryChangesW` |

- Outside change detection is not implemented on any OS yet (next step).
- On Windows, names with characters Windows forbids (`\ : * ? " < > |`), reserved device names (`CON`, `NUL`, `COM1`, …) and trailing dots or spaces are refused for rename and new folder. Editor command lines are run through `cmd.exe` only for paths without `%` or `!`.
- **CI**: clippy and tests on macOS, Linux x86_64, Linux arm64 and Windows.
- **Release**: on a `v*` tag, CI builds macOS arm64, Linux amd64/arm64 and Windows amd64/arm64 artifacts and publishes a GitHub release (with `SHA256SUMS`). The release text is generated from `CHANGELOG.md`. A download page (`site/`, GitHub Pages) reads the release list from the GitHub API and offers the build for the visitor's OS. Install scripts: `scripts/install.sh` (macOS, Linux) and `scripts/install.ps1` (Windows), both verifying checksums.

### Threading rules

- Screen and input are handled by one event loop on the main thread.
- Listing and file operations run on background threads and report to the event loop through channels (progress and cancellation included; next step). The first version has no async runtime.
- `unsafe` code exists only in `mpp-sys` (the objc2, libc and windows-sys boundary). `mpp-core`, `mpp-fs` and the screen code use no unsafe.
- Even on a panic, the terminal is restored (raw mode off, mouse reporting off, alternate screen left).

### File access and distribution

- A plain executable without a sandbox. On macOS, access to protected folders (Downloads, Documents, Desktop, external volumes) is asked by macOS of **the terminal app that started mpp**. For a denied path, mpp explains why and where the system setting is. Full Disk Access is not required.
- **License**: Apache License 2.0. The source is public on GitHub (https://github.com/SJKimWhaTap/mpp).
- **Distribution**: one executable. One-line install scripts, GitHub release binaries, `cargo install`, later a Homebrew formula (`mpp`). Code signing (Developer ID signing and notarization on macOS, Authenticode on Windows) is an optional later step, as are Linux packages (deb, rpm, AUR) and Windows packages (winget, Scoop). No automatic updates.

### Performance

- When opening a folder, names and kinds are shown first. Icons and extra attributes are read starting with the visible rows. Folder sizes are never computed automatically.
- When the current path changes, earlier listing results are discarded. Outside changes will be detected per OS (see the platform table) and batched into short-interval refreshes; Ctrl-R refreshes manually.
- File names keep their original bytes for display; Unicode normalization (NFC/NFD) is applied only for comparison and filtering.
- The default target is local disks. iCloud files not yet downloaded, network volumes and external disks are widened in scope after separate verification.

### Testing

- `mpp-core`: unit tests for checks, filter, sort, Esc order and CommandRouter state transitions.
- `mpp-fs`: integration tests in temporary directories reproduce every situation in chapter 5, including Korean NFD file names, permission denial, name clashes, interruption and undo. Disk-full is tested on a small disk image (`hdiutil` on macOS, a loop device or tmpfs on Linux).
- Screen (cli): drawn to TestBackend to check headers, check marks, the key bar and dialogs; mouse clicks, ⇧-clicks, right-clicks, key bar clicks and key input (Korean jamo included) are simulated as events. Mouse and Hangul composition behavior in real terminals (Terminal.app, iTerm2, Ghostty, GNOME Terminal, Windows Terminal) is kept as a manual checklist.
- OS layer (mpp-sys): each OS tests its own implementation (Linux Trash specification, Trash folder ownership checks, `renameat2`, extended attribute copy, `.desktop` Exec parsing, …). CI runs the full test suite on macOS, Linux x86_64 and arm64, and Windows.

## 8. Priorities and schedule

An initial estimate for one full-time developer.

| Stage | When | Deliverables and pass criteria |
|---|---|---|
| Technical validation | Week 1 | Scrolling 10,000 rows in the terminal, single-letter commands with the Korean input source on (jamo → key position), Hangul composition in the input line, mouse in Terminal.app, iTerm2 and Ghostty (whether ⇧- and ⌥-clicks arrive), returning to the screen after running an editor |
| Feel prototype | Week 2 | Two panes, cursor, M check, Tab, filter. Targets and destination confirmed without changing real files |
| Navigation | Week 3 | View (Quick Look, default app), path navigation, CLI, session restore. Relaunching returns to the same folders |
| File operations | Week 4 | Same-volume copy and move, rename, new folder, Trash, undo. `mpp-fs` integration tests pass |
| Hardening | Week 5 | Conflicts, failures and interruption, Korean file names, large lists, keyboard accessibility and VoiceOver tests |
| Linux and Windows | Week 6 | `mpp-sys` linux and windows modules, CI green on 4 OSes, manual checklist on a Linux desktop, over ssh and in Windows Terminal |
| Release preparation | Week 7 | CI release binaries (5), install scripts, download page, `cargo install`, Homebrew formula, install flow, permission-denied guidance |
| Private beta | Week 8 | A week of real use on a MacBook and on Linux and Windows machines. Collect why people went back to their usual file manager and which keys they hit by mistake, then settle the default keys |

**Week 1 decision rule**: if something in technical validation is hard to solve with objc2, consider building only that part from Objective-C source with the `cc` crate. The core crates (`mpp-core`, `mpp-fs`) stay independent of the UI approach.

**Candidates for the next version**

- General: numbered bookmarks, browsing inside ZIP files, batch rename, folder comparison, multi-level undo, multiple windows, automatic updates, outside change detection

Features go in by how often they are used. A built-in shell, remote servers, AI file organizing and cloud sync are out of the initial scope.

## 9. Release criteria

The figures below are targets to verify, not measurements.

| Item | Pass criterion |
|---|---|
| Core scenario | After the initial permission prompt, preview, check and move three files without the mouse |
| Listing speed | First listing of a 10,000-item folder within 1 second on the reference MacBook and a local SSD, measured 10 times |
| Responsiveness | Cursor movement and pane switching keep working during a large copy |
| Korean input | Zero file commands triggered by mistake during Hangul composition. Names with different Hangul normalization are found by the filter |
| Operation accuracy | After sorting, filtering and switching panes, the targets in the confirmation match the items actually processed |
| Data protection | Zero unintended loss of existing files in clash, permission-denied, interruption and disk-full tests |
| Undo | Same-volume moves, renames and Trash moves restored with u, metadata included |
| Restart | Both accessible paths and sort orders restored; only paths whose permission was denied are reported |
| Distribution | On a new Apple silicon Mac, Linux x86_64 and arm64 (desktop and ssh) and Windows, install from a single release binary and run `mpp`. The install guide explains Gatekeeper and SmartScreen handling for unsigned binaries |

### What the first demo should decide

Do the same file-sorting task with the OS's own file manager (Finder or another) and with mpp. Record the time to finish, how often the hand moved to the mouse, and how often the targets or the destination had to be checked again. Above all, check:

- **When the checked files and the cursor differ, can users tell right away which files will move?**

If this causes confusion, fix how it is shown before adding features.

## 10. Open questions

To be decided before the beta or checked during it.

- **Keeping checks when the filter changes**: checks are currently released for safety. If "check with filter A → add checks with filter B" turns out to be common, consider showing invisible checks separately on the status line.
- **M = check**: users of other file managers may expect M to mean Move. To be checked with the beta's mistake log.
- **Physical key positions**: on other layouts such as Dvorak, M sits elsewhere. The first version follows physical positions (ANSI); whether to make this configurable is decided after the beta.
- **Minimum macOS version**: starts at 14 and is settled by the objc2 APIs used and the test devices.
- **Undo for the Windows Recycle Bin**: not undoable with `u` because the location is unknown. Decide whether to get the location through `IFileOperation` and support undo.
- **Owner display on Windows**: the owner column is hidden. Decide whether to read the owner from the ACL and show it.
- **128-bit file IDs on Windows ReFS**: identities currently use the 64-bit file index. Decide whether to switch to `FileIdInfo`.
- **Outside change detection**: when to add FSEvents, inotify and `ReadDirectoryChangesW`.

## References

- [objc2 · Objective-C/AppKit from Rust](https://docs.rs/objc2)
- [objc2-app-kit](https://docs.rs/objc2-app-kit)
- [ratatui](https://docs.rs/ratatui)
- [crossterm](https://docs.rs/crossterm)
- [Apple · FileManager](https://developer.apple.com/documentation/foundation/filemanager)
- [Apple · File System Events](https://developer.apple.com/documentation/coreservices/file_system_events)
- [freedesktop.org · Trash specification](https://specifications.freedesktop.org/trash-spec/latest/)
- [freedesktop.org · Desktop Entry specification](https://specifications.freedesktop.org/desktop-entry-spec/latest/)
- [freedesktop.org · MIME applications associations](https://specifications.freedesktop.org/mime-apps-spec/latest/)
- [windows-sys](https://docs.rs/windows-sys)
- [Apache License 2.0](https://www.apache.org/licenses/LICENSE-2.0)
