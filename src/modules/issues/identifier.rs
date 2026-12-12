//! PHP's `resolveIssue($identifier)`, repeated verbatim in `IssueWriteController`,
//! `IssueDetailController`, `IssuePreviewController` and `IssueResourceController`: a `TEAMKEY-N`
//! identifier to its team and issue, or a `404` with one of three messages. (The MCP flavour, with
//! its own messages, is `refs::find_issue_by_identifier`.)

use std::sync::LazyLock;

use laravel::errors::Status;
use regex::Regex;

use crate::core::workspace::CurrentWorkspace;
use crate::modules::issues::models::Issue;
use crate::modules::teams::models::Team;

/// PHP's `/^([A-Za-z]+)-(\d+)$/`: no `u` flag (ASCII digits) and no `D` flag, so `$` also matches
/// before one trailing newline.
static IDENTIFIER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([A-Za-z]+)-([0-9]+)\n?$").expect("a valid pattern"));

/// Why an identifier names no issue; each renders as a `404` with PHP's message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Status)]
#[status(404)]
pub enum IssueNotFound {
    #[error("Invalid issue identifier.")]
    Invalid,
    #[error("Team not found.")]
    Team,
    #[error("Issue not found.")]
    Issue,
}

/// The upper-cased team key and the number of a well-formed identifier. A number too large for
/// `u64` saturates (PHP's `(int)` saturates too): no issue has it.
pub fn parse(identifier: &str) -> Option<(String, u64)> {
    let parts = IDENTIFIER.captures(identifier)?;
    let number = parts[2].parse().unwrap_or(u64::MAX);
    Some((parts[1].to_ascii_uppercase(), number))
}

/// The team and the live (not trashed) issue the identifier names in the door's workspace. A key
/// of another workspace is `Team`, exactly like an unknown key.
pub async fn resolve(ws: &CurrentWorkspace, identifier: &str) -> laravel::Result<Result<(Team, Issue), IssueNotFound>> {
    let Some((key, number)) = parse(identifier) else {
        return Ok(Err(IssueNotFound::Invalid));
    };
    let Some(team) = ws.query::<Team>().filter(Team::key.eq(key)).first().await? else {
        return Ok(Err(IssueNotFound::Team));
    };
    let issue = ws
        .query::<Issue>()
        .filter(Issue::team_id.eq(team.id) & Issue::number.eq(number))
        .first()
        .await?;

    Ok(issue.map(|issue| (team, issue)).ok_or(IssueNotFound::Issue))
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn parses_like_the_php_pattern() {
        assert_eq!(parse("eng-12"), Some(("ENG".to_owned(), 12)));
        assert_eq!(parse("ENG-007"), Some(("ENG".to_owned(), 7)));
        assert_eq!(
            parse("ENG-1\n"),
            Some(("ENG".to_owned(), 1)),
            "`$` allows one trailing newline"
        );
        for refused in [
            "",
            "ENG",
            "ENG-",
            "-1",
            "E1-1",
            "ENG-1-2",
            "ENG-1\n\n",
            " ENG-1",
            "ENG-١",
            "ENG_1",
        ] {
            assert_eq!(parse(refused), None, "{refused:?}");
        }
        assert_eq!(parse("ENG-99999999999999999999"), Some(("ENG".to_owned(), u64::MAX)));
    }
}
