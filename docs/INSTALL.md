# Installing mpp

[Usage](USAGE.md) · [Download page](https://sjkimwhatap.github.io/mpp/)

## Supported systems

| OS | CPU | File |
|---|---|---|
| macOS 14+ | Apple silicon (M1 or later) | `mpp-<version>-macos-arm64.tar.gz` |
| Linux (any distribution, static) | x86_64 (amd64) | `mpp-<version>-linux-amd64.tar.gz` |
| Linux (any distribution, static) | arm64 (aarch64: Raspberry Pi 4/5, Graviton, …) | `mpp-<version>-linux-arm64.tar.gz` |
| Windows 10 / 11 | x64 | `mpp-<version>-windows-amd64.zip` |
| Windows 11 | arm64 | `mpp-<version>-windows-arm64.zip` |

Intel Macs are not supported. Any terminal with 256 colors and mouse reporting works (Terminal.app, iTerm2,
Ghostty, WezTerm, kitty, GNOME Terminal, Konsole, Windows Terminal, …).

## 1. One-line install (recommended)

**macOS, Linux** — installs `~/.local/bin/mpp`:

```sh
curl -fsSL https://raw.githubusercontent.com/SJKimWhaTap/mpp/main/scripts/install.sh | sh
```

**Windows (PowerShell)** — installs `%LOCALAPPDATA%\Programs\mpp\mpp.exe` and adds it to your user PATH:

```powershell
irm https://raw.githubusercontent.com/SJKimWhaTap/mpp/main/scripts/install.ps1 | iex
```

Both download the latest release, verify it against `SHA256SUMS`, and need no administrator rights.

| Variable | Meaning | Default |
|---|---|---|
| `MPP_VERSION` | release tag to install, e.g. `v0.1.0` | latest release |
| `MPP_INSTALL_DIR` | install folder | `~/.local/bin` / `%LOCALAPPDATA%\Programs\mpp` |

## 2. Manual download

Get the file for your platform from the [download page](https://sjkimwhatap.github.io/mpp/) or
[GitHub releases](https://github.com/SJKimWhaTap/mpp/releases).

```sh
tar xzf mpp-v0.1.0-linux-amd64.tar.gz
install -m 755 mpp-v0.1.0-linux-amd64/mpp ~/.local/bin/mpp
```

On macOS, a file downloaded with a browser may be blocked on first run because the binary is not signed:
`xattr -d com.apple.quarantine ~/.local/bin/mpp`. On Windows, unzip and put `mpp.exe` in a folder on your PATH;
if SmartScreen warns, choose "More info ▸ Run anyway".

## 3. Build from source

Requires Rust stable ([rustup](https://rustup.rs)).

```sh
git clone https://github.com/SJKimWhaTap/mpp
cd mpp
cargo install --path cli --locked    # ~/.cargo/bin/mpp
```

## Check

```sh
mpp --version
mpp
```

## Where settings live

| OS | Folder |
|---|---|
| macOS | `~/Library/Application Support/mpp/` |
| Linux | `$XDG_CONFIG_HOME/mpp` (default `~/.config/mpp`) |
| Windows | `%APPDATA%\mpp` |

It holds `settings` (language, editor, columns), `keys.ini` (hotkeys; `keys` before 0.1.9, renamed on the first start)
and `session` (last folders and pane layout). `mpp --keys` prints the keys file path.

## Linux notes

- **Trash**: the freedesktop Trash (`~/.local/share/Trash`), shared with GNOME Files, Dolphin and others. Items on
  other disks go to that disk's `.Trash-<uid>`. If no Trash can take an item, nothing is deleted.
- **Open**: needs `xdg-utils`. Without a desktop session (ssh), GUI apps cannot be opened; viewing in the terminal and
  all file operations still work.
- **Clipboard**: `wl-clipboard` (Wayland), `xclip` or `xsel` (X11); otherwise OSC 52 through the terminal.

## Windows notes

- Windows Terminal is recommended.
- Items sent to the Recycle Bin are not undone with `u`; restore them from the Recycle Bin. Network drives have no
  Recycle Bin, so mpp refuses instead of deleting.
- No owner column; the permission column shows only read-only.
- Without an editor set, text is viewed in Notepad.

## Update and uninstall

Run the install command again to update. To uninstall, delete the binary and the settings folder listed above.
