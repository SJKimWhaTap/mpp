#!/bin/sh
# Copyright 2026 held by the developer, SungJo Kim (sjkim@whatap.io)
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.
#
# SPDX-License-Identifier: Apache-2.0

# Print the GitHub release text for a tag: download table + CHANGELOG section.
# Usage: scripts/release-notes.sh v0.1.0
set -eu
tag="$1"
ver="${tag#v}"
repo="${GITHUB_REPOSITORY:-SJKimWhaTap/mpp}"
base="https://github.com/$repo/releases/download/$tag"

cat <<MD
## Download

| Platform | File |
|---|---|
| macOS, Apple silicon | [mpp-$tag-macos-arm64.tar.gz]($base/mpp-$tag-macos-arm64.tar.gz) |
| Linux x86_64 (amd64) | [mpp-$tag-linux-amd64.tar.gz]($base/mpp-$tag-linux-amd64.tar.gz) |
| Linux arm64 (aarch64) | [mpp-$tag-linux-arm64.tar.gz]($base/mpp-$tag-linux-arm64.tar.gz) |
| Windows x64 | [mpp-$tag-windows-amd64.zip]($base/mpp-$tag-windows-amd64.zip) |
| Windows arm64 | [mpp-$tag-windows-arm64.zip]($base/mpp-$tag-windows-arm64.zip) |

Checksums: [SHA256SUMS]($base/SHA256SUMS) · Linux binaries are static and run on any distribution.
The macOS file is attached when GitHub's macOS build finishes; until then the install script takes the previous version on a Mac.

**Install in one line**

\`\`\`sh
# macOS, Linux
curl -fsSL https://raw.githubusercontent.com/$repo/main/scripts/install.sh | sh
\`\`\`

\`\`\`powershell
# Windows (PowerShell)
irm https://raw.githubusercontent.com/$repo/main/scripts/install.ps1 | iex
\`\`\`

Guides: [Install](https://github.com/$repo/blob/main/docs/INSTALL.md) · [Usage](https://github.com/$repo/blob/main/docs/USAGE.md)

MD

# The CHANGELOG section of this version, without its heading.
awk -v v="$ver" '
  /^## \[/ { if (on) exit; if (index($0, "## [" v "]") == 1) { on = 1; next } }
  on { print }
' CHANGELOG.md
