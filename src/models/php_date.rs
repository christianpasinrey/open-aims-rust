use laravel::time::Timestamp;
use serde::Serializer;

/// Serialises a date the way Laravel's `Model::serializeDate` does: UTC with microseconds.
pub fn serialize<S: Serializer>(date: &Option<Timestamp>, serializer: S) -> Result<S::Ok, S::Error> {
    match date {
        Some(date) => serializer.collect_str(&date.strftime("%Y-%m-%dT%H:%M:%S.%6fZ")),
        None => serializer.serialize_none(),
    }
}
