# Data

The lists in this folder are general knowledge that Midas uses for every user. They are built into the app at compile time. Your own names, categories and decisions never go here, they are stored as rules in your database.

All files are CSV with `;` as separator and a header row. They can be edited with any text editor or spreadsheet app. `cargo test` checks them: every category must exist, and the same pattern, keyword and category may not appear twice.

## merchants.csv

Brands and companies with the names they show up under on bank statements.

| Column | Content |
| --- | --- |
| `name` | The name Midas shows. It is also matched itself, so it has to be specific: `Otto GmbH`, not `Otto`. |
| `category` | Category id, see `src-tauri/migrations/0.1.0.sql`. |
| `aliases` | Other spellings, separated by `\|`, for example `Disney Plus` for `Disney+`. |

A match counts as certain. Names are compared as whole words, ignoring case and punctuation. If several names fit, the longest wins, so `Uber Eats` beats `Uber`.

## keywords.csv

Generic words that point to a category, such as `Miete`, `Apotheke` or `Gehalt`. A match is only a suggestion and ends up in the review cards. The same word can point to an expense and an income category, for example `Miete` to `rent` and `rental-income`. Midas picks the one that fits the sign of the amount.

## columns.csv

Words in the header row that tell Midas what a column of a bank export contains. The role says what the word stands for, for example `date`, `amount` or `counterparty`. The order within a role is the priority, so `netto` comes before `brutto` for `amount`. `not_amount` lists words that rule a column out as amount, `pending` and `hold` mark rows that are left out. `recipient` and `sender` mark separate columns for who gets and who pays. A header with words of both, like `Beguenstigter/Zahlungspflichtiger`, is one shared column.
