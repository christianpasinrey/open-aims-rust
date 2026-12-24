//! The presentation of an offer, from HaTRuM's fork (`OfferDeckTest`).

mod support;

use app::models::User;
use app::modules::offers::models::{Offer, OfferDeck, OfferImage, OfferPackage};
use app::modules::workspaces::models::WorkspaceMember;
use laravel::http::client::Attachment;
use laravel::model::update;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use laravel::{mail, storage};
use serde_json::{Value, json};
use support::offers_world::{OffersWorld, offer_for, offers_world};
use support::{join, mcp};

const PORTAL: &str = "/portal/ofertas/2026-001";

async fn save_with(app: &Application, o: &OffersWorld, slides: &[&str], more: Value) -> Value {
    let slides: Vec<Value> = slides
        .iter()
        .map(|html| json!({ "title": "Lámina", "html": html }))
        .collect();
    let mut arguments = json!({ "offer": "2026-001", "slides": slides });
    for (key, value) in more.as_object().unwrap() {
        arguments[key] = value.clone();
    }
    mcp::call_tool(app, &o.w.a.user, "offers-deck-save", arguments).await
}

async fn save(app: &Application, o: &OffersWorld, slides: &[&str]) -> Value {
    let result = save_with(app, o, slides, json!({})).await;
    assert_ne!(result["isError"], true, "{result}");
    mcp::payload(&result)
}

async fn latest(o: &OffersWorld) -> laravel::Result<OfferDeck> {
    OfferDeck::query()
        .filter(OfferDeck::offer_id.eq(o.offer.id))
        .order_by(OfferDeck::version.desc())
        .first_or_fail()
        .await
}

fn url(o: &OffersWorld, deck: &OfferDeck) -> String {
    format!("/offers/{}/presentation/{}", o.offer.id, deck.id)
}

async fn page(app: &Application, o: &OffersWorld) -> laravel::Result<TestResponse> {
    let url = url(o, &latest(o).await?);
    Ok(app.get(url).acting_as(&o.w.a.user).await)
}

async fn send(app: &Application, o: &OffersWorld) {
    let _mail = mail::fake();
    app.post(format!("/offers/{}/send", o.offer.id))
        .acting_as(&o.w.a.user)
        .await
        .assert_redirect();
}

async fn upload_url(app: &Application, o: &OffersWorld, by: &User) -> String {
    let result = mcp::call_tool(app, by, "offers-deck-get", json!({ "offer": o.offer.number })).await;
    let url = mcp::payload(&result)["upload"]["url"].as_str().unwrap().to_owned();
    url[url.find("/api/").unwrap()..].to_owned()
}

fn props(response: &TestResponse) -> Value {
    serde_json::to_value(&response.assert_inertia().page().props).unwrap()
}

#[laravel::test]
async fn saves_versions_and_fills_the_prices_from_the_offer(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let read = mcp::call_tool(&app, &o.w.a.user, "offers-deck-get", json!({ "offer": "2026-001" })).await;
    let read = mcp::payload(&read);
    assert!(read["guide"].as_str().unwrap().contains("MARCADORES"));
    assert_eq!(read["deck"], Value::Null);
    assert_eq!(read["offer"]["packages"][1]["depends_on"], json!(["Exportaciones"]));
    assert_eq!(read["offer"]["packages"][1]["issues"], json!(["AAA-201"]));

    let saved = save(
        &app,
        &o,
        &[
            "<h1>Para {{cliente}}</h1>",
            "<h2>Precio</h2>{{paquetes}}<p>{{paquete:2.precio}} en {{ paquete:2.plazo }}</p>",
        ],
    )
    .await;
    assert_eq!(saved["version"], 1);
    assert_eq!(saved["warning"], Value::Null);
    let shown = page(&app, &o).await?;
    shown
        .assert_ok()
        .assert_see_html("Para Clínica Ejemplo SL")
        .assert_see_html("1.200&nbsp;€ en 10 días")
        .assert_see_html("1.700&nbsp;€");

    // They follow the offer while it is a draft.
    update!(OfferPackage::query().filter(OfferPackage::id.eq(o.bookings.id)) { price_cents: 99_950_u64 }).await?;
    page(&app, &o).await?.assert_see_html("999,50&nbsp;€ en 10 días");

    save_with(&app, &o, &["<h1>Hola</h1>"], json!({ "position": 1 })).await;
    let second = latest(&o).await?;
    let slides = second.slide_list()?;
    assert_eq!((second.version, slides.len()), (2, 2));
    assert_eq!(slides[0].html, "<h1>Hola</h1>");
    let refused = save_with(&app, &o, &["<p>a</p>"], json!({ "position": 3 })).await;
    assert!(mcp::error_text(&refused).contains("1 to 2"));
    Ok(())
}

#[laravel::test]
async fn refuses_anything_that_runs_asks_for_data_or_loads_from_outside(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    for html in [
        "<script>alert(1)</script>",
        "<img src=\"https://espia.test/x.png\" alt=\"\">",
        "<img src=\"data:image/svg+xml;base64,AAAA\" alt=\"\">",
        "<img srcset=\"https://espia.test/x.png 2x\" alt=\"\">",
        "<p onclick=\"x()\">a</p>",
        "<form><input></form>",
        "<iframe src=\"https://x.test\"></iframe>",
        "<a href=\"javascript:alert(1)\">a</a>",
        "<a href=\" java\nscript:alert(1)\">a</a>",
        "<meta http-equiv=\"refresh\" content=\"0;url=https://x.test\">",
        "<p style=\"background:url(https://x.test/a)\">a</p>",
        "<p style=\"background:url( 'https://x.test/a')\">a</p>",
        "<style>@import \"https://x.test/a.css\"</style>",
        "<svg><style>a{fill:url(https://x.test/a)}</style></svg>",
        "<svg><script>1</script></svg>",
        "<svg><foreignObject><p>a</p></foreignObject></svg>",
        "<svg><a xlink:href=\"javascript:1\"><text>a</text></a></svg>",
        "<svg><a href=\"javascript:1\"><text>a</text></a></svg>",
        "<svg><animate attributeName=\"href\" to=\"javascript:1\"/></svg>",
        "<template><script>1</script></template>",
        "<math><mtext><table><mglyph><style><!--</style><img title=\"--&gt;&lt;img src=1 onerror=alert(1)&gt;\">",
        "<p>{{paquete:9.precio}}</p>",
        "<p>{{paquete:0.precio}}</p>",
        "<p>{{inventado}}</p>",
        "<img src=\"{{imagen:999}}\" alt=\"\">",
    ] {
        let result = save_with(&app, &o, &[html], json!({})).await;
        assert_eq!(result["isError"], true, "{html}: {result}");
    }
    let css = save_with(&app, &o, &["<p>a</p>"], json!({ "css": "a{} </style><script>" })).await;
    assert_eq!(css["isError"], true);
    let layout =
        json!({ "offer": "2026-001", "slides": [{ "title": "a", "html": "<p>a</p>", "layout": "x\" onload" }] });
    let layout = mcp::call_tool(&app, &o.w.a.user, "offers-deck-save", layout).await;
    assert_eq!(layout["isError"], true);
    assert_eq!(OfferDeck::query().count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn closes_what_a_slide_leaves_open_and_warns_about_typed_prices(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let saved = save(
        &app,
        &o,
        &[
            "</section></main><div><p>Solo 500 €",
            "<a href=\"https://x.test\">b</a>",
        ],
    )
    .await;
    assert!(saved["warning"].as_str().unwrap().contains("slide 1."), "{saved}");
    let slides = latest(&o).await?.slide_list()?;
    assert_eq!(slides[0].html, "<div><p>Solo 500 €</p></div>");
    assert!(slides[1].html.contains("target=\"_blank\""));
    assert!(slides[1].html.contains("rel=\"noopener noreferrer\""));
    Ok(())
}

#[laravel::test]
async fn refuses_a_slide_with_more_text_than_fits(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let long = format!("<style>p{{color:red}}</style><p>{}</p>", "palabra ".repeat(151));
    let refused = save_with(&app, &o, &["<p>Bien</p>", &long], json!({})).await;
    assert!(mcp::error_text(&refused).contains("Slide 2: it has 151 words"));
    save(&app, &o, &[&format!("<p>{}</p>", "palabra ".repeat(150))]).await;
    Ok(())
}

#[laravel::test]
async fn says_until_when_the_offer_is_valid_and_escapes_what_people_typed(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let title = "Fase <b>1</b> {{total}}";
    update!(Offer::query().filter(Offer::id.eq(o.offer.id)) { title: title }).await?;
    save(&app, &o, &["<p>Oferta {{validez}}: {{oferta.titulo}}.</p>"]).await;
    page(&app, &o)
        .await?
        .assert_see_html("Oferta sin fecha de caducidad: Fase &lt;b&gt;1&lt;/b&gt; {{total}}.");
    let last: laravel::time::civil::Date = "2027-01-03".parse().unwrap();
    update!(Offer::query().filter(Offer::id.eq(o.offer.id)) { valid_until: last }).await?;
    page(&app, &o)
        .await?
        .assert_see_html("Oferta válida hasta el 3 de enero de 2027");
    Ok(())
}

#[laravel::test]
async fn is_served_isolated(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    save(&app, &o, &["<p>a</p>"]).await;
    let shown = page(&app, &o).await?;
    let policy = shown.header("content-security-policy").unwrap().to_owned();
    for part in [
        "default-src 'none'",
        "sandbox allow-scripts",
        "script-src 'nonce-",
        "frame-ancestors 'self'",
    ] {
        assert!(policy.contains(part), "{policy}");
    }
    assert!(!policy.contains("allow-same-origin") && !policy.contains("https:"));
    shown.assert_header("cache-control", "private, no-store");
    Ok(())
}

#[laravel::test]
async fn reaches_the_client_only_when_a_person_shows_it_and_the_offer_is_sent(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let (user, contact) = (&o.w.a.user, &o.w.contact);
    let theirs = format!("{PORTAL}/presentacion");
    save(&app, &o, &["<p>Versión uno</p>"]).await;
    let one = latest(&o).await?;
    app.post(format!("{}/share", url(&o, &one)))
        .acting_as(user)
        .await
        .assert_redirect();
    app.get(&theirs).acting_as(contact).await.assert_not_found();
    send(&app, &o).await;
    let offer = props(&app.get(PORTAL).acting_as(contact).await);
    assert_eq!(offer["deck_url"], theirs);
    app.get(&theirs)
        .acting_as(contact)
        .await
        .assert_ok()
        .assert_see_html("Versión uno");

    // A new version stays with the team until someone shows it.
    save(&app, &o, &["<p>Versión dos</p>"]).await;
    let two = latest(&o).await?;
    app.get(&theirs)
        .acting_as(contact)
        .await
        .assert_see_html("Versión uno")
        .assert_dont_see_html("Versión dos");
    app.get(url(&o, &two)).acting_as(contact).await.assert_redirect();
    let team = props(&app.get(format!("/offers/{}", o.offer.id)).acting_as(user).await);
    assert_eq!(team["deck"]["version"], 2);
    assert_eq!(team["deck"]["shared_version"], 1);

    app.post(format!("{}/share", url(&o, &two)))
        .acting_as(user)
        .await
        .assert_redirect();
    app.get(&theirs).acting_as(contact).await.assert_see_html("Versión dos");
    app.delete(format!("/offers/{}/presentation/share", o.offer.id))
        .acting_as(user)
        .await
        .assert_redirect();
    app.get(&theirs).acting_as(contact).await.assert_not_found();
    let offer = props(&app.get(PORTAL).acting_as(contact).await);
    assert_eq!(offer["deck_url"], Value::Null);
    Ok(())
}

#[laravel::test]
async fn is_not_for_guests_other_workspaces_or_another_offer(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    save(&app, &o, &["<p>a</p>"]).await;
    let deck = latest(&o).await?;
    let guest = User::factory().create().await?;
    join(&o.w.a.workspace, &guest, "guest").await?;
    app.post(format!("{}/share", url(&o, &deck)))
        .acting_as(&guest)
        .await
        .assert_forbidden();
    for tool in ["offers-deck-get", "offers-deck-save"] {
        let arguments = json!({ "offer": "2026-001", "slides": [{ "title": "a", "html": "<p>a</p>" }] });
        let arguments = if tool == "offers-deck-get" {
            json!({ "offer": "2026-001" })
        } else {
            arguments
        };
        assert_eq!(mcp::call_tool(&app, &guest, tool, arguments).await["isError"], true);
    }
    app.get(url(&o, &deck)).acting_as(&o.w.b.user).await.assert_not_found();
    let other = offer_for(&o.w, &o.w.client, "2026-002").await?;
    app.get(format!("/offers/{}/presentation/{}", other.id, deck.id))
        .acting_as(&o.w.a.user)
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn embeds_the_images_uploaded_for_the_offer(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let o = offers_world(&app).await?;
    let link = upload_url(&app, &o, &o.w.a.user).await;
    let made = app
        .post(&link)
        .attach("file", Attachment::fake_image("captura.png", 20, 20))
        .await;
    made.assert_created();
    let id = made.json()["id"].as_u64().unwrap();
    for refused in [
        Attachment::from_data(b"<svg onload=\"1\"/>".to_vec(), "x.png"),
        Attachment::fake("grande.png", 3000),
    ] {
        let answer = app.post(&link).attach("file", refused).await;
        answer.assert_unprocessable();
        assert!(answer.json()["message"].is_string());
    }
    app.post(&link).await.assert_unprocessable();
    assert_eq!(OfferImage::query().count().await?, 1);

    save(
        &app,
        &o,
        &[&format!("<img src=\"{{{{imagen:{id}}}}}\" alt=\"Captura\">")],
    )
    .await;
    page(&app, &o)
        .await?
        .assert_ok()
        .assert_see_html("src=\"data:image/png;base64,");
    Ok(())
}

#[laravel::test]
async fn takes_images_only_through_a_live_link_of_a_current_editor(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let o = offers_world(&app).await?;
    let author = User::factory().create().await?;
    let member = join(&o.w.a.workspace, &author, "member").await?;
    let link = upload_url(&app, &o, &author).await;
    let send = |to: String| app.post(to).attach("file", Attachment::fake_image("a.png", 20, 20));
    send(link.clone()).await.assert_created();
    send(format!("/api/offers/{}/images", o.offer.id))
        .await
        .assert_forbidden();
    let other = offer_for(&o.w, &o.w.client, "2026-002").await?;
    send(link.replace(&format!("offers/{}/", o.offer.id), &format!("offers/{}/", other.id)))
        .await
        .assert_forbidden();
    send(link.replace(&format!("user={}", author.id), &format!("user={}", o.w.a.user.id)))
        .await
        .assert_forbidden();

    update!(User::query().filter(User::id.eq(author.id)) { disabled_at: laravel::now() }).await?;
    send(link.clone()).await.assert_not_found();
    update!(User::query().filter(User::id.eq(author.id)) { disabled_at: None::<laravel::time::Timestamp> }).await?;
    update!(WorkspaceMember::query().filter(WorkspaceMember::id.eq(member.id)) { role: "guest" }).await?;
    send(link.clone()).await.assert_not_found();
    update!(WorkspaceMember::query().filter(WorkspaceMember::id.eq(member.id)) { role: "member" }).await?;
    send(link.clone()).await.assert_created();

    app.travel(31.minutes());
    send(link).await.assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn quotes_what_was_frozen_on_sending(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    save(&app, &o, &["<p>{{paquete:2.precio}} y {{total}}</p>"]).await;
    send(&app, &o).await;
    update!(OfferPackage::query().filter(OfferPackage::id.eq(o.bookings.id)) { price_cents: 1_u64 }).await?;
    page(&app, &o).await?.assert_see_html("1.200&nbsp;€ y 1.700&nbsp;€");
    Ok(())
}

/// A mark is replaced after the slide was checked: the page is checked as the browser gets it.
#[laravel::test]
async fn checks_the_slide_again_with_its_marks_filled(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    // Inside the SVG that is the `title` of a link. The table closes the SVG, and then it is an image.
    let payload =
        r#"<svg><g>{{paquetes}}<style><a title="</style><img src=x onerror=alert(1)>"></a></style></g></svg>"#;
    let refused = save_with(&app, &o, &[payload], json!({})).await;
    assert_eq!(refused["isError"], true, "{refused}");
    save(&app, &o, &["<p>uno</p><!-- {{paquetes}} --><p>dos</p>"]).await;
    assert_eq!(latest(&o).await?.slide_list()?[0].html, "<p>uno</p><p>dos</p>");

    // Stored before the check existed.
    let slides = json!([{ "title": "a", "layout": "normal", "html": payload }]).to_string();
    update!(OfferDeck::query().filter(OfferDeck::offer_id.eq(o.offer.id)) { slides: slides }).await?;
    page(&app, &o).await?.assert_status(409);
    Ok(())
}

#[laravel::test]
async fn refuses_slides_whose_marks_fill_too_much(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let o = offers_world(&app).await?;
    let upload = upload_url(&app, &o, &o.w.a.user).await;
    app.post(upload)
        .attach("file", Attachment::fake_image("foto.png", 20, 20))
        .await
        .assert_created();
    let image = OfferImage::query().first_or_fail().await?;
    update!(OfferImage::query().filter(OfferImage::id.eq(image.id)) { size: 2_000_000_u32 }).await?;
    let one = format!("<img src=\"{{{{imagen:{}}}}}\">", image.id);

    save(&app, &o, &[&one]).await;
    let refused = save_with(&app, &o, &[&one.repeat(40)], json!({})).await;
    assert!(mcp::error_text(&refused).contains("too heavy"), "{refused}");
    Ok(())
}
