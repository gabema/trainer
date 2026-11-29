//! CSV export for spreadsheet applications (issue #95).
//!
//! **One-way by design.** This file is for opening in Google Sheets or Excel,
//! not for restoring a profile: it drops activity ids, location coordinates,
//! type goals, and net benefit, and it writes absent and empty notes the same
//! way, collapsing a distinction `storage-data-compatibility` requires the
//! backup to keep. The JSON export in [`super::export_import`] remains the only
//! format import accepts, so nothing here should ever grow a parser.
//!
//! Nor does anything here go through `crate::escaping`: that reproduces
//! System.Text.Json's `\uXXXX` escaping of non-ASCII text, which is right for
//! the JSON export and would corrupt every accented note in a CSV.

use super::known_location::KnownLocationService;
use crate::helpers::amount;
use crate::models::{Activity, ActivityType, KnownLocation};
use crate::storage::buckets::WeekBucketed;
use crate::storage::{Storage, StorageError, StorageResult};
use std::borrow::Cow;

pub struct SpreadsheetExportService<'a, S: Storage> {
    storage: &'a WeekBucketed<S>,
}

impl<'a, S: Storage> SpreadsheetExportService<'a, S> {
    pub fn new(storage: &'a WeekBucketed<S>) -> Self {
        Self { storage }
    }

    /// Reads the whole profile and writes it with [`to_csv`].
    ///
    /// Loads the same three collections `ExportImportService::export` does, in
    /// the same way. That code is repeated rather than shared deliberately: the
    /// JSON export is held byte-identical to golden fixtures, and this change
    /// leaves its code path untouched.
    pub async fn export(&self, include_private: bool) -> StorageResult<String> {
        let activity_types: Vec<ActivityType> = match self.storage.get_item("activityTypes").await?
        {
            Some(json) => serde_json::from_str(&json)
                .map_err(|e| StorageError::new("deserialize", "activityTypes", e.to_string()))?,
            None => Vec::new(),
        };

        let activities: Vec<Activity> = {
            let json = self
                .storage
                .get_item("activities")
                .await?
                .unwrap_or_else(|| "[]".to_owned());
            serde_json::from_str(&json)
                .map_err(|e| StorageError::new("deserialize", "activities", e.to_string()))?
        };

        let known_locations = KnownLocationService::new(self.storage.inner())
            .all()
            .await?;

        Ok(to_csv(
            &activities,
            &activity_types,
            &known_locations,
            include_private,
        ))
    }
}

/// The column headers present in every export.
const HEADER: [&str; 8] = [
    "Date",
    "Time",
    "Activity Type",
    "Amount",
    "Unit",
    "Duration",
    "Location",
    "Notes",
];

/// The extra header written only when private activity types are included.
const PRIVATE_HEADER: &str = "Private";

/// Without a byte-order mark Excel opens UTF-8 as the machine's legacy code
/// page and garbles every non-ASCII note. Sheets ignores it.
const BOM: char = '\u{FEFF}';

/// RFC 4180 ends every record, the last included, with CRLF.
const LINE_END: &str = "\r\n";

/// Writes the export: a byte-order mark, a header row, then one row per
/// activity, oldest first.
///
/// Unless `include_private` is set, activities whose type is private are left
/// out. When it is set they are kept, and a ninth `Private` column marks each
/// row `TRUE` or `FALSE`, the two values both Sheets and Excel read as
/// booleans.
///
/// An activity whose type cannot be found counts as not private: nothing marks
/// it private, and dropping it would silently lose a row from the file.
pub fn to_csv(
    activities: &[Activity],
    activity_types: &[ActivityType],
    known_locations: &[KnownLocation],
    include_private: bool,
) -> String {
    let mut rows: Vec<(&Activity, Option<&ActivityType>)> = activities
        .iter()
        .map(|a| {
            let activity_type = activity_types.iter().find(|t| t.id == a.activity_type_id);
            (a, activity_type)
        })
        .filter(|(_, t)| include_private || !is_private(*t))
        .collect();

    // By wall clock, as the app displays and buckets them, with the id as a
    // tie-break so the same profile always produces the same file.
    rows.sort_by_key(|(a, _)| (a.when.naive(), a.id));

    let mut out = String::new();
    out.push(BOM);

    let mut header: Vec<&str> = HEADER.to_vec();
    if include_private {
        header.push(PRIVATE_HEADER);
    }
    write_row(&mut out, header);

    for (activity, activity_type) in rows {
        let fields = activity_fields(activity, activity_type, known_locations);
        if include_private {
            let private = if is_private(activity_type) {
                "TRUE"
            } else {
                "FALSE"
            };
            write_row(&mut out, fields.iter().map(String::as_str).chain([private]));
        } else {
            write_row(&mut out, fields.iter().map(String::as_str));
        }
    }

    out
}

fn is_private(activity_type: Option<&ActivityType>) -> bool {
    activity_type.is_some_and(|t| t.is_private)
}

/// Appends one record of already-written fields.
fn write_row<'a>(out: &mut String, fields: impl IntoIterator<Item = &'a str>) {
    for (index, field) in fields.into_iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(field);
    }
    out.push_str(LINE_END);
}

/// Characters a spreadsheet treats as the start of a formula when a cell
/// begins with them.
const FORMULA_PREFIXES: [char; 4] = ['=', '+', '-', '@'];

/// Characters that force a field to be quoted, per RFC 4180.
const QUOTE_TRIGGERS: [char; 4] = [',', '"', '\r', '\n'];

/// A text field as written to the file: formula-guarded, then quoted.
///
/// The guard comes first so the `'` it adds lands inside the quotes, where the
/// spreadsheet reads it as part of the cell's text.
fn text_field(value: &str) -> String {
    let guarded: Cow<str> = if value.starts_with(FORMULA_PREFIXES) {
        // A leading apostrophe makes Sheets and Excel treat the cell as text,
        // so a note like `=HYPERLINK(...)` cannot run when someone opens the
        // file. Numeric columns never pass through here, so a negative amount
        // stays a number.
        Cow::Owned(format!("'{value}"))
    } else {
        Cow::Borrowed(value)
    };
    quote(&guarded).into_owned()
}

/// RFC 4180 quoting: a field containing a comma, quote, CR, or LF is wrapped in
/// double quotes, with embedded quotes doubled. Anything else is written as is.
fn quote(value: &str) -> Cow<'_, str> {
    if value.contains(QUOTE_TRIGGERS) {
        Cow::Owned(format!("\"{}\"", value.replace('"', "\"\"")))
    } else {
        Cow::Borrowed(value)
    }
}

/// `h:mm:ss`, which Sheets and Excel both read as a time value, so a column of
/// them sums and charts.
///
/// Not `display::format_duration`: its `5m 5s` reads well on a card but is text
/// to a spreadsheet. Hours are unpadded and not wrapped at 24, so 25 hours is
/// `25:00:00` rather than `1:00:00`. A missing or non-positive duration is an
/// empty field, as `format_duration` treats it as no duration at all.
fn duration_field(duration_seconds: Option<i32>) -> String {
    match duration_seconds {
        Some(total) if total > 0 => format!(
            "{}:{:02}:{:02}",
            total / 3600,
            (total % 3600) / 60,
            total % 60
        ),
        _ => String::new(),
    }
}

/// The eight always-present fields of one activity's row, in column order:
/// `Date`, `Time`, `Activity Type`, `Amount`, `Unit`, `Duration`, `Location`,
/// `Notes`.
///
/// A type or location that is absent, or whose id matches nothing, leaves its
/// fields empty rather than dropping the row, as `display::format_activity`
/// does for the same dangling ids.
fn activity_fields(
    activity: &Activity,
    activity_type: Option<&ActivityType>,
    known_locations: &[KnownLocation],
) -> [String; 8] {
    // The wall clock, as the app displays it. The stored offset is not
    // exported: no spreadsheet parses the hour-only `-08` form as a date, and
    // the user never saw it.
    let when = activity.when.naive();

    // An unknown type leaves no scale to apply, so the raw integer is written,
    // the same as a type with zero decimal places.
    let decimal_places = activity_type.map_or(0, |t| t.decimal_places);

    let location = activity
        .known_location_id
        .and_then(|id| known_locations.iter().find(|l| l.id == id))
        .map(|l| l.name.as_str());

    [
        when.format("%Y-%m-%d").to_string(),
        when.format("%H:%M:%S").to_string(),
        text_field(activity_type.map_or("", |t| t.name.as_str())),
        // The fixed-precision form, so 120 at two places is `1.20`. A
        // spreadsheet reads that as the same number as `1.2`, and it never
        // needs quoting or guarding: digits, a sign, and a `.` only.
        amount::format(activity.amount, decimal_places),
        text_field(activity_type.and_then(|t| t.unit.as_deref()).unwrap_or("")),
        duration_field(activity.duration_seconds),
        text_field(location.unwrap_or("")),
        // Absent and empty notes both become an empty cell. CSV has no way to
        // tell them apart, and the one-way export does not need to.
        text_field(activity.notes.as_deref().unwrap_or("")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datetime::TrainerTime;
    use crate::fixtures::{block_on, read_fixture};
    use crate::models::NetBenefit;
    use crate::services::export_import::ExportImportService;
    use crate::storage::MemStorage;

    fn alpha() -> ActivityType {
        ActivityType {
            id: 1,
            name: "Alpha".to_owned(),
            net_benefit: NetBenefit::Positive,
            daily_amount: None,
            weekly_amount: None,
            unit: Some("oz".to_owned()),
            is_private: false,
            decimal_places: 0,
        }
    }

    fn gym() -> KnownLocation {
        KnownLocation {
            id: 10,
            name: "Gym".to_owned(),
            latitude: 47.6,
            longitude: -122.3,
        }
    }

    fn activity(when: &str) -> Activity {
        Activity {
            id: 1,
            activity_type_id: 1,
            when: TrainerTime::parse(when).expect("parses"),
            amount: 15,
            notes: None,
            duration_seconds: None,
            known_location_id: None,
        }
    }

    // ── Row fields ────────────────────────────────────────────────────────

    #[test]
    fn an_offset_timestamp_is_split_into_wall_clock_date_and_time() {
        let fields = activity_fields(&activity("2026-01-01T08:56:44-08"), Some(&alpha()), &[]);
        assert_eq!(fields[0], "2026-01-01");
        assert_eq!(fields[1], "08:56:44");
    }

    #[test]
    fn a_utc_timestamp_is_written_as_its_wall_clock() {
        let fields = activity_fields(&activity("2026-01-01T23:30:00Z"), Some(&alpha()), &[]);
        assert_eq!(fields[0], "2026-01-01");
        assert_eq!(fields[1], "23:30:00");
    }

    #[test]
    fn a_fractional_amount_is_scaled_by_its_decimal_places() {
        let scaled = ActivityType {
            decimal_places: 2,
            ..alpha()
        };
        let mut a = activity("2026-01-01T08:00:00-08");
        a.amount = 125;
        assert_eq!(activity_fields(&a, Some(&scaled), &[])[3], "1.25");
        a.amount = 120;
        assert_eq!(activity_fields(&a, Some(&scaled), &[])[3], "1.20");
    }

    #[test]
    fn a_whole_number_amount_is_unchanged() {
        let a = activity("2026-01-01T08:00:00-08");
        assert_eq!(activity_fields(&a, Some(&alpha()), &[])[3], "15");
    }

    #[test]
    fn a_negative_amount_stays_numeric() {
        let mut a = activity("2026-01-01T08:00:00-08");
        a.amount = -5;
        assert_eq!(
            activity_fields(&a, Some(&alpha()), &[])[3],
            "-5",
            "the formula guard is for text columns only"
        );
    }

    #[test]
    fn type_unit_and_location_are_resolved_by_name() {
        let mut a = activity("2026-01-01T08:00:00-08");
        a.known_location_id = Some(10);
        let fields = activity_fields(&a, Some(&alpha()), &[gym()]);
        assert_eq!(fields[2], "Alpha");
        assert_eq!(fields[4], "oz");
        assert_eq!(fields[6], "Gym");
    }

    #[test]
    fn a_dangling_location_leaves_only_that_field_empty() {
        let mut a = activity("2026-01-01T08:00:00-08");
        a.known_location_id = Some(999);
        a.duration_seconds = Some(1805);
        a.notes = Some("Note one".to_owned());
        assert_eq!(
            activity_fields(&a, Some(&alpha()), &[gym()]),
            [
                "2026-01-01",
                "08:00:00",
                "Alpha",
                "15",
                "oz",
                "0:30:05",
                "",
                "Note one"
            ]
        );
    }

    #[test]
    fn an_unknown_type_leaves_its_fields_empty_and_the_amount_raw() {
        let mut a = activity("2026-01-01T08:00:00-08");
        a.amount = 125;
        let fields = activity_fields(&a, None, &[]);
        assert_eq!(fields[2], "");
        assert_eq!(fields[3], "125");
        assert_eq!(fields[4], "");
    }

    #[test]
    fn a_type_without_a_unit_leaves_unit_empty() {
        let no_unit = ActivityType {
            unit: None,
            ..alpha()
        };
        let fields = activity_fields(&activity("2026-01-01T08:00:00-08"), Some(&no_unit), &[]);
        assert_eq!(fields[4], "");
    }

    #[test]
    fn absent_and_empty_notes_are_both_empty() {
        let absent = activity("2026-01-01T08:00:00-08");
        let mut empty = absent.clone();
        empty.notes = Some(String::new());
        assert_eq!(activity_fields(&absent, Some(&alpha()), &[])[7], "");
        assert_eq!(activity_fields(&empty, Some(&alpha()), &[])[7], "");
    }

    #[test]
    fn text_columns_are_guarded_and_quoted() {
        let odd_type = ActivityType {
            name: "-Reps, weighted".to_owned(),
            unit: Some("@kg".to_owned()),
            ..alpha()
        };
        let odd_place = KnownLocation {
            name: "=Home".to_owned(),
            ..gym()
        };
        let mut a = activity("2026-01-01T08:00:00-08");
        a.known_location_id = Some(10);
        a.notes = Some("-5 lbs".to_owned());
        let fields = activity_fields(&a, Some(&odd_type), &[odd_place]);
        assert_eq!(fields[2], "\"'-Reps, weighted\"");
        assert_eq!(fields[4], "'@kg");
        assert_eq!(fields[6], "'=Home");
        assert_eq!(fields[7], "'-5 lbs");
    }

    // ── Duration ──────────────────────────────────────────────────────────

    #[test]
    fn a_duration_is_hours_minutes_and_seconds() {
        assert_eq!(duration_field(Some(1805)), "0:30:05");
        assert_eq!(duration_field(Some(59)), "0:00:59");
        assert_eq!(duration_field(Some(3600)), "1:00:00");
    }

    #[test]
    fn a_long_duration_is_not_wrapped_at_24_hours() {
        assert_eq!(duration_field(Some(90000)), "25:00:00");
    }

    #[test]
    fn missing_or_non_positive_durations_are_empty() {
        assert_eq!(duration_field(None), "");
        assert_eq!(duration_field(Some(0)), "");
        assert_eq!(duration_field(Some(-30)), "");
    }

    #[test]
    fn the_largest_stored_duration_does_not_overflow() {
        // i32::MAX seconds: the arithmetic stays inside i32 because it only
        // divides and takes remainders.
        assert_eq!(duration_field(Some(i32::MAX)), "596523:14:07");
    }

    // ── Field writing ─────────────────────────────────────────────────────

    #[test]
    fn ordinary_text_is_untouched() {
        assert_eq!(text_field("Morning run"), "Morning run");
    }

    #[test]
    fn a_comma_forces_quoting() {
        assert_eq!(text_field("3 laps, easy"), "\"3 laps, easy\"");
    }

    #[test]
    fn embedded_quotes_are_doubled() {
        assert_eq!(
            text_field(r#"Felt "great", 3 laps"#),
            r#""Felt ""great"", 3 laps""#
        );
    }

    #[test]
    fn line_breaks_force_quoting() {
        assert_eq!(text_field("one\ntwo"), "\"one\ntwo\"");
        assert_eq!(text_field("one\r\ntwo"), "\"one\r\ntwo\"");
        assert_eq!(text_field("one\rtwo"), "\"one\rtwo\"");
    }

    #[test]
    fn each_formula_prefix_is_guarded() {
        assert_eq!(text_field("=1+1"), "'=1+1");
        assert_eq!(text_field("+1"), "'+1");
        assert_eq!(text_field("-5 lbs"), "'-5 lbs");
        assert_eq!(text_field("@SUM(A1)"), "'@SUM(A1)");
    }

    #[test]
    fn a_prefix_later_in_the_text_is_not_guarded() {
        assert_eq!(text_field("a=b"), "a=b");
        assert_eq!(text_field("well-paced"), "well-paced");
    }

    #[test]
    fn the_guard_is_applied_before_quoting() {
        assert_eq!(text_field(r#"=HYPERLINK("x")"#), r#""'=HYPERLINK(""x"")""#);
    }

    #[test]
    fn non_ascii_text_passes_through_unescaped() {
        assert_eq!(text_field("Café 🏃‍♀️ naïve"), "Café 🏃‍♀️ naïve");
    }

    #[test]
    fn an_empty_value_is_an_empty_field() {
        assert_eq!(text_field(""), "");
    }

    // ── Document ──────────────────────────────────────────────────────────

    const DEFAULT_HEADER: &str = "Date,Time,Activity Type,Amount,Unit,Duration,Location,Notes\r\n";

    fn secret() -> ActivityType {
        ActivityType {
            id: 2,
            name: "Secret".to_owned(),
            is_private: true,
            ..alpha()
        }
    }

    fn with(id: i32, activity_type_id: i32, when: &str) -> Activity {
        Activity {
            id,
            activity_type_id,
            ..activity(when)
        }
    }

    /// Data rows only, with the byte-order mark and header stripped.
    fn body(csv: &str) -> Vec<&str> {
        csv.split_terminator("\r\n").skip(1).collect()
    }

    #[test]
    fn the_file_starts_with_the_utf8_byte_order_mark() {
        let csv = to_csv(&[], &[], &[], false);
        assert_eq!(&csv.as_bytes()[..3], [0xEF, 0xBB, 0xBF]);
    }

    #[test]
    fn an_empty_profile_exports_only_the_header() {
        assert_eq!(
            to_csv(&[], &[], &[], false),
            format!("\u{FEFF}{DEFAULT_HEADER}")
        );
    }

    #[test]
    fn the_private_header_adds_one_column() {
        assert_eq!(
            to_csv(&[], &[], &[], true),
            "\u{FEFF}Date,Time,Activity Type,Amount,Unit,Duration,Location,Notes,Private\r\n"
        );
    }

    #[test]
    fn every_row_ends_in_crlf_including_the_last() {
        let csv = to_csv(
            &[with(1, 1, "2026-01-01T08:00:00-08")],
            &[alpha()],
            &[],
            false,
        );
        assert_eq!(
            csv,
            format!("\u{FEFF}{DEFAULT_HEADER}2026-01-01,08:00:00,Alpha,15,oz,,,\r\n")
        );
    }

    #[test]
    fn private_activities_are_left_out_by_default() {
        let csv = to_csv(
            &[
                with(1, 1, "2026-01-01T08:00:00-08"),
                with(2, 2, "2026-01-01T09:00:00-08"),
            ],
            &[alpha(), secret()],
            &[],
            false,
        );
        assert_eq!(body(&csv), ["2026-01-01,08:00:00,Alpha,15,oz,,,"]);
        assert!(!csv.contains("Secret"));
    }

    #[test]
    fn opting_in_includes_private_activities_and_marks_them() {
        let csv = to_csv(
            &[
                with(1, 1, "2026-01-01T08:00:00-08"),
                with(2, 2, "2026-01-01T09:00:00-08"),
            ],
            &[alpha(), secret()],
            &[],
            true,
        );
        assert_eq!(
            body(&csv),
            [
                "2026-01-01,08:00:00,Alpha,15,oz,,,,FALSE",
                "2026-01-01,09:00:00,Secret,15,oz,,,,TRUE",
            ]
        );
    }

    #[test]
    fn an_activity_of_an_unknown_type_is_kept_as_not_private() {
        let orphan = with(1, 99, "2026-01-01T08:00:00-08");
        let excluded = to_csv(std::slice::from_ref(&orphan), &[secret()], &[], false);
        assert_eq!(body(&excluded), ["2026-01-01,08:00:00,,15,,,,"]);

        let included = to_csv(&[orphan], &[secret()], &[], true);
        assert_eq!(body(&included), ["2026-01-01,08:00:00,,15,,,,,FALSE"]);
    }

    #[test]
    fn out_of_order_input_comes_out_chronological() {
        let csv = to_csv(
            &[
                with(3, 1, "2026-01-03T08:00:00-08"),
                with(1, 1, "2026-01-01T08:00:00-08"),
                with(2, 1, "2026-01-02T08:00:00-08"),
            ],
            &[alpha()],
            &[],
            false,
        );
        let dates: Vec<&str> = body(&csv)
            .iter()
            .map(|r| r.split(',').next().expect("has a date"))
            .collect();
        assert_eq!(dates, ["2026-01-01", "2026-01-02", "2026-01-03"]);
    }

    #[test]
    fn equal_times_are_ordered_by_id() {
        let mut first = with(7, 1, "2026-01-01T08:00:00-08");
        first.notes = Some("seven".to_owned());
        let mut second = with(3, 1, "2026-01-01T08:00:00-08");
        second.notes = Some("three".to_owned());

        let csv = to_csv(&[first, second], &[alpha()], &[], false);
        let notes: Vec<&str> = body(&csv)
            .iter()
            .map(|r| r.rsplit(',').next().expect("has notes"))
            .collect();
        assert_eq!(notes, ["three", "seven"]);
    }

    #[test]
    fn ordering_follows_the_wall_clock_not_the_instant() {
        // 09:00 at -05 is earlier as an instant than 08:00 at -08, but the app
        // shows 08:00 first, and so does the file.
        let csv = to_csv(
            &[
                with(1, 1, "2026-01-01T09:00:00-05"),
                with(2, 1, "2026-01-01T08:00:00-08"),
            ],
            &[alpha()],
            &[],
            false,
        );
        let times: Vec<&str> = body(&csv)
            .iter()
            .map(|r| r.split(',').nth(1).expect("has a time"))
            .collect();
        assert_eq!(times, ["08:00:00", "09:00:00"]);
    }

    #[test]
    fn a_multi_line_note_stays_inside_one_quoted_field() {
        let mut a = with(1, 1, "2026-01-01T08:00:00-08");
        a.notes = Some("line one\nline two".to_owned());
        let csv = to_csv(&[a], &[alpha()], &[], false);
        assert!(csv.ends_with(",\"line one\nline two\"\r\n"));
    }

    // ── From storage ──────────────────────────────────────────────────────

    /// A store holding the de-identified real profile.
    fn fixture_store() -> WeekBucketed<MemStorage> {
        let storage = WeekBucketed::new(MemStorage::new());
        block_on(ExportImportService::new(&storage).import(&read_fixture("export.json")))
            .expect("the fixture imports");
        storage
    }

    fn assert_chronological(csv: &str) {
        let stamps: Vec<String> = body(csv)
            .iter()
            .map(|r| {
                let mut fields = r.split(',');
                format!(
                    "{} {}",
                    fields.next().expect("date"),
                    fields.next().expect("time")
                )
            })
            .collect();
        assert!(
            stamps.windows(2).all(|w| w[0] <= w[1]),
            "rows must be oldest first"
        );
    }

    #[test]
    fn the_real_profile_exports_every_activity_when_private_types_are_included() {
        let storage = fixture_store();
        let csv = block_on(SpreadsheetExportService::new(&storage).export(true)).expect("exports");

        assert_eq!(body(&csv).len(), 527);
        assert_eq!(
            body(&csv).iter().filter(|r| r.ends_with(",TRUE")).count(),
            12
        );
        assert_chronological(&csv);
    }

    #[test]
    fn the_real_profile_leaves_out_its_private_activities_by_default() {
        let storage = fixture_store();
        let csv = block_on(SpreadsheetExportService::new(&storage).export(false)).expect("exports");

        // 527 activities, 12 of them under the fixture's one private type.
        assert_eq!(body(&csv).len(), 515);
        assert!(csv.starts_with(&format!("\u{FEFF}{DEFAULT_HEADER}")));
        assert_chronological(&csv);
    }

    #[test]
    fn importing_a_csv_export_fails_and_leaves_the_profile_intact() {
        let storage = fixture_store();
        let csv = block_on(SpreadsheetExportService::new(&storage).export(true)).expect("exports");
        let before = storage.inner().snapshot();

        let error = block_on(ExportImportService::new(&storage).import(&csv))
            .expect_err("a CSV is not an importable export");

        assert!(error.to_string().starts_with("Invalid import data format"));
        assert_eq!(
            storage.inner().snapshot(),
            before,
            "import validates before it clears, so nothing is lost"
        );
    }

    #[test]
    fn an_empty_store_exports_only_the_header() {
        let storage = WeekBucketed::new(MemStorage::new());
        let csv = block_on(SpreadsheetExportService::new(&storage).export(false)).expect("exports");
        assert_eq!(csv, format!("\u{FEFF}{DEFAULT_HEADER}"));
    }
}
