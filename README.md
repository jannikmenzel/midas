<div align="center">

<img src="src-tauri/icons/icon.png" alt="Midas" width="112" />

# Midas

**Local personal finance for phone and desktop.**

[![CI](https://github.com/jannikmenzel/midas/actions/workflows/ci.yml/badge.svg)](https://github.com/jannikmenzel/midas/actions/workflows/ci.yml) [![Release](https://img.shields.io/github/v/release/jannikmenzel/midas?include_prereleases&sort=semver)](https://github.com/jannikmenzel/midas/releases) [![License: AGPL-3.0](https://img.shields.io/badge/license-AGPL--3.0-blue.svg)](LICENSE) [![Platform: macOS, Windows, Linux, Android](https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux%20%7C%20Android-lightgrey.svg)](#installation)
<br />
[![Tauri 2](https://img.shields.io/badge/Tauri-2-24C8DB.svg?logo=tauri&logoColor=white)](https://tauri.app) [![Rust](https://img.shields.io/badge/Rust-1.95-000000.svg?logo=rust)](https://www.rust-lang.org) [![React 18](https://img.shields.io/badge/React-18-61DAFB.svg?logo=react&logoColor=black)](https://react.dev) [![TypeScript](https://img.shields.io/badge/TypeScript-5-3178C6.svg?logo=typescript&logoColor=white)](https://www.typescriptlang.org) [![Tailwind CSS 4](https://img.shields.io/badge/Tailwind_CSS-4-06B6D4.svg?logo=tailwindcss&logoColor=white)](https://tailwindcss.com) [![SQLite](https://img.shields.io/badge/SQLite-local-003B57.svg?logo=sqlite&logoColor=white)](https://www.sqlite.org)

</div>

Midas keeps track of your accounts, spending, contracts and investments without a cloud account. Everything stays in a SQLite database on your device. It is the personal-finance sibling of [Midnight](https://github.com/jannikmenzel/midnight).

<img src="docs/screenshots/overview.webp" alt="Midas overview with net worth, income and spending this month, cash flow chart, spending by category and upcoming contract payments" />

## Features

| Area | What it covers |
| --- | --- |
| Overview | Net worth, income and spending this month compared to last month, spending by category, cash flow, contract payments due in the next 30 days |
| Statistics | Average income and spending per month, savings rate, how much each month varies, spending and income by category, biggest payees and payers. Over 6 or 12 months, a calendar year or all time, counting full months only |
| Transactions | All accounts in one list, search and filters by period, account, category and type, transfers between your own accounts, pending bookings, bulk category changes |
| Import | CSV exports from banks and brokers. Columns, header row, number format and encoding are detected automatically. The preview shows the bookings as they will be saved, with their category, or the raw table with a picker above each column. Entries already in the account are recognised, whatever source they came from |
| Categories | Built-in categories with subcategories, your own categories, rules by recipient, purpose, IBAN, account or amount |
| Automatic sorting | A built-in list of common merchants and keywords sorts new bookings on import. When you change a category, Midas applies it to all other and future bookings from the same recipient |
| Contracts | Fixed costs and regular income, minimum terms, notice periods and the last day to cancel, price changes, monthly totals. Recurring payments are detected. Clear cases become contracts on import, the rest show up as suggestions |
| Wealth | Net worth history, depot with positions, average cost, realised and unrealised gains, dividends and splits, order history, order import from broker exports, manual valuations for property, vehicles, loans and other assets |
| Prices | Manual prices per security, or price updates from Yahoo Finance on request (off by default) |
| Other | Sync between devices through a WebDAV folder on your own NAS, MCP server for Claude and other AI assistants, ⌘K / Ctrl+K search, hide all amounts with one click, automatic updates, light and dark theme, English and German UI, works on Android phones |

## Screenshots

| | |
| --- | --- |
| ![Transactions](docs/screenshots/transactions.webp) | ![Import](docs/screenshots/import.webp) |
| **Transactions** - all accounts in one list, sorted by category | **Import** - a bank CSV with categories assigned and duplicates recognised |
| ![Contracts](docs/screenshots/contracts.webp) | ![Wealth](docs/screenshots/wealth.webp) |
| **Contracts** - fixed costs, regular income and detected recurring payments | **Wealth** - net worth history and depot positions with gains |

All screenshots show fictional demo data.

## Privacy

Midas has no account, no server and no tracking. All data stays on your device. It makes only three kinds of network requests:

- **Updates:** Midas asks GitHub Releases whether a new version exists. This can be turned off in **Settings / General / Updates**.
- **Prices:** once turned on in **Settings / General / Price service**, Midas sends the ISIN or ticker of your securities to Yahoo Finance and nothing else. It is off by default.
- **Sync:** once set up in **Settings / General / Sync**, Midas copies its database to a WebDAV folder you choose, for example on your own NAS, and loads it from there. It is off by default.

## Installation

All downloads are on [Releases](https://github.com/jannikmenzel/midas/releases).

**macOS:** download the `.dmg` for Apple Silicon (`aarch64`) or Intel (`x64`) and drag Midas into **Applications**. The app is not notarized by Apple, so macOS blocks it on first launch. Open **System Settings / Privacy & Security** and click **Open Anyway**, or remove the quarantine flag:

```bash
xattr -dr com.apple.quarantine /Applications/Midas.app
```

**Windows:** run the `x64-setup.exe` or the `.msi`. The installer is not signed, so SmartScreen may warn on first launch. Click **More info / Run anyway**.

**Linux:** use the `.AppImage` (make it executable with `chmod +x`) or install the `.deb` with `sudo apt install ./Midas_*_amd64.deb`.

**Android:** download the `android_aarch64.apk` on the phone and open it. Android asks once to allow installs from your browser or file manager.

Midas checks GitHub Releases for new versions and offers to install them. On Android it downloads the new APK, which you open to install. The check can be turned off in **Settings / General / Updates**.

## Importing CSV files

Export your transactions from online banking, or the order history from your broker, as CSV. Then use **Import** on the Transactions page for bank statements, or on the Wealth page for orders.

- Midas finds the header row and the columns by their names in German or English, and the ISIN column by its content. Every column can be reassigned in the **Table** view.
- Bank statements need a date and an amount, or separate debit and credit columns. Orders need a date and an ISIN or security name. Buys, sells, savings plans and dividends are imported, other rows are skipped.
- A row counts as already there if the account has a booking with the same amount within three days, or an order for the same security, type and quantity. Each existing entry is matched only once, so two identical payments on the same day stay two payments.
- Unknown securities are created on import. Selling more than the depot holds stops the import, because older orders are probably missing from the file.

Tested with exports in the layout of DKB, Sparkasse, Scalable Capital, Trade Republic and Portfolio Performance. Other formats usually work after assigning the columns once.

## Sync

Midas can keep several devices in step through a WebDAV folder, for example on a NAS at home. Under **Settings / General / Sync**, enter the folder address (such as `http://192.168.1.20:5005/app-sync/midas`), a user and a password. Midas syncs when it starts, goes to the background and closes, and on **Sync now**.

Each sync uploads or downloads the whole database. Midas never merges. If this device and the NAS both have changes, it asks which data to keep. The folder holds `manifest.json` and the last two snapshots `midas-<version>.db`. Midas creates it if it is missing and the server allows that. Use a server user that can only access this folder. For access from outside your home network, use a VPN such as Tailscale or WireGuard instead of opening the port.

The folder address is stored in `sync.json` in the data folder. The user name and password are kept in the secure storage of the system: the Keychain on macOS, the Credential Manager on Windows, the Secret Service on Linux and the Keystore on Android.

## Development

Requirements: Node 20+ and the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your system (Xcode Command Line Tools on macOS, MSVC build tools on Windows, WebKitGTK on Linux). Android needs Android Studio with the NDK, and `ANDROID_HOME`, `NDK_HOME` and `JAVA_HOME` set. The Rust version is pinned in `rust-toolchain.toml`.

```bash
npm install
npm run tauri dev
npm run tauri android dev
npm run tauri build
npm test
cd src-tauri && cargo test
```

Releases for macOS, Windows, Linux and Android are built by GitHub Actions when a `v*` tag is pushed (`.github/workflows/release.yml`) and published as a draft release. Installed apps pick up an update once the draft is published. The workflow needs these repository secrets:

| Secret | Content |
| --- | --- |
| `TAURI_SIGNING_PRIVATE_KEY` | Private key that signs the desktop updates, created with `npm run tauri signer generate` |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Its password |
| `ANDROID_KEYSTORE_BASE64` | The Android keystore, base64 encoded |
| `ANDROID_KEY_PASSWORD` | Password of the keystore and its key `midas` |

The public updater key is in `plugins.updater` in `src-tauri/tauri.conf.json`. Both keys must stay the same for the lifetime of the app. A new updater key or keystore means installed apps can no longer update.

In development, `MIDAS_FAKE_UPDATE=0.2.0 npm run tauri dev` offers a fake version at startup and on **Check now** instead of asking GitHub.

### Android APK

```bash
npm run tauri android build -- --apk --target aarch64
```

The APK lands in `src-tauri/gen/android/app/build/outputs/apk/universal/release/`. `--target aarch64` builds for current phones only and keeps the file small. Leave it out to include all architectures.

Without a key the release APK is unsigned and Android refuses to install it. To sign it locally, create `src-tauri/gen/android/keystore.properties` with the path and password of the release keystore. The file is ignored by Git.

```properties
storeFile=/Users/you/midas-release.jks
keyAlias=midas
password=your-keystore-password
```

The app needs only the internet permission, for update checks and the optional price update. Android's cloud backup skips Midas data, a direct transfer to a new phone still includes it.

### Database

The database schema lives in `src-tauri/migrations/`. New schema changes go into an additional file named after the version that ships them and are registered in `ALL` in `src-tauri/src/migrations.rs`. New backend commands are registered in `src-tauri/src/commands.rs`. Each entry there becomes both a Tauri command and an MCP tool.

## MCP server

`midas-mcp` offers the app's features as MCP tools over stdio, for reading and writing. It works directly on the same database and also runs while the app is closed. Updates with missing fields are rejected. Imports and settings can only be changed inside the app. Under **Settings / General / MCP server**, access can be limited to reading. The server exists on desktop only.

The installed app ships with the server, and **Settings / General / MCP server** shows its path on your system. On macOS:

```bash
claude mcp add midas -- /Applications/Midas.app/Contents/MacOS/midas-mcp
```

From source:

```bash
cd src-tauri && cargo build --release --bin midas-mcp
claude mcp add midas -- "$PWD/target/release/midas-mcp"
```

`MIDAS_DATA_DIR` points the server at a different data folder, for example a copy with demo data.

## Data

Data is stored in `~/Library/Application Support/app.midas/` on macOS, `%APPDATA%\app.midas\` on Windows and `~/.local/share/app.midas/` on Linux, in the database `midas.db`. On Android it lives in the app's private storage. Back up this folder to keep your data safe.

## Contributing

Contributions are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) for setup, checks and conventions. Notable changes are listed in [CHANGELOG.md](CHANGELOG.md). Please never attach real bank statements or account numbers to issues.

## License

Copyright (c) 2026 Jannik Menzel. Licensed under AGPL-3.0, see `LICENSE`.

Third-party components:

- **Interface fonts:** Hedvig Letters Serif and JetBrains Mono, licensed under the [SIL Open Font License 1.1](https://openfontlicense.org).
- **Libraries:** All Rust crates and npm packages shipped with the app are listed with their licenses in `THIRD_PARTY_NOTICES.txt`, which is bundled with the app together with `LICENSE`. The file is generated during the release build by `scripts/third_party_notices.sh`.
- **Prices:** The optional price update uses public Yahoo Finance endpoints. Midas is not affiliated with Yahoo.
