//! What an agent needs a person to decide. Asking leaves the issue waiting; the answer to the last
//! open question sends them all back as one comment, and any comment of the team gives the issue
//! back to the agent (`agents::notify`).

use laravel::db::{self, Json};
use laravel::model::Fill;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use super::models::IssueQuestion;
use crate::core::workspace::CurrentWorkspace;
use crate::models::php_date::iso8601;
use crate::modules::agents::who_answers;
use crate::modules::issues::comments;
use crate::modules::issues::identifier::{IssueCall, gone_since_read};
use crate::modules::issues::models::Issue;
use crate::modules::workspaces::members::member_users;

const MOST_OPTIONS: usize = 6;
const LONGEST_OPTION: usize = 300;

pub struct Asked {
    pub text: String,
    pub options: Vec<String>,
}

#[derive(Fill)]
#[fills(IssueQuestion)]
struct NewQuestion {
    issue_id: u64,
    position: u16,
    body: String,
    options: Option<Json<Vec<String>>>,
    asked_by_user_id: Option<u64>,
}

#[derive(Fill)]
#[fills(Issue)]
struct Waiting {
    waiting_reply_since: Option<Timestamp>,
}

/// Asks and answers the names of who will hear of it.
pub async fn ask(ws: &CurrentWorkspace, issue: &Issue, asked: &[Asked]) -> laravel::Result<Vec<String>> {
    db::transaction(async |_| {
        let issue = ws
            .lock(issue)
            .await
            .map_err(|error| gone_since_read(IssueCall::Row, error))?;
        let last = ws
            .query::<IssueQuestion>()
            .filter(IssueQuestion::issue_id.eq(issue.id))
            .order_by(IssueQuestion::position.desc())
            .value(IssueQuestion::position)
            .await?
            .unwrap_or(0);
        let mut lines = Vec::new();
        for (number, question) in (1..).zip(asked) {
            let options: Vec<String> = question
                .options
                .iter()
                .map(|option| option.trim().chars().take(LONGEST_OPTION).collect::<String>())
                .filter(|option| !option.is_empty())
                .take(MOST_OPTIONS)
                .collect();
            let body = question.text.trim().to_owned();
            lines.push(if options.is_empty() {
                format!("{number}. {body}")
            } else {
                format!("{number}. {body} ({})", options.join(" / "))
            });
            ws.create(NewQuestion {
                issue_id: issue.id,
                position: last.saturating_add(number),
                body,
                options: (!options.is_empty()).then_some(Json(options)),
                asked_by_user_id: Some(ws.user_id()),
            })
            .await?;
        }
        let title = laravel::lang::choice!(asked.len(), "Question:", ":count questions:");
        comments::question(ws, issue.id, format!("{title}\n{}", lines.join("\n"))).await?;
        let waiting = Waiting {
            waiting_reply_since: Some(laravel::now().timestamp()),
        };
        ws.update(&issue, waiting).await?;
        who_answers::subscribe(ws, &issue).await
    })
    .await
}

#[derive(Fill)]
#[fills(IssueQuestion)]
struct Answered {
    answer: Option<String>,
    answered_by_user_id: Option<u64>,
    answered_at: Option<Timestamp>,
    reported_at: Option<Timestamp>,
}

#[derive(Fill)]
#[fills(IssueQuestion)]
struct Reported {
    reported_at: Option<Timestamp>,
}

/// Stores the answer; whether it was the last one open. An answer that changes one already sent is
/// sent again.
pub async fn answer(
    ws: &CurrentWorkspace,
    issue: &Issue,
    question: &IssueQuestion,
    answer: &str,
) -> laravel::Result<bool> {
    db::transaction(async |_| {
        // Two last answers at once: the second waits and sees the first.
        ws.lock(issue)
            .await
            .map_err(|error| gone_since_read(IssueCall::Row, error))?;
        let now = laravel::now().timestamp();
        let answered = Answered {
            answer: Some(answer.trim().to_owned()),
            answered_by_user_id: Some(ws.user_id()),
            answered_at: Some(now),
            reported_at: None,
        };
        ws.update(question, answered).await?;
        let questions = of(ws, issue).await?;
        if questions.iter().any(|question| question.answered_at.is_none()) {
            return Ok(false);
        }
        let mut lines = Vec::new();
        for question in questions.iter().filter(|question| question.reported_at.is_none()) {
            let reported = Reported { reported_at: Some(now) };
            ws.update(question, reported).await?;
            lines.push(format!(
                "{}. {}\n→ {}",
                question.position,
                question.body,
                question.answer.as_deref().unwrap_or_default()
            ));
        }
        let title = laravel::lang::get!("Answers:");
        comments::internal(ws, issue.id, format!("{title}\n{}", lines.join("\n\n"))).await?;
        Ok(true)
    })
    .await
}

pub async fn of(ws: &CurrentWorkspace, issue: &Issue) -> laravel::Result<Vec<IssueQuestion>> {
    ws.query::<IssueQuestion>()
        .filter(IssueQuestion::issue_id.eq(issue.id))
        .order_by(IssueQuestion::position)
        .order_by(IssueQuestion::id)
        .get()
        .await
}

/// The questions as the page and the tools show them, in the order given.
pub async fn json(ws: &CurrentWorkspace, questions: &[IssueQuestion]) -> laravel::Result<Vec<Value>> {
    let people: Vec<u64> = questions
        .iter()
        .flat_map(|question| [question.asked_by_user_id, question.answered_by_user_id])
        .flatten()
        .collect();
    let people = member_users(ws, people).await?;
    let name = |id: Option<u64>| id.and_then(|id| people.get(&id)).map(|user| &user.name);
    Ok(questions
        .iter()
        .map(|question| {
            json!({
                "id": question.id,
                "position": question.position,
                "text": question.body,
                "options": question.options.as_ref().map(|options| options.0.clone()).unwrap_or_default(),
                "asked_by": name(question.asked_by_user_id),
                "asked_at": question.created_at.as_ref().map(iso8601),
                "answer": question.answer,
                "answered_by": name(question.answered_by_user_id),
                "answered_at": question.answered_at.as_ref().map(iso8601),
            })
        })
        .collect())
}
