//! The numeric `{id}` segment of a route, read one way for every route.
//!
//! PHP constrains these segments in its router (`whereNumber`, `\d+`): anything but ASCII digits is
//! no route at all, the router's plain `404`. A run of digits too long for the id type names no row
//! (decision D37; PHP: a `TypeError`, a `500`), so each route answers it as its own "not found".

/// A segment of digits: an id, or a number no `u64` holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteId {
    Id(u64),
    TooLarge,
}

impl RouteId {
    /// The id, `None` for a number past `u64`.
    pub fn id(self) -> Option<u64> {
        match self {
            Self::Id(id) => Some(id),
            Self::TooLarge => None,
        }
    }
}

/// `None` when `raw` is empty or not all ASCII digits (the caller answers its own `404`, as today).
pub fn route_id(raw: &str) -> Option<RouteId> {
    if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(raw.parse().map_or(RouteId::TooLarge, RouteId::Id))
}

/// [`route_id`] for the routes PHP's router constrains: anything but digits is the router's plain
/// `404`; a number past `u64` is `None`, for the route to answer as an id that names no row.
pub fn route_id_or_404(raw: &str) -> laravel::Result<Option<u64>> {
    route_id(raw).map(RouteId::id).ok_or_else(|| laravel::abort(404))
}

#[cfg(test)]
mod tests {
    use super::{RouteId, route_id};

    #[test]
    fn digits_only_and_past_u64_too_large() {
        for raw in ["", "+5", "-5", "abc", " 5", "5 ", "1e3", "0x1A", "５", "1.0"] {
            assert_eq!(route_id(raw), None, "{raw:?}");
        }
        assert_eq!(route_id("0"), Some(RouteId::Id(0)));
        assert_eq!(route_id("007"), Some(RouteId::Id(7)));
        assert_eq!(route_id("18446744073709551615"), Some(RouteId::Id(u64::MAX)));
        assert_eq!(route_id("18446744073709551616"), Some(RouteId::TooLarge));
        assert_eq!(route_id("100000000000000000000"), Some(RouteId::TooLarge));
    }
}
