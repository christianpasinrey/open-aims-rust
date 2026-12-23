//! Linking a branch or a pull request to an issue or a project by hand: PHP's
//! `GithubLinkController`, `POST /github-links` and `DELETE /github-links/{id}`. Any member may
//! link and unlink, as in PHP.
//!
//! Where this differs from PHP on purpose (D102): a link this workspace cannot judge (another
//! workspace's, one whose two ends disagree, one whose `linkable_type` is no class) is left alone
//! and answered like an id that does not exist. PHP answers `404` for another workspace's link,
//! which tells it exists, and deletes a link of an unknown `linkable_type` whoever asks.

use laravel::db;
use laravel::model::Fill;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::models::{
    GithubBranch, GithubLink, GithubPullRequest, LINKABLE_ISSUE, LINKABLE_PROJECT, SOURCE_BRANCH, SOURCE_PULL_REQUEST,
};
use crate::core::workspace::CurrentWorkspace;
use crate::http::route_id::route_id_or_404;
use crate::modules::issues::activity as issue_activity;
use crate::modules::issues::models::Issue;
use crate::modules::projects::activity as project_activity;
use crate::modules::projects::models::Project;

#[laravel::input]
#[validate(authenticated)]
struct NewLinkForm {
    #[validate(
        required,
        one_of(["branch", "pull_request"]).message("The selected source type is invalid."),
        invalid = "The selected source type is invalid."
    )]
    source_type: String,
    #[validate(required, min_value(1), invalid = "The source id field must be an integer.")]
    source_id: i64,
    #[validate(
        required,
        one_of(["issue", "project"]).message("The selected linkable type is invalid."),
        invalid = "The selected linkable type is invalid."
    )]
    linkable_type: String,
    #[validate(required, min_value(1), invalid = "The linkable id field must be an integer.")]
    linkable_id: i64,
}

#[derive(Fill)]
#[fills(GithubLink)]
struct NewLink {
    source_type: String,
    source_id: u64,
    linkable_type: String,
    linkable_id: u64,
    linked_by_user_id: Option<u64>,
    auto: bool,
}

enum Linkable {
    Issue(u64),
    Project(Box<Project>),
}

impl Linkable {
    fn class(&self) -> &'static str {
        match self {
            Self::Issue(_) => LINKABLE_ISSUE,
            Self::Project(_) => LINKABLE_PROJECT,
        }
    }

    fn id(&self) -> u64 {
        match self {
            Self::Issue(id) => *id,
            Self::Project(project) => project.id,
        }
    }
}

/// The live issue or project of this workspace, locked: two requests for the same link wait here.
async fn locked_linkable(ws: &CurrentWorkspace, kind: &str, id: u64) -> laravel::Result<Option<Linkable>> {
    Ok(if kind == "issue" {
        match ws.query::<Issue>().filter(Issue::id.eq(id)).first().await? {
            Some(issue) => Some(Linkable::Issue(ws.lock(&issue).await?.id)),
            None => None,
        }
    } else {
        match ws.query::<Project>().filter(Project::id.eq(id)).first().await? {
            Some(project) => Some(Linkable::Project(Box::new(ws.lock(&project).await?))),
            None => None,
        }
    })
}

/// The activity payload of the source, or `None` when this workspace has no such live source.
async fn source_payload(ws: &CurrentWorkspace, kind: &str, id: u64) -> laravel::Result<Option<Value>> {
    if kind == SOURCE_BRANCH {
        let branch = ws
            .query::<GithubBranch>()
            .filter(GithubBranch::id.eq(id))
            .first()
            .await?;
        return Ok(branch.map(|branch| json!({ "branch_name": branch.name })));
    }
    let pull = ws
        .query::<GithubPullRequest>()
        .filter(GithubPullRequest::id.eq(id))
        .first()
        .await?;
    Ok(pull.map(|pull| {
        json!({
            "pr_number": pull.number,
            "pr_title": pull.title,
            "pr_url": pull.html_url,
            "branch_name": pull.head_branch_name,
        })
    }))
}

/// `POST /github-links`: the link, unless it is there, and one line in the history when it is new.
pub async fn store(ws: CurrentWorkspace, request: Request) -> laravel::Result<Redirect> {
    let form: NewLinkForm = request.validate().await?;
    let (source_id, linkable_id) = (form.source_id.unsigned_abs(), form.linkable_id.unsigned_abs());
    let source_type = if form.source_type == SOURCE_BRANCH {
        SOURCE_BRANCH
    } else {
        SOURCE_PULL_REQUEST
    };

    db::transaction(async |_| {
        let Some(linkable) = locked_linkable(&ws, &form.linkable_type, linkable_id).await? else {
            return Err(laravel::abort_with(
                404,
                laravel::lang::get!("Target not found in this workspace."),
            ));
        };
        let Some(payload) = source_payload(&ws, source_type, source_id).await? else {
            return Err(laravel::abort_with(
                404,
                laravel::lang::get!("GitHub source not found in this workspace."),
            ));
        };
        let there = ws
            .query::<GithubLink>()
            .filter(
                GithubLink::source_type.eq(source_type)
                    & GithubLink::source_id.eq(source_id)
                    & GithubLink::linkable_type.eq(linkable.class())
                    & GithubLink::linkable_id.eq(linkable.id()),
            )
            .exists()
            .await?;
        if there {
            return Ok(());
        }
        ws.create(NewLink {
            source_type: source_type.to_owned(),
            source_id,
            linkable_type: linkable.class().to_owned(),
            linkable_id: linkable.id(),
            linked_by_user_id: Some(ws.user_id()),
            auto: false,
        })
        .await?;
        let kind = if source_type == SOURCE_PULL_REQUEST {
            "pull_request_linked"
        } else {
            "branch_linked"
        };
        match &linkable {
            Linkable::Issue(issue_id) => issue_activity::by(&ws, *issue_id, ws.user_id(), kind, payload).await,
            Linkable::Project(project) => project_activity::log(&ws, project, Some(ws.user_id()), kind, Some(payload))
                .await
                .map(|_| ()),
        }
    })
    .await?;
    Ok(Redirect::back())
}

/// `DELETE /github-links/{id}`: an id that names no link of this workspace is not an error.
pub async fn destroy(ws: CurrentWorkspace, Params(id): Params<String>) -> laravel::Result<Redirect> {
    let Some(id) = route_id_or_404(&id)? else {
        return Ok(Redirect::back());
    };
    db::transaction(async |_| {
        // With the trashed: a link survives its branch being deleted on GitHub and must still go.
        let Some(link) = ws
            .query_with_trashed::<GithubLink>()
            .filter(GithubLink::id.eq(id))
            .first()
            .await?
        else {
            return Ok(());
        };
        let live = if link.linkable_type == LINKABLE_ISSUE {
            ws.query::<Issue>()
                .filter(Issue::id.eq(link.linkable_id))
                .exists()
                .await?
        } else {
            ws.query::<Project>()
                .filter(Project::id.eq(link.linkable_id))
                .exists()
                .await?
        };
        if !live {
            return Err(laravel::abort_with(
                404,
                laravel::lang::get!("Link target not in this workspace."),
            ));
        }
        ws.force_delete(&link).await
    })
    .await?;
    Ok(Redirect::back())
}

pub fn routes(route: &mut Router) {
    route.post("/github-links", store);
    route.delete("/github-links/{id}", destroy);
}
