# Zooslack

Native Zulip client that feels like Slack, for macOS, Windows, Linux, iOS and Android.

One Rust core, with GPUI on desktop, SwiftUI on iOS and Jetpack Compose on Android.

## Develop

Needs rustup, `cargo-nextest` and `cargo-deny`. The Rust version is pinned in `rust-toolchain.toml`.

```sh
scripts/check.sh
```

A local Zulip server for testing is in `dev/zulip`.
