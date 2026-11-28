# Changelog

All notable changes to this project are documented in this file. The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project follows [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- App lock with a 5-digit PIN under Settings / General / App lock, as in Midnight. Unlock with Touch ID on a Mac or with fingerprint or face on Android, where Midas locks again after 30 seconds in the background. The PIN stays on the device and is not synced
- Transfers between your own accounts are linked on import, so money moved to PayPal or the depot no longer counts as income and expense
- The import checks the balance column of the file against the account and warns about a difference
- New import columns for currency and balance
- Search transactions by date: a day, a month or a year in the search field filters the list, for example "11.2024" or "Rewe November 2024"
- On phones a scrubber with the month appears while scrolling the transactions and jumps to the month it is dragged to
- The savings rate in the statistics also shows the average amount saved per month

### Changed

- Contract rows are tinted with their category colour like transactions

### Fixed

- Rows in another currency are no longer booked as euros
- PayPal imports use the net amount after fees and leave out holds and their release
- The Sparkasse CAMT export takes the amount from "Betrag" instead of "Lastschrift Ursprungsbetrag"
- Pending bookings are left out until they are booked
- Contracts only take payments near their amount, so an Amazon subscription no longer collects every Amazon purchase
- Contract names match regardless of case, umlauts and spaces, and also in the purpose
- Importing again no longer creates a second contract next to an existing one that lost its payments
- The transaction list loads past 1,000 bookings instead of flickering at the end

## [0.4.0] - 2026-11-27

### Added

- Sync between devices through a WebDAV folder, for example on a NAS, under Settings / General / Sync. User name and password are kept in the secure storage of the system, and a conflict asks which version to keep
- A custom time range in the statistics
- Upcoming payments on the overview show their category and account

### Changed

- Charts with a time range start at your first data instead of a flat line at zero
- The statistics count only months since your first booking
- The cards on the Contracts and Statistics pages show only the figure, without a line below it

## [0.3.0] - 2026-11-26

### Added

- MCP server `midas-mcp` for Claude and other AI assistants, set up under Settings / General / MCP server, with a switch for read-only access
- On phones you dismiss a suggested contract by swiping it away. The button to add it is now a + in front of the name

### Changed

- Updates have their own card in the settings, and the price service says what it fetches
- On phones an available update shows as a dot on the Settings tab instead of a card above every page
- On phones the time range in the statistics spans the full width, and depot positions show their type and units
- Search results show the date below the amount

### Fixed

- Amounts in the statistics cards no longer break onto a second line
- Hovering the cash flow chart no longer hides the month labels next to it. The hovered month turns bold instead

## [0.2.0] - 2026-11-26

### Added

- Statistics page with average income and spending per month, savings rate, month-to-month swings, a breakdown by category and the biggest payees and payers. On phones it opens from the cash flow chart on the overview
- On phones a + button in the header adds a booking or imports a bank statement

### Fixed

- The Midas logo no longer lingers over the overview at startup on phones. The overview shows placeholders while data loads instead of waiting behind the splash
- Month labels in the cash flow chart no longer overlap while hovering, and the tooltip stays inside the chart

## [0.1.1] - 2026-11-26

### Fixed

- macOS no longer reports the app as damaged after download. It is still not notarized, so the first launch needs **Open Anyway**
- Android 16 and later no longer show a compatibility warning. The native library is now aligned to 16 KB pages
- Smoother start on phones: no white flash before the splash, and the splash waits for its own animation before it fades out over the finished page

## [0.1.0] - 2026-11-26

### Added

- Accounts, transactions with categories, transfers between your own accounts and rules
- CSV import for bank statements and broker orders with automatic column detection, a preview of the bookings as they will be saved and duplicate detection against everything already in the account
- New bookings are sorted by a built-in list of common merchants. Changing a category applies it to all other bookings from the same recipient
- Contracts with notice periods and price changes. Clear recurring payments become contracts on import
- Wealth with net worth history, depot, orders, dividends and optional prices from Yahoo Finance
- Automatic updates on macOS, Windows and Linux, and an update notice with APK download on Android
