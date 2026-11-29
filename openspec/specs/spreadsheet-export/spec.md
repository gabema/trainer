# spreadsheet-export Specification

## Purpose

Lets users take their activity history out of the app as a flat CSV table that opens directly in Google Sheets or Microsoft Excel. It is a one-way export for analysis; the JSON export remains the backup and restore format.

## Requirements

### Requirement: Export offers a choice of JSON or CSV
The home screen's Export action SHALL open an export dialog offering two formats: JSON, described as a full re-importable backup, and CSV, described as for spreadsheets. No file SHALL be downloaded until the user confirms the dialog.

#### Scenario: Export opens the dialog
- **WHEN** the user activates Export on the home screen
- **THEN** an export dialog appears offering JSON and CSV, and no file has been downloaded

#### Scenario: Cancelling downloads nothing
- **WHEN** the user cancels the export dialog
- **THEN** the dialog closes and no file is downloaded

#### Scenario: Choosing JSON produces the existing backup
- **WHEN** the user chooses JSON and confirms
- **THEN** the same JSON export file as before this change is downloaded

#### Scenario: Choosing CSV produces a spreadsheet file
- **WHEN** the user chooses CSV and confirms
- **THEN** a CSV file is downloaded

### Requirement: JSON export remains a complete backup
The JSON export SHALL be unaffected by any option in the export dialog and SHALL always contain every activity, activity type, and known location, including private activity types and their activities.

#### Scenario: JSON includes private data regardless of the checkbox
- **WHEN** the profile contains a private activity type and the user exports JSON
- **THEN** the file contains that activity type and all of its activities

### Requirement: Private activity types are excluded from CSV unless opted in
When CSV is chosen, the dialog SHALL offer an "Include private activity types" option. It SHALL start unchecked every time the dialog opens and SHALL NOT be remembered between exports. While unchecked, the CSV SHALL contain no activity whose activity type is private.

#### Scenario: Private activities are left out by default
- **WHEN** the profile contains activities of a private activity type and the user exports CSV without changing the option
- **THEN** none of those activities appear in the CSV

#### Scenario: Opting in includes private activities
- **WHEN** the user checks "Include private activity types" and exports CSV
- **THEN** activities of private activity types appear in the CSV alongside all others

#### Scenario: The option resets on every export
- **WHEN** the user exports CSV with the option checked and then opens the export dialog again
- **THEN** the option is unchecked

#### Scenario: The option is offered only for CSV
- **WHEN** JSON is the chosen format in the export dialog
- **THEN** the "Include private activity types" option is not offered

### Requirement: CSV has one row per activity, oldest first
The CSV SHALL begin with a single header row, followed by exactly one row for every activity in the profile that is not excluded as private, ordered by activity date and time, oldest first.

#### Scenario: Every activity appears once
- **WHEN** a profile with no private activity types is exported as CSV
- **THEN** the file has one header row plus one row per activity in the profile

#### Scenario: Rows are chronological
- **WHEN** activities logged at different times are exported as CSV
- **THEN** each row's date and time is not earlier than the row above it

#### Scenario: An empty profile exports only the header
- **WHEN** a profile with no activities is exported as CSV
- **THEN** the file contains only the header row

### Requirement: CSV columns
The CSV columns SHALL be, in order: `Date`, `Time`, `Activity Type`, `Amount`, `Unit`, `Duration`, `Location`, `Notes`. A ninth column, `Private`, SHALL be present only when private activity types were included, holding `TRUE` or `FALSE` for each row. Activity ids, net benefit, goals, and location coordinates SHALL NOT be exported.

#### Scenario: Default header
- **WHEN** CSV is exported without including private activity types
- **THEN** the header row is `Date,Time,Activity Type,Amount,Unit,Duration,Location,Notes`

#### Scenario: Header with private column
- **WHEN** CSV is exported with private activity types included
- **THEN** the header row ends with `,Private`, and each row's last field is `TRUE` if its activity type is private and `FALSE` otherwise

### Requirement: Date and time are written as the logged wall-clock time
`Date` SHALL be written as `YYYY-MM-DD` and `Time` as `HH:MM:SS`, both in the wall-clock time the activity was logged at, as the app displays it. The stored UTC offset SHALL NOT appear in the CSV.

#### Scenario: An offset timestamp is split into date and time
- **WHEN** an activity stored with the timestamp `2026-01-01T08:56:44-08` is exported as CSV
- **THEN** its `Date` is `2026-01-01` and its `Time` is `08:56:44`

### Requirement: Amount is written as a decimal number
`Amount` SHALL be the stored amount scaled by its activity type's decimal places, written with a `.` decimal point and exactly that many fractional digits. An amount whose activity type has zero decimal places SHALL be written as a whole number.

#### Scenario: A fractional amount is scaled
- **WHEN** an activity with a stored amount of `125` whose activity type has 2 decimal places is exported as CSV
- **THEN** its `Amount` is `1.25`

#### Scenario: A whole-number amount is unchanged
- **WHEN** an activity with a stored amount of `15` whose activity type has 0 decimal places is exported as CSV
- **THEN** its `Amount` is `15`

### Requirement: Duration is written as hours, minutes, and seconds
`Duration` SHALL be written as `h:mm:ss`, with hours unpadded and not wrapped at 24, and minutes and seconds two digits each. An activity with no duration, or a duration that is not positive, SHALL have an empty `Duration`.

#### Scenario: A duration is formatted
- **WHEN** an activity with a duration of 1805 seconds is exported as CSV
- **THEN** its `Duration` is `0:30:05`

#### Scenario: A long duration is not wrapped
- **WHEN** an activity with a duration of 90000 seconds is exported as CSV
- **THEN** its `Duration` is `25:00:00`

#### Scenario: A missing duration is empty
- **WHEN** an activity with no duration is exported as CSV
- **THEN** its `Duration` field is empty

### Requirement: Activity type and location are written by name
`Activity Type` and `Unit` SHALL come from the activity's activity type, and `Location` SHALL be the name of its known location. A field whose source is absent or refers to a record that does not exist SHALL be empty, and the row SHALL still be exported.

#### Scenario: Names are resolved
- **WHEN** an activity of type "Alpha" with unit "oz", logged at known location "Gym", is exported as CSV
- **THEN** its row has `Activity Type` `Alpha`, `Unit` `oz`, and `Location` `Gym`

#### Scenario: A dangling location leaves the field empty
- **WHEN** an activity whose known location id matches no known location is exported as CSV
- **THEN** its `Location` field is empty and the row is otherwise complete

### Requirement: Notes are written as text
`Notes` SHALL contain the activity's notes. Absent notes and empty notes SHALL both be written as an empty field; the CSV is not required to distinguish them.

#### Scenario: Absent and empty notes look the same
- **WHEN** one activity with absent notes and one with empty notes are exported as CSV
- **THEN** both rows have an empty `Notes` field

### Requirement: CSV encoding and quoting
The CSV SHALL be UTF-8 beginning with a byte-order mark, with every row, the last included, ending in CRLF. A field containing a comma, double quote, carriage return, or line feed SHALL be enclosed in double quotes, with each embedded double quote doubled, per RFC 4180.

#### Scenario: The file opens as UTF-8 in Excel
- **WHEN** a CSV export is produced
- **THEN** its first bytes are the UTF-8 byte-order mark `EF BB BF`

#### Scenario: Commas and quotes are quoted
- **WHEN** an activity with notes `Felt "great", 3 laps` is exported as CSV
- **THEN** its `Notes` field is written as `"Felt ""great"", 3 laps"`

#### Scenario: Line breaks stay inside one field
- **WHEN** an activity whose notes contain a line break is exported as CSV
- **THEN** the notes are quoted and the spreadsheet reads them as a single cell of a single row

#### Scenario: Non-ASCII text is preserved
- **WHEN** an activity whose notes contain accented characters or emoji is exported as CSV
- **THEN** those characters appear unchanged in the file

### Requirement: Text fields are guarded against formula injection
A text field (`Activity Type`, `Unit`, `Location`, or `Notes`) whose value begins with `=`, `+`, `-`, or `@` SHALL be written with a leading `'` so spreadsheet applications treat it as text, not a formula. Other fields SHALL NOT be altered.

#### Scenario: A formula-like note is neutralized
- **WHEN** an activity with notes `=HYPERLINK("x")` is exported as CSV
- **THEN** its `Notes` field begins with `'=` and is quoted as required by its contents

#### Scenario: A leading minus in notes is guarded
- **WHEN** an activity with notes `-5 lbs` is exported as CSV
- **THEN** its `Notes` field is `'-5 lbs`

#### Scenario: Ordinary text is untouched
- **WHEN** an activity with notes `Morning run` is exported as CSV
- **THEN** its `Notes` field is `Morning run`

### Requirement: CSV file name
The CSV SHALL be saved as `trainer-export-YYYYMMDD-HHMMSS.csv`, using the device's local date and time at export, matching the JSON export's naming.

#### Scenario: File name follows the JSON pattern
- **WHEN** the user exports CSV at local time 2026-11-28 14:05:09
- **THEN** the downloaded file is named `trainer-export-20261128-140509.csv`

### Requirement: CSV is never imported
Import SHALL continue to accept only the JSON export format. Supplying a CSV export to import SHALL fail with an error and SHALL leave existing data unchanged.

#### Scenario: Importing a CSV is rejected safely
- **WHEN** the user imports a CSV file produced by this export
- **THEN** import reports a failure and all previously stored activities, activity types, and known locations remain
