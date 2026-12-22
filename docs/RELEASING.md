# Releasing

A release is one tag. Pushing a `v*` tag makes GitHub Actions (`.github/workflows/release.yml`):

1. build five platforms (macOS arm64, Linux amd64 and arm64 static, Windows x64 and arm64),
2. package each (binary + LICENSE, NOTICE, README) and write `SHA256SUMS`,
3. write the release text with `scripts/release-notes.sh` (download table, one-line install commands, and this
   version's section of `CHANGELOG.md`),
4. publish the GitHub release.

The [download page](https://sjkimwhatap.github.io/mpp/) (`site/`) reads the release list from the GitHub API in the
browser, so a new version appears as soon as the release is published. No redeploy is needed.

## Once

- Repository **Settings ▸ Pages ▸ Source**: choose **GitHub Actions**. From then on `.github/workflows/pages.yml`
  publishes the page whenever `site/` changes (the first time, run "Download page" by hand from the Actions tab).
- **Settings ▸ Actions ▸ General ▸ Workflow permissions** must allow creating releases (`contents: write`).

## Every release

```sh
# 1. Bump the version: Cargo.toml [workspace.package] version
# 2. CHANGELOG.md: move the [Unreleased] notes under "## [0.2.0] - YYYY-MM-DD"
# 3. Check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
scripts/release-notes.sh v0.2.0          # preview the release text
# 4. Commit and tag
git commit -am "Release v0.2.0"
git tag v0.2.0
git push origin main v0.2.0
```

When "Release" finishes in the Actions tab, the new version is on the releases page and the download page.
If one platform fails to build, no release is made. Fix it, then delete and re-push the tag
(`git tag -d v0.2.0 && git push origin :refs/tags/v0.2.0`).

## Artifact names

`mpp-<tag>-<platform>.tar.gz|zip`, where the platform is `macos-arm64`, `linux-amd64`, `linux-arm64`,
`windows-amd64` or `windows-arm64`. The install scripts (`scripts/install.sh`, `scripts/install.ps1`) and the
download page depend on these names; do not change them.

## Screenshots

The pictures in the README are drawn by mpp itself (no screen capture): the ignored `screenshots` test
renders each screen into SVG. Regenerate them with
`MPP_SCREENSHOTS=docs/images MPP_DEMO_HOME=/home/alice cargo test -p mpp screenshots -- --ignored`
(run as a user whose home is that folder, e.g. in a container, so paths and owners read cleanly).
