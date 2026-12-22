# Releases

## Install

macOS: download `RustySlack-<version>-macos-<arch>.dmg` from the GitHub release, open it and drag Rusty Slack to Applications.

Unsigned builds (no Developer ID yet) are blocked by Gatekeeper on the first open:

- macOS 14 and earlier: right-click the app, Open, Open.
- macOS 15 and later: open it once, then System Settings, Privacy & Security, Open Anyway.
- Or remove the quarantine flag: `xattr -dr com.apple.quarantine "/Applications/Rusty Slack.app"`.

Windows: `RustySlack-<version>-windows-x86_64.zip` holds `rusty-slack.exe`, `rusty-slack-signin.exe`, the README and the license. Unzip it anywhere and run `rusty-slack.exe`. It is unsigned, so SmartScreen may warn. It needs the WebView2 runtime (preinstalled on current Windows).

Linux: `RustySlack-<version>-linux-x86_64.tar.gz` (`-arm64` when built on ARM) holds both binaries, a `.desktop` file, a 512 px icon, the README and the license. It needs WebKitGTK 4.1, a Secret Service keyring (GNOME Keyring or KWallet), `libxkbcommon-x11-0` on an X11 session and an emoji font such as `fonts-noto-color-emoji`.

## Build locally

`scripts/package` builds the release binaries and packages them for the current OS into `target/package`:

- macOS: `Rusty Slack.app` and `RustySlack-<version>-macos-<arch>.dmg`. On 2026-12-20 the app was 46 MB and the DMG 24,218,406 bytes (about 23 MB).
- Linux: `RustySlack-<version>-linux-<arch>.tar.gz` (`x86_64` or `arm64`).
- Windows (Git Bash): `RustySlack-<version>-windows-x86_64.zip`.

It never opens the app. macOS builds are ad-hoc signed unless the signing variables below are set.

## Cut a release

1. Bump the workspace `version` in `Cargo.toml` and commit on main.
2. Tag `vX.Y.Z` and push the tag.
3. `.github/workflows/release.yml` builds all three platforms and creates a draft GitHub release with generated notes.
4. Check the draft and its files, then publish it. The draft also holds `SHA256SUMS`: check downloads with `shasum -a 256 -c SHA256SUMS` in their folder.

The workflow can also be run by hand (`workflow_dispatch`) to build the artifacts without a release.

## Beta builds

Test builds go out as GitHub prereleases.

1. Bump the workspace `version` in `Cargo.toml` (for example `0.3.0`) and commit.
2. Tag `vX.Y.Z-beta.N` (for example `v0.3.0-beta.1`) on main and push the tag. The DMG and the app show the plain version (`0.3.0`): only the tag tells beta N from the final release.
3. The workflow builds all three platforms and publishes a prerelease at once, no draft, with the same files and `SHA256SUMS`.
4. Download it from the repo's Releases page (prereleases are marked "Pre-release").

Signing and notarization apply as soon as the six secrets below are set; until then the DMG is ad-hoc signed. The in-app update notice only looks at `releases/latest`, which never returns a prerelease, and ignores tags with a suffix, so stable users are never pointed at a beta.

## Signing and notarization setup

Needed once, for signed and notarized macOS builds. Without the secrets the workflow still succeeds and ships an ad-hoc signed DMG.

1. Join the Apple Developer Program.
2. Create a Developer ID Application certificate in Xcode (Settings, Accounts, Manage Certificates) or at developer.apple.com.
3. Export it from Keychain Access with its private key as a `.p12`, with a password.
4. `base64 -i cert.p12 | pbcopy` gives the secret value.
5. Create an app-specific password at appleid.apple.com.
6. Find the team id on the developer.apple.com membership page.
7. Set the six repo secrets with `gh secret set <NAME>`:
   - `MACOS_CERTIFICATE_P12`: the base64 text.
   - `MACOS_CERTIFICATE_PASSWORD`: the `.p12` password.
   - `MACOS_SIGNING_IDENTITY`: for example `Developer ID Application: Name (TEAMID)`.
   - `APPLE_ID`: the Apple ID email.
   - `APPLE_TEAM_ID`: the team id.
   - `APPLE_APP_PASSWORD`: the app-specific password.

The hardened runtime is signed with no entitlements. If the signed build's sign-in window or rendering fails, add `packaging/macos/entitlements.plist` and pass it to the app's `codesign` with `--entitlements`.

Local signed builds read `MACOS_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_TEAM_ID` and `APPLE_APP_PASSWORD` from the environment (the certificate must be in your login keychain).

## Not yet

- Auto-update: the update notice shipped; auto-install waits for signing, [#59](https://github.com/CasperVerswijvelt/rusty-slack/issues/59).
- Windows code signing.
- Linux packages (deb, rpm, AppImage, Flatpak).
