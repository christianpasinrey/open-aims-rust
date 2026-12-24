//! The issue, team and state a call names, for every tool that works on one issue.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

use crate::core::workspace::CurrentWorkspace;
use crate::mcp::ToolError;
use crate::mcp::validation::{Validated, php_string, php_trim};
use crate::modules::issues::identifier;
use crate::modules::issues::models::Issue;
use crate::modules::teams::models::{Team, WorkflowState};

/// The two ways to name an issue: `identifier`, or `query` with words of its title.
pub const IDENTIFIER_RULE: &str = "nullable|string|max:255|required_without:query";
pub const QUERY_RULE: &str = "nullable|string|max:255";
pub const IDENTIFIER_DESCRIPTION: &str =
    "Issue id (e.g. \"LAM-275\"). Omit it and pass `query` when you only know words of the title.";
pub const QUERY_DESCRIPTION: &str =
    "Words from the issue title (accents and case ignored); several matches return a list to choose from.";

/// A strict identifier, and one as speech is transcribed: "ENG 3", "eng3".
static IDENTIFIER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z]+-[0-9]+$").expect("a valid pattern"));
static SPOKEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([A-Za-z]+)\s*-?\s*([0-9]+)$").expect("a valid pattern"));

/// How many matches a reply lists when it cannot choose.
const CANDIDATES: usize = 5;

/// The issue a call names.
pub struct Named {
    pub team: Team,
    pub issue: Issue,
    /// Found by its title: a tool that destroys asks again with the identifier.
    pub by_title: bool,
}

impl Named {
    pub fn identifier(&self) -> String {
        format!("{}-{}", self.team.key, self.issue.number)
    }

    /// `ENG-3 «Its title»`, for the texts a person hears.
    pub fn label(&self) -> String {
        format!("{} «{}»", self.identifier(), self.issue.title)
    }
}

/// Whether a title that matches several issues may settle on the only open one. A read may; a
/// write never acts on a guess.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Guess {
    OnlyOpen,
    Never,
}

/// The fork's `resolveIssueRef`: the issue `identifier` names, or else the one whose title has every
/// word of `query`. An `identifier` that is not `TEAMKEY-N` is read as a title too, unless it is a
/// team's key and a number: "ENG 3" is an issue, "fase 2" a title.
pub async fn named_issue(ws: &CurrentWorkspace, args: &Validated<'_>, guess: Guess) -> Result<Named, ToolError> {
    let text = args
        .filled("identifier")
        .or_else(|| args.filled("query"))
        .map(php_string)
        .unwrap_or_default();
    named_by_text(ws, &text, guess).await
}

/// The issue a single text names: its identifier, as written or as spoken, or words of its title.
pub async fn named_by_text(ws: &CurrentWorkspace, text: &str, guess: Guess) -> Result<Named, ToolError> {
    let text = php_trim(text);

    let identifier = if IDENTIFIER.is_match(text) {
        Some(text.to_owned())
    } else {
        match SPOKEN.captures(text) {
            Some(parts)
                if ws
                    .query::<Team>()
                    .filter(Team::key.eq(parts[1].to_ascii_uppercase()))
                    .exists()
                    .await? =>
            {
                Some(format!("{}-{}", &parts[1], &parts[2]))
            }
            _ => None,
        }
    };
    if let Some(identifier) = identifier {
        let (team, issue) = team_and_issue(ws, &identifier).await?;
        return Ok(Named {
            team,
            issue,
            by_title: false,
        });
    }

    let issue = issue_by_title(ws, text, guess).await?;
    let team = ws.query::<Team>().filter(Team::id.eq(issue.team_id)).first().await?;
    Ok(Named {
        team: team.ok_or_else(|| ToolError::failed("a found issue has a team"))?,
        issue,
        by_title: true,
    })
}

/// The only live issue whose title has every word of `text`, or the only one titled exactly so. The
/// column's collation ignores case and accents.
async fn issue_by_title(ws: &CurrentWorkspace, text: &str, guess: Guess) -> Result<Issue, ToolError> {
    let words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().count() >= 3 || (!word.is_empty() && word.chars().all(|c| c.is_ascii_digit())))
        .collect();
    if words.is_empty() {
        return Err(ToolError::message(laravel::lang::get!(
            "“:text” is too short to look for an issue. Give its identifier (e.g. ENG-12) or more words of its title.",
            text = text
        )));
    }

    let states: HashMap<u64, WorkflowState> = ws
        .query::<WorkflowState>()
        .get()
        .await?
        .into_iter()
        .map(|state| (state.id, state))
        .collect();
    let (closed, open): (Vec<u64>, Vec<u64>) = states
        .keys()
        .partition(|id| ["completed", "canceled"].contains(&states[id].kind.as_str()));
    // One more than is listed says whether there are more; the open ones go first.
    let matching = async |state_ids: Vec<u64>| {
        let mut query = ws
            .query::<Issue>()
            .filter(Issue::archived_at.is_null() & Issue::workflow_state_id.is_in(state_ids));
        for word in &words {
            query = query.filter(Issue::title.like(format!("%{word}%")));
        }
        query
            .order_by(Issue::updated_at.desc())
            .order_by(Issue::id.desc())
            .limit(CANDIDATES as u64 + 1)
            .get()
            .await
    };
    let mut matches = matching(open).await?;
    let open_matches = matches.len();
    matches.extend(matching(closed).await?);

    match matches.len() {
        0 => {
            return Err(ToolError::message(laravel::lang::get!(
                "No issue matches “:text”. Try other words of its title or its identifier (e.g. ENG-12).",
                text = text
            )));
        }
        1 => return Ok(matches.remove(0)),
        _ if guess == Guess::OnlyOpen && open_matches == 1 => return Ok(matches.remove(0)),
        _ => {}
    }
    let mut exact = ws
        .query::<Issue>()
        .filter(Issue::archived_at.is_null() & Issue::title.eq(text))
        .limit(2)
        .get()
        .await?;
    if exact.len() == 1 {
        return Ok(exact.remove(0));
    }

    let keys: HashMap<u64, String> = ws
        .query::<Team>()
        .get()
        .await?
        .into_iter()
        .map(|team| (team.id, team.key))
        .collect();
    let candidates: Vec<String> = matches
        .iter()
        .take(CANDIDATES)
        .map(|issue| {
            format!(
                "{}-{} «{}» ({})",
                keys.get(&issue.team_id).map_or("", String::as_str),
                issue.number,
                issue.title,
                states
                    .get(&issue.workflow_state_id)
                    .map_or("", |state| state.name.as_str())
            )
        })
        .collect();
    Err(ToolError::message(laravel::lang::get!(
        "Several issues match “:text”: :candidates. Which one? Repeat with its identifier.",
        text = text,
        candidates = candidates.join(", ")
    )))
}

/// `ENG-3` for a strict identifier or one as speech is transcribed ("ENG 3", "eng3").
pub fn spoken_identifier(text: &str) -> Option<String> {
    let text = php_trim(text);
    if IDENTIFIER.is_match(text) {
        return Some(text.to_owned());
    }
    let parts = SPOKEN.captures(text)?;
    Some(format!("{}-{}", &parts[1], &parts[2]))
}

/// The team the key of `typed` names in the workspace and its live issue. Both lookups go through
/// the door: another workspace's key is "Team '{KEY}' not found." like an unknown one, and a trashed
/// issue is "Issue {typed} not found." (`typed` as the caller wrote it). `typed` passed the
/// identifier rule, so it parses.
pub async fn team_and_issue(ws: &CurrentWorkspace, typed: &str) -> Result<(Team, Issue), ToolError> {
    let (key, number) = parse(typed)?;
    let team = team(ws, &key).await?;
    let issue = issue(ws, &team, number, typed).await?;
    Ok((team, issue))
}

/// The upper-cased key and the number of an identifier that passed [`IDENTIFIER_RULE`].
pub fn parse(typed: &str) -> Result<(String, u64), ToolError> {
    identifier::parse(typed).ok_or_else(|| ToolError::failed("a validated identifier does not parse"))
}

/// The team `key` names: "Team '{key}' not found." otherwise.
pub async fn team(ws: &CurrentWorkspace, key: &str) -> Result<Team, ToolError> {
    match ws.query::<Team>().filter(Team::key.eq(key)).first().await? {
        Some(team) => Ok(team),
        None => Err(ToolError::message(format!("Team '{key}' not found."))),
    }
}

/// The live issue `number` of `team`: "Issue {typed} not found." otherwise.
pub async fn issue(ws: &CurrentWorkspace, team: &Team, number: u64, typed: &str) -> Result<Issue, ToolError> {
    let issue = ws
        .query::<Issue>()
        .filter(Issue::team_id.eq(team.id) & Issue::number.eq(number))
        .first()
        .await?;
    issue.ok_or_else(|| ToolError::message(format!("Issue {typed} not found.")))
}

/// What a tool answers when its write found the issue gone since the tool looked it up
/// ([`identifier::gone_since_read`] made the door's refusal [`identifier::IssueNotFound::Issue`]):
/// `not_found`, the tool's own text for an issue its lookup does not find. Any other error is the
/// failure it is.
pub fn not_found_since_lookup(error: laravel::Error, not_found: impl FnOnce() -> String) -> ToolError {
    if error.downcast_ref::<identifier::IssueNotFound>() == Some(&identifier::IssueNotFound::Issue) {
        ToolError::message(not_found())
    } else {
        error.into()
    }
}

/// The team's state called `typed` (the column ignores case and accents), or else its first state of
/// the kind that word means: a team whose states are in Spanish still understands "Done", and one with
/// its own names "hecha". The team's own names always win.
pub async fn state(ws: &CurrentWorkspace, team_id: u64, typed: &str) -> laravel::Result<Option<WorkflowState>> {
    let states = || ws.query::<WorkflowState>().filter(WorkflowState::team_id.eq(team_id));
    let named = states()
        .filter(WorkflowState::name.eq(typed))
        .order_by(WorkflowState::id)
        .first()
        .await?;
    if named.is_some() {
        return Ok(named);
    }
    let Some(kind) = kind_meant_by(typed) else {
        return Ok(None);
    };
    states()
        .filter(WorkflowState::kind.eq(kind))
        .order_by(WorkflowState::position)
        .order_by(WorkflowState::id)
        .first()
        .await
}

fn kind_meant_by(word: &str) -> Option<&'static str> {
    Some(match word.trim().to_lowercase().as_str() {
        "hecho" | "hecha" | "terminado" | "terminada" | "completado" | "completada" | "finalizado" | "finalizada"
        | "cerrado" | "cerrada" | "done" | "completed" => "completed",
        "en curso" | "en progreso" | "empezado" | "empezada" | "iniciado" | "iniciada" | "started" | "in progress" => {
            "started"
        }
        "pendiente" | "por hacer" | "todo" | "to do" | "unstarted" => "unstarted",
        "backlog" => "backlog",
        "por revisar" | "triage" => "triage",
        "cancelado" | "cancelada" | "canceled" | "cancelled" => "canceled",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::not_found_since_lookup;
    use crate::mcp::ToolError;
    use crate::modules::issues::identifier::IssueNotFound;

    #[test]
    fn only_an_issue_gone_since_the_lookup_is_the_tools_not_found() {
        let gone = not_found_since_lookup(IssueNotFound::Issue.into(), || "Issue ENG-1 not found.".to_owned());
        assert!(matches!(gone, ToolError::Message(text) if text == "Issue ENG-1 not found."));
        for other in [
            laravel::Error::from(IssueNotFound::Team),
            laravel::Error::msg("connection lost"),
        ] {
            assert!(matches!(
                not_found_since_lookup(other, String::new),
                ToolError::Failed(_)
            ));
        }
    }
}
