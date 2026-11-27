# Contributing to Midas

Thanks for your interest in improving Midas! Bug reports, ideas and pull requests are welcome.

## Before you start

- For larger changes, please open an issue first so we can agree on the approach.
- Never attach real bank statements, account numbers or other personal information to issues or pull requests.

## Setup

Requirements: Node 20+ and the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your system. The Rust version is pinned in `rust-toolchain.toml` and installed automatically by `rustup`. Android needs Android Studio with the NDK, and `ANDROID_HOME`, `NDK_HOME` and `JAVA_HOME` set.

```bash
npm install
npm run tauri dev
npm run tauri android dev
```

`npm install` also sets up the Git hooks. Before each commit they run the checks below.

## Checks

Please make sure these pass before opening a pull request. CI runs the same checks.

```bash
npm run build
npm test
cd src-tauri
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

The third-party license notices bundled with the app are generated during the release build. To inspect them locally, install [cargo-about](https://github.com/EmbarkStudios/cargo-about) and run:

```bash
cargo install cargo-about --locked --features cli
scripts/third_party_notices.sh
```

## License

By contributing, you agree that your contributions are licensed under the [AGPL-3.0](LICENSE).
