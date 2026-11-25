# Changelog

All notable changes to this project are documented in this file. The format is based on
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project follows
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.0] - 2026-11-26

### Added

- Accounts, transactions with categories, transfers between your own accounts and rules
- CSV import for bank statements and broker orders with automatic column detection, a preview of the bookings as they will be saved and duplicate detection against everything already in the account
- New bookings are sorted by a built-in list of common merchants. Changing a category applies it to all other bookings from the same recipient
- Contracts with notice periods and price changes. Clear recurring payments become contracts on import
- Wealth with net worth history, depot, orders, dividends and optional prices from Yahoo Finance
- Automatic updates on macOS, Windows and Linux, and an update notice with APK download on Android
