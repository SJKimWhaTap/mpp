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

# Build the macOS (Apple silicon) archive of a tag and attach it to that
# GitHub release, adding its line to SHA256SUMS. The release workflow's macos
# job runs this; on an Apple silicon Mac with `gh` signed in, run it by hand
# when GitHub's macOS runner never comes:
#
#   scripts/release-macos.sh v0.1.7
#   MPP_DRY_RUN=1 scripts/release-macos.sh v0.1.7   # everything but the upload
#
# It builds from a clean copy of the tag (MPP_REF: another commit, as CI
# passes), not from the working tree.

set -eu
tag="${1:?usage: scripts/release-macos.sh vX.Y.Z}"
repo="${GITHUB_REPOSITORY:-SJKimWhaTap/mpp}"
target=aarch64-apple-darwin
name="mpp-$tag-macos-arm64"
root=$(git rev-parse --show-toplevel)
[ "$(uname -s)/$(uname -m)" = Darwin/arm64 ] || { echo "needs an Apple silicon Mac" >&2; exit 1; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
git -C "$root" archive "${MPP_REF:-$tag}" | tar -x -C "$work"
cd "$work"
# The native toolchain when rustup has it (a shell under Rosetta would pick x86).
PATH="$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$PATH"
# No home-folder paths in the binary (panic messages carry source paths).
RUSTFLAGS="--remap-path-prefix=$HOME=~" cargo build --release --locked -p mpp --target "$target"
bin="target/$target/release/mpp"
strip -S "$bin"
codesign --force -s - "$bin"  # Apple silicon needs a signature; strip removed it
"$bin" --version

mkdir "$name"
cp LICENSE NOTICE THIRD-PARTY.md README.md "$bin" "$name"/
COPYFILE_DISABLE=1 tar czf "$name.tar.gz" "$name"

# SHA256SUMS: the release's own, with this archive's line added or replaced.
gh release download "$tag" -R "$repo" -p SHA256SUMS -D old
grep -v "  $name.tar.gz\$" old/SHA256SUMS > SHA256SUMS || true
shasum -a 256 "$name.tar.gz" >> SHA256SUMS
sort -k 2 -o SHA256SUMS SHA256SUMS
cat SHA256SUMS
if [ -n "${MPP_DRY_RUN:-}" ]; then
  echo "Dry run: built $name.tar.gz, not uploaded"
  exit 0
fi
gh release upload "$tag" -R "$repo" --clobber "$name.tar.gz" SHA256SUMS
echo "Attached $name.tar.gz to $tag"
