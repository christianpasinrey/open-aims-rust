//! Offers in the client's portal, from HaTRuM's fork (`PortalOfferTest`).

mod support;

use app::models::User;
use app::modules::offers::mails::PackageDecidedMail;
use app::modules::offers::models::{ACCEPTED, Offer, OfferPackage, PENDING, REJECTED, SENT};
use app::modules::offers::notify::PackageDecided;
use laravel::event;
use laravel::mail;
use laravel::model::update;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use support::join;
use support::offers_world::{OffersWorld, offer_for, offers_world, package};

const URL: &str = "/portal/ofertas/2026-001";

fn props(response: &TestResponse) -> Value {
    serde_json::to_value(&response.assert_inertia().page().props).unwrap()
}

/// The offer as the client gets it: sent through the team's page, so each package is frozen.
async fn sent(app: &Application) -> laravel::Result<OffersWorld> {
    let o = offers_world(app).await?;
    let _mail = mail::fake();
    app.post(format!("/offers/{}/send", o.offer.id))
        .acting_as(&o.w.a.user)
        .await
        .assert_redirect();
    let offer = Offer::find(o.offer.id).await?.unwrap();
    assert_eq!(offer.status, SENT);
    Ok(o)
}

async fn decide(app: &Application, by: &User, package: &OfferPackage, what: &str) -> TestResponse {
    app.post(format!("{URL}/paquetes/{}/{what}", package.id))
        .acting_as(by)
        .await
}

async fn status(package: &OfferPackage) -> laravel::Result<String> {
    Ok(OfferPackage::find(package.id).await?.unwrap().status)
}

#[laravel::test]
async fn lists_only_offers_sent_to_the_client(app: Application) -> laravel::Result<()> {
    let o = sent(&app).await?;
    offer_for(&o.w, &o.w.client, "2026-002").await?;
    let other = offer_for(&o.w, &o.w.other_client, "2026-003").await?;
    update!(Offer::query().filter(Offer::id.eq(other.id)) { status: SENT }).await?;

    let page = props(&app.get("/portal/ofertas").acting_as(&o.w.contact).await);
    assert_eq!(page["offers"].as_array().unwrap().len(), 1);
    assert_eq!(page["offers"][0]["number"], "2026-001");
    assert_eq!(page["offers"][0]["pending"], 2);
    assert_eq!(page["offers"][0]["total_cents"], 170_000);
    for hidden in ["2026-002", "2026-003"] {
        app.get(format!("/portal/ofertas/{hidden}"))
            .acting_as(&o.w.contact)
            .await
            .assert_not_found();
    }
    Ok(())
}

#[laravel::test]
async fn shows_the_packages_as_they_were_sent(app: Application) -> laravel::Result<()> {
    let o = sent(&app).await?;
    update!(OfferPackage::query().filter(OfferPackage::id.eq(o.bookings.id)) { price_cents: 1_u64 }).await?;

    let page = props(&app.get(URL).acting_as(&o.w.contact).await);
    let packages = &page["offer"]["packages"];
    assert_eq!(page["offer"]["vat_rate"], 21);
    assert_eq!(packages.as_array().unwrap().len(), 2);
    assert_eq!(packages[1]["title"], "Citas online");
    assert_eq!(packages[1]["price_cents"], 120_000);
    assert_eq!(packages[1]["lead_time_days"], 10);
    assert_eq!(packages[1]["stories"][0]["title"], "Reservas online");
    assert_eq!(packages[1]["stories"][0]["tasks"][0]["title"], "Formulario de cita");
    assert_eq!(packages[0]["tasks"][0]["title"], o.loose().title);
    assert_eq!(packages[1]["requires"][0]["title"], "Exportaciones");
    assert_eq!(packages[1]["requires"][0]["status"], "pending");
    Ok(())
}

#[laravel::test]
async fn accepts_and_rejects_packages_and_tells_the_team(app: Application) -> laravel::Result<()> {
    let o = sent(&app).await?;
    let author = User::factory().create().await?;
    join(&o.w.a.workspace, &author, "member").await?;
    update!(Offer::query().filter(Offer::id.eq(o.offer.id)) { created_by_user_id: author.id }).await?;
    let mail = mail::fake();

    decide(&app, &o.w.contact, &o.exports, "aceptar")
        .await
        .assert_redirect();
    decide(&app, &o.w.contact, &o.bookings, "rechazar")
        .await
        .assert_redirect();

    let accepted = OfferPackage::find(o.exports.id).await?.unwrap();
    assert_eq!(accepted.status, ACCEPTED);
    assert_eq!(accepted.decided_by_user_id, Some(o.w.contact.id));
    assert!(accepted.decided_at.is_some());
    assert_eq!(status(&o.bookings).await?, REJECTED);

    let told = mail.queued::<PackageDecidedMail>();
    assert_eq!(told.len(), 2);
    assert!(told.iter().all(|sent| sent.to()[0].email() == author.email));
    Ok(())
}

#[laravel::test]
async fn a_package_can_be_accepted_before_the_one_it_needs_with_a_warning(app: Application) -> laravel::Result<()> {
    let o = sent(&app).await?;
    let _mail = mail::fake();
    let page = app
        .post(format!("{URL}/paquetes/{}/aceptar", o.bookings.id))
        .acting_as(&o.w.contact)
        .await;
    page.assert_redirect();
    let next = app.get(URL).with_cookies_from(&page).acting_as(&o.w.contact).await;
    let toast = next.assert_inertia().page().flash["toast"].clone();
    assert_eq!(toast["type"], "warning");
    assert!(toast["message"].as_str().unwrap().contains("Exportaciones"), "{toast}");
    assert_eq!(status(&o.bookings).await?, ACCEPTED);
    Ok(())
}

#[laravel::test]
async fn a_decision_is_taken_once(app: Application) -> laravel::Result<()> {
    let o = sent(&app).await?;
    let events = event::fake();
    decide(&app, &o.w.contact, &o.exports, "aceptar")
        .await
        .assert_redirect();
    decide(&app, &o.w.contact, &o.exports, "rechazar")
        .await
        .assert_status(409);
    assert_eq!(status(&o.exports).await?, ACCEPTED);
    events.assert_dispatched_times::<PackageDecided>(1);
    Ok(())
}

#[laravel::test]
async fn an_expired_offer_takes_no_decision(app: Application) -> laravel::Result<()> {
    let o = sent(&app).await?;
    let yesterday = laravel::now().date().checked_sub(1.days())?;
    update!(Offer::query().filter(Offer::id.eq(o.offer.id)) { valid_until: yesterday }).await?;
    decide(&app, &o.w.contact, &o.exports, "aceptar")
        .await
        .assert_status(409);
    assert_eq!(status(&o.exports).await?, PENDING);
    Ok(())
}

#[laravel::test]
async fn leak_nobody_decides_on_another_clients_package(app: Application) -> laravel::Result<()> {
    let o = sent(&app).await?;
    let other = offer_for(&o.w, &o.w.other_client, "2026-004").await?;
    update!(Offer::query().filter(Offer::id.eq(other.id)) { status: SENT }).await?;
    let theirs = package(&other, "De Ana", 100, 1).await?;

    decide(&app, &o.w.contact, &theirs, "aceptar").await.assert_not_found();
    app.post(format!("/portal/ofertas/2026-004/paquetes/{}/aceptar", theirs.id))
        .acting_as(&o.w.contact)
        .await
        .assert_not_found();
    assert_eq!(status(&theirs).await?, PENDING);
    Ok(())
}

/// The team can look at the portal, never decide in it.
#[laravel::test]
async fn a_preview_decides_nothing(app: Application) -> laravel::Result<()> {
    let o = sent(&app).await?;
    let session = json!({ "portal_preview_client_id": o.w.client.id });
    app.get(URL)
        .acting_as(&o.w.a.user)
        .with_session(session.clone())
        .await
        .assert_ok();
    app.post(format!("{URL}/paquetes/{}/aceptar", o.exports.id))
        .acting_as(&o.w.a.user)
        .with_session(session)
        .await
        .assert_redirect();
    assert_eq!(status(&o.exports).await?, PENDING);
    Ok(())
}
