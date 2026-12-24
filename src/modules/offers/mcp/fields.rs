//! What the tools that write offers read from a call.

use laravel::time::civil::Date;

use crate::mcp::ToolError;
use crate::mcp::validation::{Validated, php_int, php_trim, text_of};
use crate::modules::offers::money::parse_euros;

/// The last day to decide, `YYYY-MM-DD`; blank is none.
pub(super) fn last_day(args: &Validated<'_>) -> Result<Option<Date>, ToolError> {
    let text = text_of(args, "valid_until");
    let text = php_trim(&text);
    if text.is_empty() {
        return Ok(None);
    }
    Date::strptime("%Y-%m-%d", text).map(Some).map_err(|_| {
        ToolError::message(laravel::lang::get!(
            "“:text” is not a date. Write it as YYYY-MM-DD.",
            text = text
        ))
    })
}

pub(super) fn price(args: &Validated<'_>) -> Result<u64, ToolError> {
    parse_euros(&text_of(args, "price"))
        .ok_or_else(|| ToolError::message(laravel::lang::get!("Write the price in euros, for example 1.250,00.")))
}

/// A number the rules already bounded.
pub(super) fn small<T: TryFrom<i64>>(args: &Validated<'_>, name: &str) -> Option<T> {
    args.filled_or_zero(name)
        .and_then(|value| T::try_from(php_int(value)).ok())
}
