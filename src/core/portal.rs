//! The door of a client's contact: what of the workspace their client may see, and the only things a
//! contact may write. The contact is no member, so [`CurrentWorkspace`] never opens for them; every
//! read here starts from an [`EventScope`] of the client's own row (its workspace, no trashed rows)
//! and is narrowed to the client. The portal's handlers get nothing else.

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
use crate::models::php_date::iso8601;
use crate::modules::clients::models::{Client, ClientInvitation};
use crate::modules::issues::identifier;
use crate::modules::issues::models::{Comment, FOR_CLIENT, Issue};
use crate::modules::issues::work::{Work, ideas_not_taken};
use crate::modules::media::models::{DELIVERY_MEDIA, Media};
use crate::modules::offers::contents::OfferWork;
use crate::modules::offers::deck::{render, store};
use crate::modules::offers::models::{Offer, OfferPackage, PENDING, SENT};
use crate::modules::offers::notify::PackageDecided;
use crate::modules::projects::models::Project;
use crate::modules::review::evidence::media_of;
use crate::modules::review::models::{Delivery, SUPERSEDED};
use crate::modules::support::models::{SupportTicket, SupportTicketFile};
use crate::modules::teams::models::Team;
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
    pub async fn work(&self, project: Option<&Project>) -> laravel::Result<Work> {
        let mut projects = self.projects();
        if let Some(project) = project {
            projects = projects.filter(Project::id.eq(project.id));
        }
        Work::of_projects(&self.scope.reads(), projects.pluck(Project::id).await?).await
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
            .filter(Issue::variant_label.is_null() & Issue::id.is_not_in(ideas_not_taken(&self.scope.reads()).await?))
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

    /// The deliveries of `issue` the team shows the client, newest first.
    pub async fn deliveries(&self, issue: &Issue) -> laravel::Result<Vec<Value>> {
        let rows = self.shared(issue).order_by(Delivery::id.desc()).get().await?;
        let media = media_of(&self.scope.reads(), rows.iter().map(|row| row.id).collect()).await?;
        Ok(rows
            .iter()
            .map(|row| {
                json!({
                    "id": row.id,
                    "summary": row.summary,
                    "preview_url": row.preview_url,
                    "submitted_at": row.created_at.as_ref().map(iso8601),
                    "media": media.get(&row.id).map_or(&[][..], Vec::as_slice),
                    "client_verdict": row.client_verdict,
                    "client_note": row.client_note,
                })
            })
            .collect())
    }

    fn shared(&self, issue: &Issue) -> ReadQuery<Delivery> {
        self.scope.query::<Delivery>().filter(
            Delivery::issue_id.eq(issue.id) & Delivery::shared_with_client.eq(true) & Delivery::status.ne(SUPERSEDED),
        )
    }

    /// What the contact thinks of a delivery the client sees: kept on it, and told to the team as a
    /// comment. `false` when the client sees no such delivery.
    pub async fn judge(&self, issue: &Issue, id: u64, verdict: &str, note: Option<&str>) -> laravel::Result<bool> {
        if !self.shared(issue).filter(Delivery::id.eq(id)).exists().await? {
            return Ok(false);
        }
        let said = if verdict == "approved" {
            laravel::lang::get!("👍 It looks good to me.")
        } else {
            laravel::lang::get!("✏️ I would like changes.")
        };
        let body = match note {
            Some(note) => format!("{said}\n\n{note}"),
            None => said,
        };
        db::transaction(async |_| {
            // First, for it refuses whoever may not write here.
            self.comment(issue, &body).await?;
            update!(Delivery::query().filter(Delivery::id.eq(id)) {
                client_verdict: verdict,
                client_note: note,
                client_verdict_at: laravel::now(),
            })
            .await?;
            Ok(true)
        })
        .await
    }

    /// The offers sent to the client.
    pub fn offers(&self) -> ReadQuery<Offer> {
        self.scope
            .query::<Offer>()
            .filter(Offer::client_id.eq(self.client.id) & Offer::status.eq(SENT))
    }

    /// The packages of one of those offers, in its order.
    pub async fn packages(&self, offer: &Offer) -> laravel::Result<Vec<OfferPackage>> {
        self.scope
            .query::<OfferPackage>()
            .filter(OfferPackage::offer_id.is_in(self.offers().filter(Offer::id.eq(offer.id)).pluck(Offer::id).await?))
            .order_by(OfferPackage::position)
            .order_by(OfferPackage::id)
            .get()
            .await
    }

    /// Those of `ids` that are in an offer sent to the client.
    pub async fn packages_by_id(&self, ids: Vec<u64>) -> laravel::Result<Vec<OfferPackage>> {
        self.scope
            .query::<OfferPackage>()
            .filter(OfferPackage::id.is_in(ids))
            .filter(OfferPackage::offer_id.is_in(self.offers().pluck(Offer::id).await?))
            .order_by(OfferPackage::id)
            .get()
            .await
    }

    /// The work in `packages`, to tell how it goes.
    pub async fn offer_work(&self, offer: &Offer, packages: &[OfferPackage]) -> laravel::Result<OfferWork> {
        OfferWork::load(&self.scope.reads(), offer, packages).await
    }

    /// Whether the team shows the client a presentation of the offer.
    pub async fn has_deck(&self, offer: &Offer) -> laravel::Result<bool> {
        Ok(store::shared(&self.scope.reads(), offer).await?.is_some())
    }

    /// The version of the presentation the team chose to show.
    pub async fn deck_page(&self, offer: &Offer) -> laravel::Result<Response> {
        let reads = self.scope.reads();
        let deck = store::shared(&reads, offer).await?.ok_or_else(|| laravel::abort(404))?;
        render::page(&reads, offer, &deck).await
    }

    /// The contact accepts or rejects a package, once.
    pub async fn decide(&self, offer: &Offer, package_id: u64, status: &str) -> laravel::Result<PackageAnswer> {
        let Some(contact) = self.contact.as_ref().filter(|_| !self.previewing) else {
            return Err(laravel::abort(403));
        };
        if !offer.is_open() {
            return Ok(PackageAnswer::Closed);
        }
        if !self
            .packages(offer)
            .await?
            .iter()
            .any(|package| package.id == package_id)
        {
            return Ok(PackageAnswer::NoPackage);
        }
        // The condition on `status` is what makes the first decision the only one.
        let taken = update!(OfferPackage::query().filter(
            OfferPackage::id.eq(package_id) & OfferPackage::status.eq(PENDING)
        ) {
            status: status,
            decided_at: laravel::now(),
            decided_by_user_id: contact.id,
        })
        .await?;
        if taken == 0 {
            return Ok(PackageAnswer::Already);
        }
        let package = self
            .packages_by_id(vec![package_id])
            .await?
            .pop()
            .ok_or_else(|| laravel::abort(404))?;
        PackageDecided {
            package: package.clone(),
        }
        .dispatch()
        .await?;
        Ok(PackageAnswer::Taken(Box::new(package)))
    }

    async fn owns(&self, issue: &Issue) -> laravel::Result<bool> {
        match issue.project_id {
            Some(project_id) => self.projects().filter(Project::id.eq(project_id)).exists().await,
            None => Ok(false),
        }
    }
}

/// What came of [`ClientPortal::decide`].
pub enum PackageAnswer {
    Taken(Box<OfferPackage>),
    NoPackage,
    /// The offer is past its last day.
    Closed,
    Already,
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

/// A screenshot of a support ticket, for a member of its workspace or a contact of the client whose
/// project it came to.
pub async fn support_file(user: &User, id: u64) -> laravel::Result<Option<SupportTicketFile>> {
    let Some(scope) = EventScope::for_key::<SupportTicketFile>(id).await? else {
        return Ok(None);
    };
    let file = scope
        .query::<SupportTicketFile>()
        .filter(SupportTicketFile::id.eq(id))
        .first()
        .await?;
    let Some(file) = file else {
        return Ok(None);
    };
    let allowed = match ClientPortal::of(user).await? {
        Some(portal) => {
            let issue_ids = scope
                .query::<SupportTicket>()
                .filter(SupportTicket::id.eq(file.support_ticket_id))
                .pluck(SupportTicket::issue_id)
                .await?;
            let issue = scope
                .query::<Issue>()
                .filter(Issue::id.is_in(issue_ids))
                .first()
                .await?;
            match issue {
                Some(issue) => portal.owns(&issue).await?,
                None => false,
            }
        }
        None => is_member(user, &scope).await?,
    };
    Ok(allowed.then_some(file))
}

/// A file of a delivery, for a member of its workspace or, once the team shared the delivery, a
/// contact of its project's client.
pub async fn delivery_file(user: &User, delivery_id: u64, media_id: u64) -> laravel::Result<Option<Media>> {
    let Some(scope) = EventScope::for_key::<Delivery>(delivery_id).await? else {
        return Ok(None);
    };
    let allowed = match ClientPortal::of(user).await? {
        Some(portal) => {
            let issue_ids = scope
                .query::<Delivery>()
                .filter(Delivery::id.eq(delivery_id) & Delivery::shared_with_client.eq(true))
                .pluck(Delivery::issue_id)
                .await?;
            let issue = scope
                .query::<Issue>()
                .filter(Issue::id.is_in(issue_ids))
                .first()
                .await?;
            match issue {
                Some(issue) => portal.owns(&issue).await?,
                None => false,
            }
        }
        None => is_member(user, &scope).await?,
    };
    if !allowed {
        return Ok(None);
    }
    scope
        .query::<Media>()
        .filter(Media::id.eq(media_id) & Media::model_type.eq(DELIVERY_MEDIA) & Media::model_id.eq(delivery_id))
        .first()
        .await
}

/// A delivery and its workspace, for a member of it who holds a token and names no workspace.
pub async fn delivery_of_member(user: &User, id: u64) -> laravel::Result<Option<(CurrentWorkspace, Delivery)>> {
    if user.client_id.is_some() || user.disabled_at.is_some() {
        return Ok(None);
    }
    let Some(scope) = EventScope::for_key::<Delivery>(id).await? else {
        return Ok(None);
    };
    let Some(ws) = CurrentWorkspace::for_member(scope.workspace().clone(), user.id).await? else {
        return Ok(None);
    };
    let delivery = ws.query::<Delivery>().filter(Delivery::id.eq(id)).first().await?;
    Ok(delivery.map(|delivery| (ws, delivery)))
}

/// Whether the user is of the team of that workspace, not a client's contact.
async fn is_member(user: &User, scope: &EventScope) -> laravel::Result<bool> {
    Ok(user.client_id.is_none()
        && CurrentWorkspace::for_member(scope.workspace().clone(), user.id)
            .await?
            .is_some())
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
