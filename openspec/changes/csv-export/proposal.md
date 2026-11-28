# Proposal

## Why

The only export today is a JSON backup file, which is the right shape for restoring a profile but cannot be opened usefully in Google Sheets or Microsoft Excel (issue #95). Users who want to sort, chart, or total their activity history have no way to get it into a spreadsheet.

## What Changes

- Add a CSV export, offered alongside the existing JSON export. JSON remains the backup format and the only format import accepts; the CSV is one-way and never imported.
- The home screen's Export button opens a small dialog that chooses between JSON (full backup) and CSV (for spreadsheets).
- When CSV is chosen, the dialog offers an "Include private activity types" checkbox. It starts unchecked every time and is not remembered. The JSON export is unaffected by it and always contains everything.
- The CSV is a single flat table with one row per activity, covering every activity in the profile, oldest first. Activity type and known location are resolved to their names. Amounts are written as decimals, timestamps are split into a date and a time column, and durations are written as `h:mm:ss`.
- The file is UTF-8 with a byte-order mark, uses CRLF line endings and RFC 4180 quoting, and guards against formula injection. It is saved as `trainer-export-YYYYMMDD-HHMMSS.csv`.

Out of scope: CSV import, exporting a filtered subset (such as the Activities screen's current search), a semicolon-separated variant for comma-decimal Excel locales, and any change to the JSON export format.

## Capabilities

### New Capabilities
- `spreadsheet-export`: a one-way, flat export of activity history for use in spreadsheet applications, including its column layout, value formatting, encoding, and treatment of private activity types.

### Modified Capabilities
<!-- None. The JSON export format and its requirements in storage-data-compatibility are unchanged, and private-activity-types governs on-screen display only. -->

## Impact

- `trainer-core`: a new export function producing the CSV text from stored activities, activity types, and known locations. It stays free of browser dependencies and is tested natively. It reuses `helpers::amount::format` and `TrainerTime::naive()`. No new crate is required.
- `trainer-web/src/views/home.rs`: the Export button opens an export dialog instead of downloading JSON directly; CSV is saved through the existing `download::save_text` with a `text/csv` MIME type.
- No storage, data-format, or service-worker changes.
