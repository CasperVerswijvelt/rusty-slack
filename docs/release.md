# Releases

## Install

macOS: download `RustySlack-<version>-macos-<arch>.dmg` from the GitHub release, open it and drag Rusty Slack to Applications.

Unsigned builds (no Developer ID yet) are blocked by Gatekeeper on the first open:

- macOS 14 and earlier: right-click the app, Open, Open.
- macOS 15 and later: open it once, then System Settings, Privacy & Security, Open Anyway.
- Or remove the quarantine flag: `xattr -dr com.apple.quarantine "/Applications/Rusty Slack.app"`.

Windows: `RustySlack-<version>-windows-x86_64.zip` holds `rusty-slack.exe`, `rusty-slack-signin.exe`, the README and the license. Unzip it anywhere and run `rusty-slack.exe`. It is unsigned, so SmartScreen may warn. It needs the WebView2 runtime (preinstalled on current Windows).

Linux AppImage: `RustySlack-<version>-linux-x86_64.AppImage`. `chmod +x` it and run it. It holds both binaries and nothing else, so it needs the host's libraries (see "Linux host needs" below). The runtime is the static one: no libfuse2. Without FUSE at all, run it with `--appimage-extract-and-run`.

Linux archive: `RustySlack-<version>-linux-x86_64.tar.gz` (`-arm64` when built on ARM) holds both binaries, a `.desktop` file, a 512 px icon, the README and the license. It needs WebKitGTK 4.1, a Secret Service keyring (GNOME Keyring or KWallet), `libxkbcommon-x11-0` on an X11 session and an emoji font such as `fonts-noto-color-emoji`.

### Linux host needs

The AppImage and the tar.gz are built on Ubuntu 22.04 (needs glibc 2.35 or newer; CI log: 2.35 for rusty-slack, 2.34 for the helper). The host provides:

- glibc, libgcc, libdbus, the Vulkan loader (`libvulkan1`) and a Vulkan driver (a GPU driver or Mesa `mesa-vulkan-drivers`).
- WebKitGTK 4.1 and GTK 3, for sign-in only (the app itself starts without them): Debian and Ubuntu `libwebkit2gtk-4.1-0`, Fedora `webkit2gtk4.1`, Arch `webkit2gtk-4.1`. Without it the sign-in button says which package to install.
- `libxkbcommon-x11-0` on an X11 session, a Secret Service keyring and an emoji font, as for the archive.
- Optional, to play clips (also for the archive): GStreamer 1.0 (libgstreamer-1.0, libgstapp-1.0, libgstvideo-1.0) with the gst-plugins-base, gst-plugins-good, gst-plugins-bad and gst-libav plugins; distributions name the packages differently. It is loaded at run time: without it a clip shows "Can't play this here".

WebKitGTK is not bundled: it starts its helper processes from paths compiled into the library, so a copy inside an AppImage breaks, and it is large.

## Build locally

`scripts/package` builds the release binaries and packages them for the current OS into `target/package`:

- macOS: `Rusty Slack.app` and `RustySlack-<version>-macos-<arch>.dmg`. For v0.2.0-beta.3 the app was 51 MB and the DMG 27,438,515 bytes (about 26 MB).
- Linux: `RustySlack-<version>-linux-<arch>.tar.gz` (`x86_64` or `arm64`) and, on x86_64, `RustySlack-<version>-linux-x86_64.AppImage`. The AppImage tools are downloaded into `target/appimage-tools`, pinned by version and sha256 in the script (appimagetool 1.9.1, type2-runtime 20251108); bump both together, deliberately.
- Windows (Git Bash): `RustySlack-<version>-windows-x86_64.zip`.

It never opens the app. macOS builds are ad-hoc signed unless the signing variables below are set.

## Cut a release

GitHub builds Linux and Windows. The macOS DMG is built on a Mac, because GitHub has no macOS arm64 runner for this repo.

1. Bump the workspace `version` in `Cargo.toml` and commit on main.
2. Tag `vX.Y.Z` and push the tag.
3. `.github/workflows/release.yml` builds Linux and Windows and creates a draft GitHub release with generated notes and `SHA256SUMS`. Wait for it to finish. It fails when the tag does not match the version in `Cargo.toml`, or when a release for the tag already exists.
4. On a Mac, in a clean checkout of the tag (`git checkout vX.Y.Z`), run `scripts/release-mac vX.Y.Z`. It runs `scripts/package`, uploads the DMG to the draft and rewrites `SHA256SUMS` from the draft's Linux and Windows files and the DMG, so a rerun after a failed upload works. It refuses another OS, a dirty or different checkout, a tag that is missing or different on origin, a tag that does not match the version in `Cargo.toml`, a release that is not a draft, a draft that lacks a Linux or Windows file, and a Linux or Windows file that does not match an existing `SHA256SUMS`. `--dry-run` keeps the checkout checks, then only prints what it would run.
5. Check the draft and its files, then publish it. Check downloads with `shasum -a 256 -c SHA256SUMS` in their folder.

The workflow can also be run by hand (`workflow_dispatch`, `gh workflow run release.yml --ref <branch>`) to build the artifacts without a release: the release job only runs for a `v*` tag. Add `-f macos=true` to build macOS too (`ci.yml` takes the same input). On Linux the job also runs `scripts/smoke-appimage` on the built AppImage: demo data under Xvfb with Mesa lavapipe, started directly, with `--appimage-extract-and-run` and from a path with a space; each must open a window, stay up and log no error.

## Beta builds

Test builds go out as GitHub prereleases.

1. Bump the workspace `version` in `Cargo.toml` (for example `0.3.0`) and commit.
2. Tag `vX.Y.Z-beta.N` (for example `v0.3.0-beta.1`) on main and push the tag. The DMG and the app show the plain version (`0.3.0`): only the tag tells beta N from the final release.
3. The workflow builds Linux and Windows into a draft prerelease with `SHA256SUMS`.
4. Run `scripts/release-mac vX.Y.Z-beta.N` as in step 4 above. It adds the DMG and publishes the prerelease.
5. Download it from the repo's Releases page (prereleases are marked "Pre-release").

A DMG from `scripts/release-mac` is signed and notarized when the variables under "Signing and notarization setup" are set, ad-hoc signed otherwise. The in-app update notice only looks at `releases/latest`, which never returns a prerelease, and ignores tags with a suffix, so stable users are never pointed at a beta.

## Signing and notarization setup

Needed once, for signed and notarized macOS builds. `scripts/release-mac` uses the local variables at the end of this section; the repo secrets apply when the workflow builds macOS. Without them the DMG is ad-hoc signed.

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
- Linux packages (deb, rpm, Flatpak) and an arm64 AppImage.
