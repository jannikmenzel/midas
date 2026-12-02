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
| Overview | Net worth, income and spending this month compared to last month, spending by category, cash flow, contract payments due in the next 30 days |
| Statistics | Average income and spending per month, savings rate, how much each month varies, spending and income by category, biggest payees and payers. Over 1, 3, 6 or 12 months, a custom range or all time, counting full months only |
| Transactions | All accounts in one list, search and filters by period, account, category and type, transfers between your own accounts, pending bookings, bulk category changes |
| Bank sync | Balances and bookings straight from German banks over FinTS, with PIN/TAN and app approval in Midas. On the first start of the day or on request, per device |
| Import | CSV exports from banks, PayPal and brokers with automatic column detection, a preview with categories, duplicate detection, a balance check and a backup before every import |
| Categories | Built-in categories with subcategories, your own categories, rules by recipient, purpose, IBAN, account or amount |
| Automatic sorting | Clean names instead of raw bank text, a built-in list of common merchants and keywords, review cards for everything Midas is unsure about. Every decision, every changed category and every new name becomes a visible rule |
| Contracts | Fixed costs and regular income, minimum terms, notice periods and the last day to cancel, price changes, monthly totals. Payments are matched by a weighted score of name, purpose, amount, timing and recipient. Clear cases become contracts on import, the rest show up as suggestions |
| Wealth | Net worth history, emergency fund with a target based on your spending, income swings and fixed costs, brokerage return without deposits next to MSCI World, MSCI ACWI, MSCI ACWI IMI, S&P 500 or inflation, depot with positions, average cost, realised and unrealised gains, dividends and splits, order history, order import from broker exports or automatically from Wealthfolio, manual valuations for property, vehicles, loans and other assets |
| Prices | Manual prices per security, or price updates from Yahoo Finance on every start (off by default) |
| Other | App lock with PIN, Touch ID or fingerprint, sync between devices through a WebDAV folder on your own NAS, MCP server for Claude and other AI assistants, ⌘K / Ctrl+K search, hide all amounts with one click, automatic updates, light and dark theme, English and German UI, works on Android phones |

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

Midas has no account, no server and no tracking. Your data lives in `midas.db` in the data folder: `~/Library/Application Support/app.midas/` on macOS, `%APPDATA%\app.midas\` on Windows, `~/.local/share/app.midas/` on Linux and the app's private storage on Android. Back up this folder.

Midas only goes online for:

- **Updates:** a check on GitHub Releases.
- **Bank sync:** off until you add a bank. Midas talks to the FinTS server of your bank directly, no third party in between. The PIN is only kept when you ask for it, in the secure storage of the device. TANs are never stored.
- **Wealthfolio:** off until you connect it. Midas reads accounts, orders, bookings, securities and daily depot values from your own Wealthfolio server with a read-only API key, kept in the secure storage of the device.
- **Prices:** off by default. When turned on, only the ISIN or ticker of your securities and of the ETF for the chosen comparison is sent to Yahoo Finance.
- **Inflation:** only when you compare your brokerage return with inflation. Midas then loads the consumer price index for Germany from Eurostat.
- **Sync:** off by default. Midas copies the whole database to a WebDAV folder you choose, for example on your NAS, and asks which version to keep when both sides changed. Use a server user limited to that folder, and a VPN instead of an open port for access from outside.

Passwords are kept in the secure storage of the system. The optional app lock uses a 5-digit PIN plus Touch ID or fingerprint, applies to each device on its own and cannot be reset when the PIN is forgotten.

## Importing

Export your transactions from online banking or the order history from your broker as CSV, then choose **Import** under **+**. Midas detects the columns, and each one can be reassigned in the **Table** view. Tested with DKB, Sparkasse (CSV and CAMT), PayPal, Scalable Capital, Trade Republic and Portfolio Performance.

- Bookings that are already in the account are recognised, whatever source they came from. Pending bookings, rows in another currency and PayPal holds are left out.
- If the file has a balance column, Midas compares it with the account and warns about a difference.
- Transfers between your own accounts are linked, and recurring payments are matched to their contracts.
- A file with bookings and orders goes into two accounts in one step: the bookings into the clearing account, the orders into the depot. Midas remembers both for the next file.
- Formats that don't fit the general column detection get their own adapter, so far Trade Republic. Midas recognises them by their columns, and the **Table** view is not needed.
- Rows Midas leaves out are listed under **Skipped** with the reason.

Accounts can also come automatically from [Wealthfolio](https://wealthfolio.app). Create an API key in Wealthfolio with `accounts:read`, `activities:read` and `holdings:read` and enter the address and the key under **Settings**. The address has to use https, plain http only works inside your home network. Midas then lists your Wealthfolio accounts. For each one, pick an existing Midas account, let Midas create a new one, or leave it out. Several Wealthfolio accounts can go into the same Midas account, for example a brokerage and a bond account into one depot. Midas fetches on the first start of the day and on **Fetch**.

- Depots get their orders. New ones are added, changed ones updated, deleted ones removed, and matching orders from an earlier CSV import are taken over instead of doubled. They also get their daily value, which the net worth, depot and brokerage charts on the Wealth page are based on.
- Cash accounts such as a clearing or savings account get deposits, withdrawals, interest, fees and taxes as normal bookings, with the same duplicate and balance check as a CSV import.
- Bookings Midas is unsure about end up in **To review** as cards, one per merchant. Swipe right or press → to apply the suggestion, left or ← for later, and rename the merchant on the card. Each decision becomes a rule under **Settings / Rules**, where you can see, change or delete everything Midas has learned.
- Before every import Midas saves a copy of the database in `backups/` in the data folder and keeps the last five.

The lists of known merchants, keywords and column names are in [`src-tauri/data/`](src-tauri/data/README.md) and can be extended there.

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
