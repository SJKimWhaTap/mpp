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

# Install mpp from GitHub releases (macOS Apple silicon, Linux x86_64 / arm64).
#
#   curl -fsSL https://raw.githubusercontent.com/SJKimWhaTap/mpp/main/scripts/install.sh | sh
#
# Environment:
#   MPP_VERSION      tag to install (default: the latest release), e.g. v0.1.0
#   MPP_INSTALL_DIR  where to put the binary (default: ~/.local/bin)
#   MPP_DOWNLOAD_BASE  mirror of .../releases/download (needs MPP_VERSION)
set -eu

repo="SJKimWhaTap/mpp"
dir="${MPP_INSTALL_DIR:-$HOME/.local/bin}"

say() { printf '%s\n' "$*"; }
die() { printf 'mpp install: %s\n' "$*" >&2; exit 1; }

os=$(uname -s)
arch=$(uname -m)
case "$os/$arch" in
  Darwin/arm64) name=macos-arm64 ;;
  Darwin/x86_64) die "Intel Macs are not supported" ;;
  Linux/x86_64 | Linux/amd64) name=linux-amd64 ;;
  Linux/aarch64 | Linux/arm64) name=linux-arm64 ;;
  *) die "no build for $os $arch (Windows: use scripts/install.ps1)" ;;
esac

fetch() { # url file
  if command -v curl >/dev/null 2>&1; then curl -fsSL "$1" -o "$2"
  elif command -v wget >/dev/null 2>&1; then wget -qO "$2" "$1"
  else die "needs curl or wget"; fi
}

tag="${MPP_VERSION:-}"
if [ -z "$tag" ]; then
  # The newest release that has this platform's archive: a new release is
  # published before its macOS archive is attached (release.yml).
  tmpj=$(mktemp)
  fetch "https://api.github.com/repos/$repo/releases?per_page=10" "$tmpj" || die "cannot reach GitHub"
  for t in $(sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p' "$tmpj"); do
    if grep -q "\"mpp-$t-$name.tar.gz\"" "$tmpj"; then tag=$t; break; fi
  done
  rm -f "$tmpj"
  [ -n "$tag" ] || die "no release has a $name build yet"
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
file="mpp-$tag-$name.tar.gz"
base="${MPP_DOWNLOAD_BASE:-https://github.com/$repo/releases/download}/$tag"
say "Downloading $file"
fetch "$base/$file" "$work/$file" || die "download failed: $base/$file"
fetch "$base/SHA256SUMS" "$work/SHA256SUMS" || die "download failed: SHA256SUMS"

want=$(grep " $file\$" "$work/SHA256SUMS" | cut -d' ' -f1)
if command -v sha256sum >/dev/null 2>&1; then got=$(sha256sum "$work/$file" | cut -d' ' -f1)
else got=$(shasum -a 256 "$work/$file" | cut -d' ' -f1); fi
[ -n "$want" ] && [ "$want" = "$got" ] || die "checksum mismatch for $file"

tar -xzf "$work/$file" -C "$work"
mkdir -p "$dir"
# Replace through a temporary name so a running mpp is not disturbed.
cp "$work/mpp-$tag-$name/mpp" "$dir/.mpp.new"
chmod 755 "$dir/.mpp.new"
mv -f "$dir/.mpp.new" "$dir/mpp"
say "Installed mpp $tag to $dir/mpp"

case ":$PATH:" in
  *":$dir:"*) ;;
  *) say "Add $dir to your PATH, e.g.:  echo 'export PATH=\"$dir:\$PATH\"' >> ~/.profile" ;;
esac
