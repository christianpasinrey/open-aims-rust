use laravel::model::Fill;
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::json;

use super::deliveries::{self, NotPending};
use super::evidence::{self, EvidenceForm, path};
use super::ideas::{self, Kind};
use super::models::{Delivery, IssueQuestion};
use super::{criteria, questions, variants};
use crate::core::portal::{ClientPortal, delivery_of_member};
use crate::core::workspace::CurrentWorkspace;
use crate::http::route_id::route_id_or_404;
use crate::http::toast;
use crate::models::User;
use crate::modules::issues::identifier;
use crate::modules::issues::models::Issue;
use crate::modules::workspaces::models::WorkspaceMember;

const GUESTS_DO_NOT_REVIEW: &str = "Guests cannot review deliveries.";
const GUESTS_DECIDE_NOTHING: &str = "Guests cannot decide this.";

#[laravel::input]
#[validate(authenticated)]
struct ApproveForm {
    #[validate(max_length(10000))]
    note: Option<String>,
}

pub async fn approve(
    ws: CurrentWorkspace,
    Params(delivery): Params<String>,
    request: Request,
) -> laravel::Result<Redirect> {
    let delivery = to_review(&ws, &delivery).await?;
    let form: ApproveForm = request.validate().await?;
    pending(deliveries::approve(&ws, &delivery, form.note).await)?;
    toast::success(laravel::lang::get!("Delivery approved: the task is done."))?;
    Ok(Redirect::back())
}

#[laravel::input]
#[validate(authenticated)]
struct ReturnForm {
    #[validate(required, max_length(10000))]
    feedback: String,
}

pub async fn send_back(
    ws: CurrentWorkspace,
    Params(delivery): Params<String>,
    request: Request,
) -> laravel::Result<Redirect> {
    let delivery = to_review(&ws, &delivery).await?;
    let form: ReturnForm = request.validate().await?;
    pending(deliveries::send_back(&ws, &delivery, &form.feedback).await)?;
    toast::success(laravel::lang::get!("Delivery returned with your comments."))?;
    Ok(Redirect::back())
}

/// Somebody decided first: said in the form, not a failure.
fn pending(done: laravel::Result<()>) -> laravel::Result<()> {
    match done {
        Err(error) if error.downcast_ref::<NotPending>().is_some() => {
            invalid!(delivery => NotPending::message())
        }
        done => done,
    }
}

#[laravel::input]
#[validate(authenticated)]
struct ShareForm {
    shared: Option<bool>,
}

#[derive(Fill)]
#[fills(Delivery)]
struct Shared {
    shared_with_client: bool,
}

pub async fn share(
    ws: CurrentWorkspace,
    Params(delivery): Params<String>,
    request: Request,
) -> laravel::Result<Redirect> {
    let delivery = to_review(&ws, &delivery).await?;
    let form: ShareForm = request.validate().await?;
    let shared = Shared {
        shared_with_client: form.shared.unwrap_or(true),
    };
    let delivery = ws.update(&delivery, shared).await?;
    toast::success(if delivery.shared_with_client {
        laravel::lang::get!("The client sees it in their portal.")
    } else {
        laravel::lang::get!("The client no longer sees it.")
    })?;
    Ok(Redirect::back())
}

pub async fn add_media(
    ws: CurrentWorkspace,
    Params(delivery): Params<String>,
    request: Request,
) -> laravel::Result<Redirect> {
    let delivery = to_review(&ws, &delivery).await?;
    let form: EvidenceForm = request.validate().await?;
    evidence::attach(&ws, &delivery, &form).await?;
    toast::success(laravel::lang::get!("Added to the delivery."))?;
    Ok(Redirect::back())
}

/// `POST /api/deliveries/{delivery}/media`, with the token an agent uses for MCP.
pub async fn upload(
    user: Authenticated<User>,
    Params(delivery): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    let not_found = || laravel::abort(404);
    let id = route_id_or_404(&delivery)?.ok_or_else(not_found)?;
    let (ws, delivery) = delivery_of_member(&user, id).await?.ok_or_else(not_found)?;
    ws.require_editor(GUESTS_DO_NOT_REVIEW)?;
    let form: EvidenceForm = request.validate().await?;
    let media = evidence::attach(&ws, &delivery, &form).await?;
    let answer = json!({
        "id": media.id,
        "url": crate::mail::layout::app_link(&path(&media)),
        "summary": laravel::lang::get!("File added to the delivery."),
    });
    Ok((StatusCode::CREATED, Json(answer)).into_response())
}

#[laravel::input]
#[validate(authenticated)]
struct CriteriaForm {
    #[validate(max_items(30), each(max_length(1000)))]
    criteria: Vec<Option<String>>,
}

pub async fn save_criteria(
    ws: CurrentWorkspace,
    Params(identifier): Params<String>,
    request: Request,
) -> laravel::Result<Redirect> {
    let (_, issue) = identifier::resolve(&ws, &identifier).await??;
    let form: CriteriaForm = request.validate().await?;
    let lines: Vec<String> = form.criteria.into_iter().flatten().collect();
    criteria::replace(&ws, &issue, &lines).await?;
    Ok(Redirect::back())
}

#[laravel::input]
#[validate(authenticated)]
struct VariantsForm {
    #[validate(min_value(2), max_value(5))]
    count: usize,
    #[validate(max_items(5))]
    assignees: Option<Vec<Option<u64>>>,
    #[validate(max_length(5000))]
    brief: Option<String>,
}

pub async fn create_variants(
    ws: CurrentWorkspace,
    Params(identifier): Params<String>,
    request: Request,
) -> laravel::Result<Redirect> {
    ws.require_editor(GUESTS_DECIDE_NOTHING)?;
    let (team, issue) = identifier::resolve(&ws, &identifier).await??;
    let form: VariantsForm = request.validate().await?;
    let assignees = form.assignees.unwrap_or_default();
    for id in assignees.iter().flatten() {
        let member = ws
            .query::<WorkspaceMember>()
            .filter(WorkspaceMember::user_id.eq(*id))
            .exists()
            .await?;
        if !member {
            invalid!(assignees => laravel::lang::get!("Choose people of this workspace."));
        }
    }
    let made = variants::create(&ws, &team, &issue, form.count, &assignees, form.brief.as_deref()).await?;
    let made = match made {
        Ok(made) => made,
        Err(refusal) => invalid!(variants => refusal.message()),
    };
    let names: Vec<String> = made
        .iter()
        .map(|variant| format!("{}-{}", team.key, variant.number))
        .collect();
    toast::success(laravel::lang::get!(
        ":count variants created: :names.",
        count = made.len(),
        names = names.join(", ")
    ))?;
    Ok(Redirect::back())
}

#[laravel::input]
#[validate(authenticated)]
struct DecisionForm {
    #[validate(required, max_length(2))]
    winner: String,
    #[validate(required, max_length(10000))]
    rationale: String,
}

pub async fn choose_variant(
    ws: CurrentWorkspace,
    Params(identifier): Params<String>,
    request: Request,
) -> laravel::Result<Redirect> {
    ws.require_editor(GUESTS_DECIDE_NOTHING)?;
    let (_, intent) = identifier::resolve(&ws, &identifier).await??;
    let form: DecisionForm = request.validate().await?;
    let letter = form.winner.to_uppercase();
    let winner = variants::of(&ws, &intent)
        .await?
        .into_iter()
        .find(|variant| variant.variant_label.as_ref() == Some(&letter))
        .ok_or_else(|| laravel::abort(404))?;
    pending(variants::decide(&ws, &intent, &winner, &form.rationale).await)?;
    toast::success(laravel::lang::get!(
        "Decided: variant :letter. It is on record with its reason.",
        letter = letter
    ))?;
    Ok(Redirect::back())
}

#[laravel::input]
#[validate(authenticated)]
struct IdeaForm {
    #[validate(required, one_of(["tarea", "historia", "descartar"]))]
    decision: String,
    #[validate(max_length(2000))]
    reason: Option<String>,
}

pub async fn decide_idea(
    ws: CurrentWorkspace,
    user: Authenticated<User>,
    Params(identifier): Params<String>,
    request: Request,
) -> laravel::Result<Redirect> {
    ws.require_editor(GUESTS_DECIDE_NOTHING)?;
    let (team, issue) = identifier::resolve(&ws, &identifier).await??;
    let form: IdeaForm = request.validate().await?;
    let kind = Kind::parse(&form.decision);
    let done = match kind {
        Some(kind) => ideas::accept(&ws, &issue, &user, kind).await?,
        None => ideas::discard(&ws, &issue, &user, form.reason.as_deref()).await?,
    };
    if !done {
        return Err(laravel::abort(404));
    }
    toast::success(ideas::outcome(kind, &format!("{}-{}", team.key, issue.number)))?;
    Ok(Redirect::back())
}

#[laravel::input]
#[validate(authenticated)]
struct AnswerForm {
    #[validate(required, max_length(10000))]
    answer: String,
}

pub async fn answer_question(
    ws: CurrentWorkspace,
    Params(question): Params<String>,
    request: Request,
) -> laravel::Result<Redirect> {
    ws.require_editor(GUESTS_DECIDE_NOTHING)?;
    let not_found = || laravel::abort(404);
    let id = route_id_or_404(&question)?.ok_or_else(not_found)?;
    let question = ws
        .query::<IssueQuestion>()
        .filter(IssueQuestion::id.eq(id))
        .first()
        .await?
        .ok_or_else(not_found)?;
    let issue = ws
        .query::<Issue>()
        .filter(Issue::id.eq(question.issue_id))
        .first_or_fail()
        .await?;
    let form: AnswerForm = request.validate().await?;
    toast::success(if questions::answer(&ws, &issue, &question, &form.answer).await? {
        laravel::lang::get!("All answered: the answers go to the task.")
    } else {
        laravel::lang::get!("Answered.")
    })?;
    Ok(Redirect::back())
}

#[laravel::input]
#[validate(authenticated)]
struct VerdictForm {
    #[validate(required, one_of(["approved", "changes"]))]
    verdict: String,
    #[validate(max_length(5000))]
    note: Option<String>,
}

/// What the client's contact thinks of a delivery the team shared with them.
pub async fn client_verdict(
    portal: ClientPortal,
    Params((identifier, delivery)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Redirect> {
    let not_found = || laravel::abort(404);
    let issue = portal.issue(&identifier).await?.ok_or_else(not_found)?;
    let id = route_id_or_404(&delivery)?.ok_or_else(not_found)?;
    let form: VerdictForm = request.validate().await?;
    let note = form
        .note
        .map(|note| note.trim().to_owned())
        .filter(|note| !note.is_empty());
    let approved = form.verdict == "approved";
    if !approved && note.is_none() {
        invalid!(note => laravel::lang::get!("Tell us what to change."));
    }
    if !portal.judge(&issue, id, &form.verdict, note.as_deref()).await? {
        return Err(not_found());
    }
    toast::success(laravel::lang::get!("Thank you, we have passed it on to the team."))?;
    Ok(Redirect::back())
}

async fn to_review(ws: &CurrentWorkspace, id: &str) -> laravel::Result<Delivery> {
    ws.require_editor(GUESTS_DO_NOT_REVIEW)?;
    delivery_by_id(ws, id).await
}

async fn delivery_by_id(ws: &CurrentWorkspace, id: &str) -> laravel::Result<Delivery> {
    let not_found = || laravel::abort(404);
    let id = route_id_or_404(id)?.ok_or_else(not_found)?;
    ws.query::<Delivery>()
        .filter(Delivery::id.eq(id))
        .first()
        .await?
        .ok_or_else(not_found)
}
