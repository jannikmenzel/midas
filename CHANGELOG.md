# Changelog

All notable changes to this project are documented in this file. The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project follows [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.8.3] - 2026-12-04

### Fixed

- Bank sync with pushTAN on phones no longer fails with a connection error after approving in the banking app

## [0.8.2] - 2026-12-04

### Added

- CSV import with recipient and sender in two columns, as in DKB exports: outgoing bookings take the recipient, incoming ones the sender
- Two existing bookings can be linked as a transfer, in the booking with suggestions and over MCP with link_transfers and unlink_transfer

### Changed

- Delete and similar buttons act on the first click, no more "Sure?"
- Statistics show the last 12 months by default and remember the last chosen range. The whole period is under custom range
- The clear button of the import log is smaller on phones
- Wealthfolio is fetched on start only once a day on phones too
- New bookings from the bank sync are highlighted as a whole row instead of with a badge
- The first bank sync of an account fetches as far back as the bank allows, if needed with a TAN. Later syncs fetch the last 90 days

### Fixed

- Deleting a transfer only deletes the other side if Midas created it. A real bank booking is unlinked and keeps its place
- Opposite bookings created by Midas are no longer locked like bank bookings
- delete_transactions over MCP lists the deleted, the deleted opposite and the unlinked bookings by id

## [0.8.1] - 2026-12-03

### Fixed

- Bank sync no longer imports bookings of 0.00 €, like fee statements or notices from the bank

## [0.8.0] - 2026-12-03

### Added

- A setup on first start: pick what you have, create the accounts, connect your bank over FinTS and depots through Wealthfolio, choose theme, PIN and prices

### Changed

- The bank login field asks for the login name instead of showing the bank name
- The account kind "Crypto wallet" is now just called "Crypto"
- The theme is picked with small previews in the settings instead of a dropdown
- The Wealthfolio key field lists the needed permissions without "Needs" in front
- On phones the benchmark picker sits full width below the chart

### Fixed

- PayPal top-ups and income you already decided on are no longer linked as refunds
- Dates and footer buttons in the review stay inside the card on phones
- Settings changed in quick succession no longer undo each other
- The dialog asking to approve a bank fetch in the banking app no longer flickers while Midas waits

## [0.7.1] - 2026-12-02

### Added

- Several Wealthfolio accounts can go into one Midas account. Their orders are merged and their daily values added up
- Files with bookings and orders import into the clearing account and the depot in one step
- Trade Republic exports are recognised by their own adapter, with fees and taxes in the clearing account balance
- The import preview counts new, known and skipped rows, and lists every skipped row with its reason

### Changed

- Import has one place, under + in the title bar, on all devices. The buttons on the Transactions and Wealth pages are gone
- The benchmark no longer shows a line marker next to its return
- Bookings from another source are recognised by IBAN in the text, by the known name inside the purpose and, for broker orders, by an existing savings booking of the same amount

### Security

- The bundled SQLite is updated to 3.54.1, which fixes CVE-2026-119375

## [0.7.0] - 2026-12-02

### Added

- Six more colors for accounts and categories, sorted like a rainbow
- Brokerage view on the Wealth page: the time-weighted return of all depots without deposits and withdrawals, next to MSCI World, MSCI ACWI, MSCI ACWI IMI, S&P 500 or inflation. Depots linked to Wealthfolio use its daily values, also in the net worth and depot charts
- Emergency fund card on the Wealth page. It compares the money on checking, savings and cash accounts with a target from your own data: 3 months of average spending over the last 12 full months, plus up to 2 months when income swings and up to 1 month for a high share of fixed costs. Depot cash does not count

### Changed

- Pulling down on the overview no longer fetches the banks. The sync button stays

### Fixed

- On phones, the page scrolls again when the swipe starts on tab or period bars

## [0.6.0] - 2026-12-01

### Added

- Bank sync over FinTS: connect an account to its bank in the account view, fetch balances and bookings with PIN and TAN or app approval, optionally on the first start of the day. Accounts are matched by IBAN, and the fetch goes through the same checks as the CSV import
- The fetch runs in a small status card at the bottom left and only reports new bookings or problems. PIN and TAN still ask in a dialog
- On phones, pulling down on the overview or the sync button fetches all connected banks
- Saved bank logins show up when the login field is focused and can be removed, also after a failed first fetch
- The import log can be cleared. Imported bookings stay
- Bank sync and Wealthfolio only show up in the import log when something new came in, and they recognise bookings from other sources such as a CSV import by amount and date
- Accounts can come automatically from Wealthfolio with a read-only API key. The Wealthfolio card in the settings lists your Wealthfolio accounts and assigns each one to a Midas account or creates a new one. Depots get their orders, cash accounts their bookings, on the first start of the day and on request

### Changed

- The import log loads the five latest imports first. On desktop it scrolls inside its card and loads more on the way, on phones "Show more" loads the next ones
- On narrow windows "Undo import" only shows its icon

## [0.5.1] - 2026-12-01

### Added

- Prices update on every start after the first sync, as long as the price service is on
- The statistics chart groups ranges over three years into quarters and over eight years into years, each bar showing the monthly average
- Bookings can be renamed in their detail view. The new name becomes a rule for that recipient, or updates the rule that already names it. An empty name brings back the automatic one

### Changed

- Bank data of imported bookings (account, date, amount, recipient, purpose) is shown as a fixed block and can no longer be edited

- Phones ask for biometrics right after start, or focus the PIN with the keyboard open when only a PIN is set
- In selection mode a tap anywhere on a booking selects it, and the selection bar fits on one line on phones
- Checkboxes have rounded corners
- Positions show up to three asset classes side by side on phones
- The transaction header no longer counts transfers
- "Einnahmen aus ehrenamtlicher Tätigkeit" is now "Einnahmen aus Ehrenamt"

### Fixed

- Long error messages such as server addresses wrap instead of running out of their card
- Saving an imported transfer no longer overwrites the other side, and turning it into an expense no longer deletes it. Transfers open on their imported side
- Names given to bookings without recipient or purpose survive later rule runs
- Refunds get clean names like other bookings, and they can be renamed
- Contracts show transfer categories such as "Savings & investing" in their detail view

## [0.5.0] - 2026-12-01

### Added

- App lock with a 5-digit PIN and biometrics where available (Touch ID on macOS, fingerprint or face on Android)
- Clean booking names and review cards. Decisions with a name or purpose become rules under Settings / Rules. Nameless cards only change their own bookings
- Rules can set a name, can be searched and show match counts
- Import checks the balance, reads currency and balance columns, links transfers between own accounts and stores creditor and mandate data
- Refunds are linked to their payment and count neither as income nor as a contract payment
- Contracts without a fixed amount take the amount of their latest payment
- Contracts can be grouped by frequency, and a booking can start a new contract
- Merchant, keyword and column lists are CSV files in `src-tauri/data/`
- Date search in transactions and a month scrubber on phones
- Statistics show the average amount saved per month
- Import log in Settings / Accounts with rollback of a single import. Imports, rollbacks and database updates save a backup in `backups/`

### Changed

- Contract rows are tinted with their category colour
- Bookings are matched to contracts with a weighted score of name, purpose, amount, timing, recipient account, mandate and account. A booking belongs to a contract at 90 % certainty, and no single difference rules it out. Each contract adapts the weights to its current payments, so cent-exact payments make the amount count more
- Contract suggestions group bookings with the same score
- More specific rules override name-only rules
- Statistics and contract suggestions use clean booking names
- Statistics show all time or a custom range, with shortcuts for the last 1, 3, 6 or 12 months
- Savings bookings appear in the transaction list without the transfer filter, but stay out of income and spending totals
- Daily totals in the transaction list leave out transfers

### Fixed

- Foreign-currency rows are no longer booked as euros, and PayPal holds stay out until the money arrives
- Sparkasse CAMT imports use the Betrag column instead of Lastschrift Ursprungsbetrag
- Pending bookings stay out until they are booked
- A booking goes to the contract that matches it most specifically, so a Prime payment named in the purpose goes to the Prime contract and not to a general Amazon one
- Contract names match regardless of case, umlauts and spaces
- Reimport no longer duplicates a contract that lost its payments
- The transaction list loads past 1,000 bookings
- Refunds no longer inflate income totals or alter contract payment history
- Refunds and contracts are matched to the same account, and contracts use the account currency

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
