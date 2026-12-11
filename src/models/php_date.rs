use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde::Serializer;

/// Serialises a date the way Laravel's `Model::serializeDate` does: UTC with microseconds.
pub fn serialize<S: Serializer>(date: &Option<Timestamp>, serializer: S) -> Result<S::Ok, S::Error> {
    match date {
        Some(date) => serializer.collect_str(&date.strftime("%Y-%m-%dT%H:%M:%S.%6fZ")),
        None => serializer.serialize_none(),
    }
}

/// Carbon's `toIso8601String()` in the app's UTC time zone: how PHP's MCP tools present a date
/// (`2026-01-15T09:02:00+00:00`) and how it builds some props by hand.
pub fn iso8601(date: &Timestamp) -> String {
    date.strftime("%Y-%m-%dT%H:%M:%S+00:00").to_string()
}

/// [`serialize`] for a `NOT NULL` column.
pub fn serialize_required<S: Serializer>(date: &Timestamp, serializer: S) -> Result<S::Ok, S::Error> {
    serialize(&Some(*date), serializer)
}

/// Serialises a `date`-cast column the way Laravel does: midnight UTC with microseconds.
pub fn serialize_day<S: Serializer>(day: &Option<Date>, serializer: S) -> Result<S::Ok, S::Error> {
    match day {
        Some(day) => serializer.collect_str(&day.strftime("%Y-%m-%dT00:00:00.000000Z")),
        None => serializer.serialize_none(),
    }
}
