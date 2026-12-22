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

# Install mpp from GitHub releases on Windows (x64 / arm64).
#
#   irm https://raw.githubusercontent.com/SJKimWhaTap/mpp/main/scripts/install.ps1 | iex
#
# Environment:
#   MPP_VERSION      tag to install (default: the latest release), e.g. v0.1.0
#   MPP_INSTALL_DIR  folder for mpp.exe (default: %LOCALAPPDATA%\Programs\mpp)
$ErrorActionPreference = 'Stop'
$repo = 'SJKimWhaTap/mpp'
$dir = if ($env:MPP_INSTALL_DIR) { $env:MPP_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'Programs\mpp' }

$arch = $env:PROCESSOR_ARCHITECTURE
if ($env:PROCESSOR_ARCHITEW6432) { $arch = $env:PROCESSOR_ARCHITEW6432 }
$name = switch ($arch) {
    'AMD64' { 'windows-amd64' }
    'ARM64' { 'windows-arm64' }
    default { throw "mpp: no build for $arch" }
}

$tag = $env:MPP_VERSION
if (-not $tag) {
    $tag = (Invoke-RestMethod "https://api.github.com/repos/$repo/releases/latest").tag_name
}

$work = Join-Path ([IO.Path]::GetTempPath()) ("mpp-" + [guid]::NewGuid())
New-Item -ItemType Directory $work | Out-Null
try {
    $file = "mpp-$tag-$name.zip"
    $base = "https://github.com/$repo/releases/download/$tag"
    Write-Host "Downloading $file"
    Invoke-WebRequest "$base/$file" -OutFile (Join-Path $work $file) -UseBasicParsing
    Invoke-WebRequest "$base/SHA256SUMS" -OutFile (Join-Path $work 'SHA256SUMS') -UseBasicParsing

    $line = Get-Content (Join-Path $work 'SHA256SUMS') | Where-Object { $_ -match "\s$([regex]::Escape($file))$" }
    $want = ($line -split '\s+')[0]
    $got = (Get-FileHash (Join-Path $work $file) -Algorithm SHA256).Hash.ToLower()
    if (-not $want -or $want -ne $got) { throw "mpp: checksum mismatch for $file" }

    Expand-Archive (Join-Path $work $file) -DestinationPath $work
    New-Item -ItemType Directory -Force $dir | Out-Null
    Copy-Item (Join-Path $work "mpp-$tag-$name\mpp.exe") (Join-Path $dir 'mpp.exe') -Force
    Write-Host "Installed mpp $tag to $dir\mpp.exe"

    $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (($userPath -split ';') -notcontains $dir) {
        [Environment]::SetEnvironmentVariable('Path', ($userPath.TrimEnd(';') + ";$dir"), 'User')
        Write-Host "Added $dir to your PATH. Open a new terminal to use 'mpp'."
    }
} finally {
    Remove-Item -Recurse -Force $work
}
