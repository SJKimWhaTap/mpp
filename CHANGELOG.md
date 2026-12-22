# Changelog

All notable changes to mpp. Versions follow [Semantic Versioning](https://semver.org/).
The section for a version becomes the text of its GitHub release.

## [Unreleased]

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
