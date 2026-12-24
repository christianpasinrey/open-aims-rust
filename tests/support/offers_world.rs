//! The fork's `makeOfferFixture`: a draft of the client with two packages, the second one needing the
//! first.

use app::modules::clients::models::Client;
use app::modules::issues::models::Issue;
use app::modules::offers::models::{Offer, OfferPackage, OfferPackageDependency, OfferPackageIssue};
use app::modules::projects::models::Project;
use laravel::model::create;
use laravel::testing::prelude::*;

use super::clients_world::{ClientsWorld, clients_world};

pub const TODO: usize = 2;
pub const IN_PROGRESS: usize = 3;
pub const DONE: usize = 4;
pub const CANCELED: usize = 5;

pub struct OffersWorld {
    pub w: ClientsWorld,
    pub offer: Offer,
    /// "Exportaciones", 500 €: the loose task AAA-100.
    pub exports: OfferPackage,
    /// "Citas online", 1.200 €: the task AAA-201 of the story AAA-200. Needs `exports`.
    pub bookings: OfferPackage,
    pub story: Issue,
    /// Already started.
    pub task: Issue,
    /// AAA-301, in the project with no client.
    pub internal: Issue,
}

impl OffersWorld {
    pub fn loose(&self) -> &Issue {
        &self.w.issue
    }

    pub async fn issue(
        &self,
        number: u64,
        title: &str,
        project: &Project,
        parent: Option<&Issue>,
    ) -> laravel::Result<Issue> {
        issue(&self.w, number, title, project, parent, TODO).await
    }
}

pub async fn offers_world(app: &Application) -> laravel::Result<OffersWorld> {
    let w = clients_world(app).await?;
    let story = issue(&w, 200, "Reservas online", &w.project, None, TODO).await?;
    let task = issue(&w, 201, "Formulario de cita", &w.project, Some(&story), IN_PROGRESS).await?;
    let internal = issue(&w, 301, "Refactor interno", &w.internal_project, None, TODO).await?;
    let offer = offer_for(&w, &w.client, "2026-001").await?;
    let exports = package(&offer, "Exportaciones", 50_000, 1).await?;
    let bookings = package(&offer, "Citas online", 120_000, 2).await?;
    put_in(&exports, &w.issue).await?;
    put_in(&bookings, &task).await?;
    needs(&bookings, &exports).await?;
    Ok(OffersWorld {
        w,
        offer,
        exports,
        bookings,
        story,
        task,
        internal,
    })
}

async fn issue(
    w: &ClientsWorld,
    number: u64,
    title: &str,
    project: &Project,
    parent: Option<&Issue>,
    state: usize,
) -> laravel::Result<Issue> {
    Issue::factory()
        .in_team(&w.a.team, &w.a.states[state], &w.a.user)
        .create()
        .number(number)
        .title(title)
        .project_id(project.id)
        .parent_issue_id(parent.map(|parent| parent.id))
        .await
}

pub async fn offer_for(w: &ClientsWorld, client: &Client, number: &str) -> laravel::Result<Offer> {
    create!(Offer {
        workspace_id: w.a.workspace.id,
        client_id: client.id,
        number: number,
        title: "Fase 1",
    })
    .await
}

pub async fn package(offer: &Offer, title: &str, price_cents: u64, position: u32) -> laravel::Result<OfferPackage> {
    create!(OfferPackage {
        offer_id: offer.id,
        title: title,
        price_cents: price_cents,
        lead_time_days: 10_u16,
        position: position,
    })
    .await
}

pub async fn put_in(package: &OfferPackage, issue: &Issue) -> laravel::Result<OfferPackageIssue> {
    create!(OfferPackageIssue {
        offer_package_id: package.id,
        issue_id: issue.id,
    })
    .await
}

pub async fn needs(package: &OfferPackage, other: &OfferPackage) -> laravel::Result<OfferPackageDependency> {
    create!(OfferPackageDependency {
        offer_package_id: package.id,
        depends_on_package_id: other.id,
    })
    .await
}
