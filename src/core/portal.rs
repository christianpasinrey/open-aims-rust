//! The door of a client's contact: what of the workspace their client may see, and the only things a
//! contact may write. The contact is no member, so [`CurrentWorkspace`] never opens for them; every
//! read here starts from an [`EventScope`] of the client's own row (its workspace, no trashed rows)
//! and is narrowed to the client. The portal's handlers get nothing else.

use std::collections::HashMap;
use std::sync::Arc;

use laravel::auth::Auth;
use laravel::axum::extract::FromRequestParts;
use laravel::axum::http::request::Parts;
use laravel::db;
use laravel::http::{Next, middleware};
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::core::workspace::{CurrentWorkspace, EventScope, ReadQuery};
use crate::http::toast;
use crate::models::User;
use crate::modules::clients::models::{Client, ClientInvitation};
use crate::modules::issues::identifier;
use crate::modules::issues::models::{Comment, FOR_CLIENT, Issue};
use crate::modules::issues::tree::STORY_LABEL;
use crate::modules::projects::models::Project;
use crate::modules::teams::models::{IssueLabel, Label, Team, WorkflowState};
use crate::oauth::tokens;

/// The client a member of the team is looking at the portal as.
pub const PREVIEW_KEY: &str = "portal_preview_client_id";

#[derive(Clone)]
pub struct ClientPortal {
    scope: Arc<EventScope>,
    client: Client,
    /// Whose portal it is. In a preview, the client's first contact, if there is one.
    contact: Option<User>,
    previewing: bool,
}

impl ClientPortal {
    async fn open(client_id: u64, contact: Option<User>, previewing: bool) -> laravel::Result<Option<Self>> {
        let Some(scope) = EventScope::for_key::<Client>(client_id).await? else {
            return Ok(None);
        };
        let client = scope
            .query::<Client>()
            .filter(Client::id.eq(client_id) & Client::archived_at.is_null())
            .first()
            .await?;
        Ok(client.map(|client| Self {
            scope: Arc::new(scope),
            client,
            contact,
            previewing,
        }))
    }

    /// The portal of the client `user` is a contact of, unless it is archived.
    async fn of(user: &User) -> laravel::Result<Option<Self>> {
        match user.client_id {
            Some(client_id) if user.disabled_at.is_none() => Self::open(client_id, Some(user.clone()), false).await,
            _ => Ok(None),
        }
    }

    /// The portal of a client of `ws` as its first contact sees it, to look only.
    async fn seen_by_the_team(ws: &CurrentWorkspace, client_id: u64) -> laravel::Result<Option<Self>> {
        if !ws.is_editor() || !ws.query::<Client>().filter(Client::id.eq(client_id)).exists().await? {
            return Ok(None);
        }
        let contact = User::query()
            .filter(User::client_id.eq(client_id) & User::disabled_at.is_null())
            .order_by(User::id)
            .first()
            .await?;
        Self::open(client_id, contact, true).await
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    pub fn is_viewer(&self, user_id: u64) -> bool {
        self.contact.as_ref().is_some_and(|contact| contact.id == user_id)
    }

    /// The `portal_preview` prop: who the team is looking as, `null` for a contact.
    pub fn preview(&self) -> Value {
        if !self.previewing {
            return Value::Null;
        }
        json!({
            "client_id": self.client.id,
            "client_name": self.client.display_name(),
            "contact_name": self.contact.as_ref().map(|contact| &contact.name),
        })
    }

    pub fn projects(&self) -> ReadQuery<Project> {
        self.scope
            .query::<Project>()
            .filter(Project::client_id.eq(self.client.id))
    }

    /// The work of the client's projects, or of one of them, in the team's order.
    pub async fn work(&self, project: Option<&Project>) -> laravel::Result<PortalWork> {
        let mut projects = self.projects();
        if let Some(project) = project {
            projects = projects.filter(Project::id.eq(project.id));
        }
        let issues = self
            .scope
            .query::<Issue>()
            .filter(Issue::project_id.is_in(projects.pluck(Project::id).await?) & Issue::archived_at.is_null())
            .order_by(Issue::sort_order)
            .order_by(Issue::number)
            .order_by(Issue::id)
            .get()
            .await?;
        let states = self.scope.query::<WorkflowState>().get().await?;
        let teams = self.scope.query::<Team>().get().await?;
        let story_labels = self
            .scope
            .query::<Label>()
            .filter(Label::name.eq(STORY_LABEL))
            .pluck(Label::id)
            .await?;
        let labelled_stories = self
            .scope
            .query::<IssueLabel>()
            .filter(IssueLabel::label_id.is_in(story_labels))
            .pluck(IssueLabel::issue_id)
            .await?;
        Ok(PortalWork {
            issues,
            states: states.into_iter().map(|state| (state.id, state)).collect(),
            team_keys: teams.into_iter().map(|team| (team.id, team.key)).collect(),
            labelled_stories,
        })
    }

    /// The issue `identifier` names among the client's; `None` for any other, as for one that does
    /// not exist.
    pub async fn issue(&self, identifier: &str) -> laravel::Result<Option<Issue>> {
        let Some((key, number)) = identifier::parse(identifier) else {
            return Ok(None);
        };
        let teams = self
            .scope
            .query::<Team>()
            .filter(Team::key.eq(key))
            .pluck(Team::id)
            .await?;
        self.scope
            .query::<Issue>()
            .filter(Issue::team_id.is_in(teams) & Issue::number.eq(number) & Issue::archived_at.is_null())
            .filter(Issue::project_id.is_in(self.projects().pluck(Project::id).await?))
            .first()
            .await
    }

    /// The comments of `issue` the client reads, oldest first; never the internal ones.
    pub async fn comments(&self, issue: &Issue) -> laravel::Result<Vec<Comment>> {
        self.scope
            .query::<Comment>()
            .filter(Comment::issue_id.eq(issue.id) & Comment::visibility.eq(FOR_CLIENT))
            .order_by(Comment::created_at)
            .order_by(Comment::id)
            .get()
            .await
    }

    /// The contact comments on one of the client's issues, for the client to read.
    pub async fn comment(&self, issue: &Issue, body: &str) -> laravel::Result<()> {
        let contact = self.contact.as_ref().filter(|_| !self.previewing);
        let (Some(contact), true) = (contact, self.owns(issue).await?) else {
            return Err(laravel::abort(403));
        };
        create!(Comment {
            issue_id: issue.id,
            user_id: contact.id,
            body: body,
            visibility: FOR_CLIENT,
        })
        .await?;
        Ok(())
    }

    async fn owns(&self, issue: &Issue) -> laravel::Result<bool> {
        match issue.project_id {
            Some(project_id) => self.projects().filter(Project::id.eq(project_id)).exists().await,
            None => Ok(false),
        }
    }
}

/// What [`ClientPortal::work`] reads.
pub struct PortalWork {
    pub issues: Vec<Issue>,
    pub states: HashMap<u64, WorkflowState>,
    pub team_keys: HashMap<u64, String>,
    pub labelled_stories: Vec<u64>,
}

/// Opens the portal: to a contact of an active client, and to a member who is looking at it as one
/// (`PREVIEW_KEY`), checked again on every request and only to read. Any other member goes back to
/// the app.
#[middleware]
pub async fn enter_portal(
    auth: Auth<User>,
    ws: Result<CurrentWorkspace, laravel::Error>,
    mut request: Request,
    next: Next,
) -> laravel::Result<Response> {
    let user = auth.user().await?.ok_or_else(|| laravel::abort(401))?;
    let portal = if user.client_id.is_some() {
        ClientPortal::of(&user).await?.ok_or_else(|| laravel::abort(403))?
    } else {
        let looking_at = request.session()?.get::<u64>(PREVIEW_KEY);
        let portal = match (looking_at, ws) {
            (Some(client_id), Ok(ws)) => ClientPortal::seen_by_the_team(&ws, client_id).await?,
            _ => None,
        };
        let Some(portal) = portal else {
            request.session()?.forget(PREVIEW_KEY);
            return Ok(Redirect::to("/issues").into_response());
        };
        if !request.method().is_safe() {
            toast::warning(laravel::lang::get!(
                "You are seeing the portal as the client: you cannot write or decide for them here."
            ))?;
            return Ok(Redirect::back().into_response());
        }
        portal
    };
    request.extensions_mut().insert(portal);

    Ok(next.run(request).await)
}

impl<S: Send + Sync> FromRequestParts<S> for ClientPortal {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> laravel::Result<Self> {
        parts
            .extensions
            .get::<Self>()
            .cloned()
            .ok_or_else(|| laravel::Error::msg("ClientPortal needs the `enter_portal` middleware on this route"))
    }
}

/// An invitation that still works, and the client it is to.
pub struct PendingInvitation {
    pub invitation: ClientInvitation,
    pub client: Client,
}

/// The unused, unexpired invitation `token` opens, unless its client is archived.
pub async fn pending_invitation(token: &str) -> laravel::Result<Option<PendingInvitation>> {
    let hash = tokens::hash(token);
    let Some(scope) = EventScope::for_unique(ClientInvitation::token_hash, hash.as_str()).await? else {
        return Ok(None);
    };
    let invitation = scope
        .query::<ClientInvitation>()
        .filter(ClientInvitation::token_hash.eq(hash) & ClientInvitation::accepted_at.is_null())
        .filter(ClientInvitation::expires_at.gt(laravel::now().timestamp()))
        .first()
        .await?;
    let Some(invitation) = invitation else {
        return Ok(None);
    };
    let client = scope
        .query::<Client>()
        .filter(Client::id.eq(invitation.client_id) & Client::archived_at.is_null())
        .first()
        .await?;
    Ok(client.map(|client| PendingInvitation { invitation, client }))
}

/// Makes the invited address a contact of the client, already verified: the link proved the mailbox.
/// `None` when the invitation was used meanwhile; a taken address fails on `users`' unique key.
pub async fn accept_invitation(
    pending: &PendingInvitation,
    name: &str,
    password: &laravel::hash::Password,
) -> laravel::Result<Option<User>> {
    db::transaction(async |_| {
        // Taking the invitation first is what lets a link be used only once.
        let taken = update!(ClientInvitation::query().filter(
            ClientInvitation::id.eq(pending.invitation.id) & ClientInvitation::accepted_at.is_null()
        ) {
            accepted_at: laravel::now(),
        })
        .await?;
        if taken == 0 {
            return Ok(None);
        }
        let user = create!(User {
            name: name,
            email: &pending.invitation.email,
            password: password,
            email_verified_at: laravel::now(),
            client_id: pending.client.id,
        })
        .await?;
        Ok(Some(user))
    })
    .await
}
