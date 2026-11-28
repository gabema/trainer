# Design

## Context

Export today is `ExportImportService::export` in `trainer-core`, which reads activity types, every week bucket of activities, and known locations, then serializes them with the .NET-compatible JSON escaper. `views/home.rs` calls it from the Export button and saves the result with `download::save_text`, which builds a `Blob` and clicks an object-URL anchor. Import reads only that JSON shape, and it validates the file before clearing storage.

Constraints that shape this design:
- `trainer-core` must have no browser dependency, so the CSV must be produced there and tested natively.
- The JSON export is checked byte for byte against golden fixtures. Nothing in this change may touch that path or its serializer.
- No JavaScript shims and no Bootstrap JS. The one existing confirmation UI, the delete confirmation in `activity_card.rs`, is a signal-driven backdrop plus a Bootstrap `card`.

## Goals / Non-Goals

**Goals:**
- A pure, deterministic CSV function whose output can be asserted exactly in native tests.
- No change at all to the JSON export's bytes or its code path.
- An export dialog consistent with the app's existing overlay pattern.

**Non-Goals:**
- A general-purpose CSV library or a reusable "table export" abstraction. There is one table.
- Streaming or chunked output. A real profile is hundreds of kilobytes, well within one string and one `Blob`.

## Decisions

### A pure formatter in trainer-core, separate from storage reads
Add a `services/spreadsheet_export.rs` module with two layers:
- A pure function taking the activities, activity types, known locations, and an `include_private` flag, and returning the CSV `String`.
- A thin async wrapper that loads those three collections from `WeekBucketed` storage the way `ExportImportService::export` already does, then calls the pure function.

Most tests target the pure function with hand-built inputs, because the de-identified fixture has no notes that need quoting or formula guarding. One test runs the wrapper against `export.json` to cover row count and ordering on real data.

*Alternative:* add a `csv()` method to `ExportImportService`. Rejected because that service's doc comment is about not confusing the two JSON serializer configurations, and a CSV method there invites someone to route it through `models::to_json`.

### Hand-written CSV writing, no new crate
The rules are fully specified and small: quote a field when it contains `,`, `"`, CR, or LF; double any embedded quotes; end every row with CRLF; and put a BOM at the start of the file. That is about twenty lines. The `csv` crate would work in wasm but adds bundle weight for no capability we need.

The CSV path must **not** use `escaping::to_string`. That function reproduces System.Text.Json's `\uXXXX` escaping of non-ASCII text, which is correct for JSON and would corrupt a CSV.

### Value formatting reuses existing helpers only where the semantics match
- **Amount**: `helpers::amount::format(amount, decimal_places)`, the fixed-precision form, so `125`/2 gives `1.25` and `120`/2 gives `1.20`. Both apps read either as the same number. If an activity's type cannot be found, its decimal places are taken as 0, which writes the raw integer.
- **Date and Time**: `TrainerTime::naive()` formatted as `%Y-%m-%d` and `%H:%M:%S`. That is the wall clock the UI shows and the value week bucketing keys off.
- **Duration**: a new `h:mm:ss` formatter. `display::format_duration` produces `5m 5s` for cards and cannot be reused. Non-positive values become an empty field, matching how `format_duration` treats them.
- **Private**: `TRUE`/`FALSE`, which Sheets and Excel both read as booleans.

### Row order: wall clock, then id
Rows are sorted by `when.naive()`, then by `id` to break ties, so the output is deterministic. Sorting by wall clock, not by the absolute instant, matches what the user sees on screen. See Risks for what this means for activities logged across time zones.

### Private filtering
An activity is excluded when its activity type exists and has `is_private` set. An activity whose type cannot be found is not private and is exported with an empty `Activity Type`. Without a type there is nothing to say it is private, and silently dropping such a row would lose data from the file. When private types are included, the `Private` column is computed the same way.

### Formula guard runs before quoting
For the four text columns, a value starting with `=`, `+`, `-`, or `@` gets a `'` prefix first, and then the result goes through quoting. So `=HYPERLINK("x")` becomes `"'=HYPERLINK(""x"")"`. Numeric columns are never guarded, which keeps a negative amount numeric.

### BOM and MIME type
The pure function returns a `String` beginning with `\u{FEFF}`. A `Blob` built from a string encodes it as UTF-8, so the file starts with `EF BB BF`. The web layer saves it with `text/csv;charset=utf-8`. `download::save_text` already takes the MIME type as a parameter, so it needs no change.

### Export dialog follows the delete-confirmation pattern
`home.rs` gets a `show_export_dialog` signal. The Export button sets it, and while it is set the view renders a backdrop and a Bootstrap `card`, as `activity_card.rs` does. The dialog holds a format choice and the private checkbox. The checkbox signal resets to `false` each time the dialog opens, so the choice is never remembered. The existing `export()` function becomes the JSON branch with its body unchanged, and a sibling `export_csv(include_private)` is added. Both report through the existing `Status` alert.

*Alternative:* the native `<dialog>` element with `showModal()`, reached through web-sys. It gives focus trapping and Escape for free, but it would be the only use of that pattern in the app, so it is rejected for consistency. It is worth revisiting if accessibility work comes later.

The import file input keeps `accept: ".json"`. Rejecting a CSV that is forced through anyway is already guaranteed by import's validate-before-clear behavior: a CSV is not valid JSON.

## Risks / Trade-offs

- [Comma-decimal Excel locales open the file as a single column] → Documented as out of scope in the proposal. Sheets is unaffected, and a separator option can be a later change.
- [The `'` prefix is visible in a cell such as `'-5 lbs`] → Accepted when the layout was agreed. It applies only to text fields that start with one of the four characters.
- [Wall-clock ordering can misorder activities logged in different time zones by their absolute instant] → It matches what the app displays, and the stored offset is not exported anyway, so the sheet could not reorder by instant either.
- [Absent and empty notes become the same empty cell] → Acceptable because the CSV is one-way. The JSON backup keeps all three states, as `storage-data-compatibility` requires.
- [Someone later reuses the CSV module for import] → The spec says the CSV is never imported, and the module's doc comment should say why: it loses ids, coordinates, goals, and the notes states.

## Migration Plan

None. Nothing new is stored and the JSON format is untouched. Deployment is the normal release. Rolling back removes the dialog and leaves JSON export exactly as it is today.
