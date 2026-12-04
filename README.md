<div align="center">

<img src="src-tauri/icons/icon.png" alt="Midas" width="112" />

# Midas

**Local personal finance for phone and desktop.**

[![CI](https://github.com/jannikmenzel/midas/actions/workflows/ci.yml/badge.svg)](https://github.com/jannikmenzel/midas/actions/workflows/ci.yml) [![Release](https://img.shields.io/github/v/release/jannikmenzel/midas?include_prereleases&sort=semver)](https://github.com/jannikmenzel/midas/releases) [![License: AGPL-3.0](https://img.shields.io/badge/license-AGPL--3.0-blue.svg)](LICENSE) [![Platform: macOS, Windows, Linux, Android](https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux%20%7C%20Android-lightgrey.svg)](#installation)
<br />
[![Tauri 2](https://img.shields.io/badge/Tauri-2-24C8DB.svg?logo=tauri&logoColor=white)](https://tauri.app) [![Rust](https://img.shields.io/badge/Rust-1.95-000000.svg?logo=rust)](https://www.rust-lang.org) [![React 18](https://img.shields.io/badge/React-18-61DAFB.svg?logo=react&logoColor=black)](https://react.dev) [![TypeScript](https://img.shields.io/badge/TypeScript-5-3178C6.svg?logo=typescript&logoColor=white)](https://www.typescriptlang.org) [![Tailwind CSS 4](https://img.shields.io/badge/Tailwind_CSS-4-06B6D4.svg?logo=tailwindcss&logoColor=white)](https://tailwindcss.com) [![SQLite](https://img.shields.io/badge/SQLite-local-003B57.svg?logo=sqlite&logoColor=white)](https://www.sqlite.org)

</div>

Midas keeps track of your accounts, spending, contracts and investments without a cloud account. It is the personal-finance sibling of [Midnight](https://github.com/jannikmenzel/midnight).

<img src="docs/screenshots/overview.webp" alt="Midas overview with net worth, income and spending this month, cash flow chart, spending by category and upcoming contract payments" />

## Features

| Area | What it covers |
| --- | --- |
| Overview | Net worth, this month's income and spending, cash flow, upcoming contract payments |
| Statistics | Monthly averages, savings rate, spending and income by category, biggest payees |
| Transactions | All accounts in one list with search, filters, transfers and bulk edits |
| Bank sync | Bookings and balances from German banks over FinTS |
| Import | CSV from banks, PayPal and brokers with column detection, duplicate check and backup |
| Sorting | Categories, rules and review cards. Every decision becomes a visible rule |
| Contracts | Fixed costs and regular income, notice periods, price changes, detected from bookings |
| Wealth | Net worth history, emergency fund, depot with gains and dividends, brokerage return against an index or inflation |
| Other | App lock, sync over WebDAV, MCP server, search, hidden amounts, light and dark theme, English and German, Android |

## Screenshots

| | |
| --- | --- |
| ![Transactions](docs/screenshots/transactions.webp) | ![Import](docs/screenshots/import.webp) |
| **Transactions** - all accounts in one list, sorted by category | **Import** - a bank CSV with categories assigned and duplicates recognised |
| ![Contracts](docs/screenshots/contracts.webp) | ![Wealth](docs/screenshots/wealth.webp) |
| **Contracts** - fixed costs, regular income and detected recurring payments | **Wealth** - net worth history and depot positions with gains |

All screenshots show fictional demo data.

## Installation

All downloads are on [Releases](https://github.com/jannikmenzel/midas/releases).

- **macOS:** open the `.dmg` for Apple Silicon (`aarch64`) or Intel (`x64`) and drag Midas into **Applications**. The app is not notarized, so allow it once under **System Settings / Privacy & Security / Open Anyway**, or run `xattr -dr com.apple.quarantine /Applications/Midas.app`.
- **Windows:** run the `x64-setup.exe` or the `.msi`. The installer is not signed, so click **More info / Run anyway** if SmartScreen warns.
- **Linux:** make the `.AppImage` executable with `chmod +x`, or install the `.deb` with `sudo apt install ./Midas_*_amd64.deb`.
- **Android:** open the `android_aarch64.apk` on the phone and allow installs from your browser or file manager once.

Midas offers new versions from GitHub Releases by itself. This can be turned off in **Settings / General / Updates**.

## Privacy and data

Midas has no account, no server and no tracking. All data is in `midas.db` in the data folder: `~/Library/Application Support/app.midas/` on macOS, `%APPDATA%\app.midas\` on Windows, `~/.local/share/app.midas/` on Linux. Back up this folder.

Midas only goes online for:

- **Updates:** a check on GitHub Releases.
- **Bank sync:** directly to your bank's FinTS server, off until you add a bank. TANs are never stored.
- **Wealthfolio:** your own server with a read-only API key, off until you connect it.
- **Prices:** ISINs or tickers to Yahoo Finance, off by default.
- **Inflation:** the German consumer price index from Eurostat, only when you compare with inflation.
- **Sync:** a WebDAV folder you choose, off by default.

Passwords and keys are kept in the secure storage of the system. A forgotten app lock PIN cannot be reset.

## Importing

Export a CSV from online banking or your broker and choose **Import** under **+**. Midas detects the columns, and each one can be reassigned in the **Table** view. Tested with DKB, Sparkasse, PayPal, Scalable Capital, Trade Republic and Portfolio Performance.

Duplicates are recognised, transfers between own accounts are linked and payments are matched to contracts. Before every import Midas saves a copy of the database in `backups/`.

Depots and accounts can also come from [Wealthfolio](https://wealthfolio.app). Create an API key with `accounts:read`, `activities:read` and `holdings:read` and enter it under **Settings**.

Known merchants, keywords and column names are in [`src-tauri/data/`](src-tauri/data/README.md).

## MCP server

`midas-mcp` offers the app's features as MCP tools for Claude and other AI assistants. It reads and writes the same database, also while the app is closed, and exists on desktop only. Imports and settings can only be changed inside the app. **Settings / General / MCP server** shows the path of the server and can limit access to reading. On macOS:

```bash
claude mcp add midas -- /Applications/Midas.app/Contents/MacOS/midas-mcp
```

## Contributing

Contributions are welcome. Setup, checks, releases and the Android build are described in [CONTRIBUTING.md](CONTRIBUTING.md), notable changes in [CHANGELOG.md](CHANGELOG.md). Please never attach real bank statements or account numbers to issues.

## License

Copyright (c) 2026 Jannik Menzel. Licensed under AGPL-3.0, see `LICENSE`.

- **Interface fonts:** Hedvig Letters Serif and JetBrains Mono, licensed under the [SIL Open Font License 1.1](https://openfontlicense.org).
- **Libraries:** all Rust crates and npm packages shipped with the app are listed with their licenses in `THIRD_PARTY_NOTICES.txt`, which is bundled with the app.
- **Prices:** the optional price update uses public Yahoo Finance endpoints. Midas is not affiliated with Yahoo.
