# Zooslick

Native Zulip client that feels like Slack, for macOS, Windows, Linux, iOS and Android.

One Rust core, with GPUI on desktop, SwiftUI on iOS and Jetpack Compose on Android.

> Zooslick is an independent, unofficial project. It is not affiliated with, endorsed by or sponsored by Zulip, Kandra Labs, Slack or Salesforce. See [Disclaimer](#disclaimer).

## Status

Early development. There are no installers yet; build it from source.

| Platform | State |
|---|---|
| macOS | Main development platform |
| iOS, iPadOS | Runs in the simulator, not yet tested on a real device |
| Android | Runs in the emulator, not yet tested on a real device |
| Windows, Linux | Code is there, not yet tested |
| Notifications on phones | Need [a relay of your own](services/push-relay/README.md); not yet tested with Apple and Google |

Not there yet: offline reading, installers and automatic updates. Organization administration stays in the Zulip web app.

## Features

- Channels, direct messages, and threads in a side pane
- Threads, Activity, Unreads, Later, and Drafts & sent views
- Search with filters, and a quick switcher
- Reactions, custom emoji, GIFs, polls, to-do lists, code blocks and math
- File uploads, scheduled messages, reminders and saved snippets
- Profiles, status, presence and user groups
- Several organizations at once
- Password and single sign-on login

Some features depend on the platform, the server's settings and your permissions.

## How threads work

Zulip has topics, not threads. In Zooslick a channel message without a topic is a normal message, and each topic is shown as a thread.

**"Reply in thread" changes data on the server.** When you send the first reply, Zooslick moves the parent message into a new topic named after its text, then posts your reply there. Everyone sees the result, and in other Zulip clients it is a normal topic. If you are not allowed to move the message, your reply starts a new topic with a quote and a link instead.

## Requirements

- Zulip Server 12.0 or later. Tests run against 12.1 and 13.5.
- iOS 17 or later, or Android 9 (API 28) or later, for the phone apps

## Build

All platforms need [rustup](https://rustup.rs). Linux also needs GStreamer: on Debian and Ubuntu `libgstreamer1.0-dev` and `libgstreamer-plugins-base1.0-dev` to build, `gstreamer1.0-plugins-good` and `gstreamer1.0-libav` to play videos. The Rust version is pinned in `rust-toolchain.toml`. The phone build scripts need a Mac.

### Desktop

```sh
cargo run --release -p zooslick-desktop
```

Single sign-on returns through a `zulip://` link, which only an installed app can receive. On macOS, build one from source and sign in from there:

```sh
scripts/build-macos.sh
open target/Zooslick.app
```

Elsewhere, paste that link into the login window. The browser shows no page for it; it is the `Location` of the last response in the network tab of the developer tools.

### iOS

Needs Xcode and [XcodeGen](https://github.com/yonaskolb/XcodeGen).

```sh
scripts/build-ios.sh
open apps/ios/Zooslick.xcodeproj
```

Then run the `Zooslick` scheme in a simulator. A real device also needs your own signing team and app group.

### Android

Needs JDK 21, the Android SDK (platform 35), NDK 28.2.13676358 and [cargo-ndk](https://github.com/bbqsrc/cargo-ndk).

```sh
scripts/build-android.sh
cd apps/android
./gradlew installDebug
```

Set `ANDROID_HOME` if the SDK is not in `~/Library/Android/sdk`.

## Develop

The checks need `cargo-nextest` and `cargo-deny`:

```sh
cargo install --locked cargo-nextest cargo-deny
scripts/check.sh
```

This runs formatting, Clippy, licence checks and tests.

Live tests need the local Zulip server. Set it up as described in [dev/zulip/README.md](dev/zulip/README.md), then:

```sh
export ZOOSLICK_DEV_CA=$PWD/dev/zulip/certs/ca.crt
ZULIP_LIVE=1 cargo nextest run
```

### Layout

| Path | Contents |
|---|---|
| `crates/zulip-api` | HTTP client and types for the Zulip API |
| `crates/core` | Sync, store, threads, message content, database and view models |
| `crates/ffi` | UniFFI bindings for the phone apps |
| `apps/desktop`, `apps/ios`, `apps/android` | User interfaces |
| `dev/zulip` | Local Zulip server for testing |
| `scripts` | Checks and phone builds |

Logic belongs in `crates/core`, so that all apps share it.

## Privacy

Zooslick has no telemetry. API keys are kept in the system's key storage: Keychain, Credential Manager, Secret Service or Android Keystore. GIF searches go directly to the provider your Zulip server uses, without your Zulip credentials.

## Licence

[MIT](LICENSE). Code and assets from other projects keep their own licences, listed in [NOTICE](NOTICE).

## Disclaimer

Zooslick is an independent, unofficial project. It is not affiliated with, endorsed by, sponsored by or otherwise connected to Zulip, Kandra Labs, Inc., Slack Technologies, LLC, Salesforce, Inc. or any of their affiliates.

Zulip, Slack and all other product names, trademarks and registered trademarks belong to their respective owners. They are used here only to describe compatibility and to compare features. Zooslick contains no Slack code, logos, icons, sounds or fonts.

The software is provided as is, without warranty of any kind. Use it at your own risk.
