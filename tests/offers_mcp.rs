//! The offer, plan and briefing tools, from HaTRuM's fork (`OffersWriteToolsTest`, `ClientsReadToolsTest`,
//! `PlanAndPortalToolsTest`, `BriefingTest`).

mod support;

use app::models::User;
use app::modules::clients::models::Client;
use app::modules::cycles::models::Cycle;
use app::modules::issues::models::{Comment, Issue};
use app::modules::offers::models::{Offer, OfferPackage, OfferPackageDependency, OfferPackageIssue};
use laravel::mail;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use support::offers_world::{DONE, OffersWorld, offer_for, offers_world, package, put_in};
use support::{join, mcp};

async fn done(app: &Application, by: &User, tool: &str, arguments: Value) -> Value {
    let result = mcp::call_tool(app, by, tool, arguments).await;
    assert_ne!(result["isError"], true, "{tool}: {result}");
    mcp::payload(&result)
}

async fn refused(app: &Application, by: &User, tool: &str, arguments: Value, why: &str) {
    let result = mcp::call_tool(app, by, tool, arguments).await;
    assert_eq!(result["isError"], true, "{tool}: {result}");
    let text = mcp::error_text(&result);
    assert!(text.contains(why), "{tool}: {text}");
}

async fn accept(app: &Application, o: &OffersWorld, packages: &[&OfferPackage]) -> laravel::Result<()> {
    send(app, o).await;
    for package in packages {
        update!(OfferPackage::query().filter(OfferPackage::id.eq(package.id)) {
            status: "accepted",
            decided_at: laravel::now().timestamp(),
        })
        .await?;
    }
    Ok(())
}

async fn send(app: &Application, o: &OffersWorld) {
    let _mail = mail::fake();
    done(
        app,
        &o.w.a.user,
        "offers-send",
        json!({ "offer": "2026-001", "confirm": true }),
    )
    .await;
}

async fn sprint(o: &OffersWorld, number: u32) -> laravel::Result<Cycle> {
    let now = laravel::now().timestamp();
    create!(Cycle {
        team_id: o.w.a.team.id,
        number: number,
        name: format!("Sprint {number}"),
        starts_at: now - (3 * 24).hours(),
        ends_at: now + (4 * 24).hours(),
    })
    .await
}

/// An offer of the other workspace: number 2026-077, one package accepted and one pending.
async fn foreign(o: &OffersWorld) -> laravel::Result<(Client, Offer)> {
    let client = create!(Client::factory() {
        workspace_id: o.w.b.workspace.id,
        company_name: "Ajena SA",
        email: "a@ajena.test",
    })
    .await?;
    let offer = create!(Offer {
        workspace_id: o.w.b.workspace.id,
        client_id: client.id,
        number: "2026-077",
        title: "Oferta ajena",
    })
    .await?;
    package(&offer, "Paquete ajeno", 100, 1).await?;
    Ok((client, offer))
}

fn titles(answer: &Value) -> Vec<&str> {
    let packages = answer["packages"].as_array().unwrap();
    packages
        .iter()
        .map(|package| package["title"].as_str().unwrap())
        .collect()
}

#[laravel::test]
async fn lists_and_reads_the_offers_of_the_workspace(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let me = &o.w.a.user;
    foreign(&o).await?;
    for reference in ["2026-001", "fase 1", "001"] {
        let read = done(&app, me, "offers-get", json!({ "offer": reference })).await;
        assert_eq!(
            read["offer"]["totals"],
            json!({ "subtotal_cents": 170_000, "vat_cents": 35_700, "total_cents": 205_700, "accepted_cents": 0 })
        );
        assert_eq!(titles(&read["offer"]), ["Exportaciones", "Citas online"]);
        assert_eq!(read["offer"]["packages"][1]["depends_on"], json!(["Exportaciones"]));
        assert_eq!(
            read["offer"]["packages"][0]["tasks"],
            json!({ "total": 1, "completed": 0 })
        );
        assert!(read["summary"].as_str().unwrap().contains("500 €"), "{read}");
    }
    refused(
        &app,
        me,
        "offers-get",
        json!({ "offer": "2026-077" }),
        "No offer matches",
    )
    .await;

    accept(&app, &o, &[&o.exports]).await?;
    let list = done(&app, me, "offers-list", json!({})).await;
    assert_eq!(list["count"], 1);
    let row = &list["offers"][0];
    assert_eq!(
        (&row["status"], &row["accepted_cents"]),
        (&json!("sent"), &json!(50_000))
    );
    assert_eq!(row["counts"], json!({ "pending": 1, "accepted": 1, "rejected": 0 }));
    assert_eq!(
        list["summary"],
        "1 offer. 2026-001 “Fase 1” for Clínica Ejemplo SL: sent, 1.700 € plus VAT, packages: 1 accepted, 1 pending."
    );
    let of_ana = done(&app, me, "offers-list", json!({ "client": "ana" })).await;
    assert_eq!(of_ana["summary"], "There are no offers for Ana Pérez.");
    let drafts = done(&app, me, "offers-list", json!({ "status": "draft" })).await;
    assert_eq!(drafts["count"], 0);
    Ok(())
}

#[laravel::test]
async fn creates_and_changes_a_draft(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let me = &o.w.a.user;
    let year = laravel::now().date().year();
    let made = json!({
        "client": "clinica", "title": "Fase 2", "project": "web-de-reservas", "vat_rate": 0, "valid_until": "2027-01-31",
    });
    let made = done(&app, me, "offers-create", made).await;
    assert_eq!(
        made["offer"]["number"],
        format!("{year}-{}", if year == 2026 { "002" } else { "001" })
    );
    assert_eq!(made["offer"]["project"], "web-de-reservas");
    assert_eq!(
        (&made["offer"]["vat_rate"], &made["offer"]["status"]),
        (&json!(0), &json!("draft"))
    );
    assert_eq!(made["offer"]["valid_until"], "2027-01-31");
    let plain = done(&app, me, "offers-create", json!({ "client": "ana", "title": "Y" })).await;
    assert_eq!(plain["offer"]["vat_rate"], 21);
    for (arguments, why) in [
        (
            json!({ "client": "clinica", "title": "X", "project": "app-de-ana" }),
            "app-de-ana",
        ),
        (
            json!({ "client": "clinica", "title": "X", "valid_until": "mañana" }),
            "not a date",
        ),
        (
            json!({ "client": "clinica", "title": "X", "vat_rate": 150 }),
            "vat rate",
        ),
    ] {
        refused(&app, me, "offers-create", arguments, why).await;
    }
    assert_eq!(Offer::query().count().await?, 3);

    let number = &made["offer"]["number"];
    let changed = json!({ "offer": number, "vat_rate": 4, "valid_until": "" });
    let changed = done(&app, me, "offers-update", changed).await;
    assert_eq!(changed["offer"]["title"], "Fase 2");
    assert_eq!(
        (&changed["offer"]["vat_rate"], &changed["offer"]["valid_until"]),
        (&json!(4), &Value::Null)
    );
    refused(
        &app,
        me,
        "offers-update",
        json!({ "offer": number }),
        "Nothing to change",
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn adds_and_changes_packages_all_or_nothing(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let me = &o.w.a.user;
    let csv = o.issue(500, "Exportar CSV", &o.w.project, None).await?;
    let made = json!({
        "offer": "2026-001", "title": "Informes", "price": "1.250,50", "lead_time_days": 15,
        "issues": ["AAA-500"], "depends_on": ["Citas online"],
    });
    let made = done(&app, me, "offers-packages-add", made).await;
    let third = &made["offer"]["packages"][2];
    assert_eq!(
        (&third["price_cents"], &third["issues"]),
        (&json!(125_050), &json!(["AAA-500"]))
    );
    assert_eq!(third["depends_on"], json!(["Citas online"]));
    let by_number = json!({ "offer": "2026-001", "title": "Z", "price": 99, "depends_on": [2] });
    let by_number = done(&app, me, "offers-packages-add", by_number).await;
    assert_eq!(by_number["offer"]["packages"][3]["depends_on"], json!(["Citas online"]));

    let base = |field: &str, value: Value| {
        let mut arguments = json!({ "offer": "2026-001", "title": "X", "price": "10" });
        arguments[field] = value;
        arguments
    };
    for (arguments, why) in [
        (base("issues", json!(["AAA-301"])), "not a task of this client's"),
        (base("issues", json!(["AAA-100"])), "Exportaciones"),
        (base("issues", json!(["exportar"])), "Several tasks match"),
        (base("price", json!("mucho")), "price in euros"),
        (base("depends_on", json!(["Nada"])), "No package of this client"),
    ] {
        refused(&app, me, "offers-packages-add", arguments, why).await;
    }
    assert_eq!(OfferPackage::query().count().await?, 4);

    let changed = json!({
        "offer": "Fase 1", "package": "2", "price": "1300", "add_issues": ["AAA-200"], "remove_issues": ["AAA-201"],
    });
    let changed = done(&app, me, "offers-packages-update", changed).await;
    let second = &changed["offer"]["packages"][1];
    assert_eq!(
        (&second["title"], &second["price_cents"]),
        (&json!("Citas online"), &json!(130_000))
    );
    assert_eq!(
        (&second["issues"], &second["lead_time_days"]),
        (&json!(["AAA-200"]), &json!(10))
    );

    // The title is not written either.
    let of = |package: &str, field: &str, value: Value| {
        let mut arguments = json!({ "offer": "2026-001", "package": package, "title": "Nuevo" });
        arguments[field] = value;
        arguments
    };
    for (arguments, why) in [
        (of("Exportaciones", "depends_on", json!(["Citas online"])), "loop"),
        (of("9", "price", json!("1")), "No package of 2026-001"),
        (json!({ "offer": "2026-001", "package": "1" }), "Nothing to change"),
        (
            json!({ "offer": "2026-001", "package": "1", "issues": [], "add_issues": ["AAA-500"] }),
            "not both",
        ),
    ] {
        refused(&app, me, "offers-packages-update", arguments, why).await;
    }
    let first = OfferPackage::query()
        .filter(OfferPackage::id.eq(o.exports.id))
        .first_or_fail()
        .await?;
    assert_eq!(first.title, "Exportaciones");
    let empty = json!({ "offer": "2026-001", "package": "Informes", "issues": [], "depends_on": [] });
    let empty = done(&app, me, "offers-packages-update", empty).await;
    assert_eq!(empty["offer"]["packages"][2]["issues"], json!([]));
    assert_eq!(empty["offer"]["packages"][2]["depends_on"], json!([]));
    assert_eq!(
        OfferPackageIssue::query()
            .filter(OfferPackageIssue::issue_id.eq(csv.id))
            .count()
            .await?,
        0
    );
    Ok(())
}

#[laravel::test]
async fn a_package_can_need_one_of_another_offer(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let me = &o.w.a.user;
    let second = offer_for(&o.w, &o.w.client, "2026-002").await?;
    package(&second, "Exportaciones", 100, 1).await?;
    let loose = package(&offer_for(&o.w, &o.w.client, "2026-003").await?, "Extra", 100, 1).await?;

    let ambiguous = json!({ "offer": "2026-003", "package": "1", "depends_on": ["Exportaciones"] });
    refused(
        &app,
        me,
        "offers-packages-update",
        ambiguous,
        "2026-001 Exportaciones, 2026-002 Exportaciones",
    )
    .await;
    let exact = json!({ "offer": "2026-003", "package": "1", "depends_on": ["2026-001 Exportaciones"] });
    done(&app, me, "offers-packages-update", exact).await;
    let need = OfferPackageDependency::query()
        .filter(OfferPackageDependency::offer_package_id.eq(loose.id))
        .first_or_fail()
        .await?;
    assert_eq!(need.depends_on_package_id, o.exports.id);
    Ok(())
}

#[laravel::test]
async fn removes_a_package_only_once_confirmed(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let me = &o.w.a.user;
    let mut remove = json!({ "offer": "2026-001", "package": "Exportaciones" });
    refused(
        &app,
        me,
        "offers-packages-remove",
        remove.clone(),
        "«Citas online» (2026-001)",
    )
    .await;
    assert_eq!(OfferPackage::query().count().await?, 2);
    remove["confirm"] = json!(true);
    let left = done(&app, me, "offers-packages-remove", remove).await;
    assert_eq!(titles(&left["offer"]), ["Citas online"]);
    assert_eq!(left["offer"]["packages"][0]["depends_on"], json!([]));
    Ok(())
}

#[laravel::test]
async fn fills_a_package_with_the_sprint(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let me = &o.w.a.user;
    let cycle = sprint(&o, 3).await?;
    let free = o.issue(500, "Exportar CSV", &o.w.project, None).await?;
    let ids = vec![free.id, o.task.id, o.internal.id];
    update!(Issue::query().filter(Issue::id.is_in(ids)) { cycle_id: cycle.id }).await?;
    // AAA-201 is in "Citas online" and AAA-301 is not the client's.
    let filled = json!({ "offer": "2026-001", "package": "Exportaciones" });
    let filled = done(&app, me, "offers-packages-add-sprint", filled).await;
    assert_eq!(filled["added"], 1);
    assert_eq!(filled["offer"]["packages"][0]["issues"], json!(["AAA-100", "AAA-500"]));
    let unknown = json!({ "offer": "2026-001", "package": "1", "number": 9 });
    refused(&app, me, "offers-packages-add-sprint", unknown, "no sprint 9").await;
    let foreign = json!({ "offer": "2026-001", "package": "1", "team_key": "BBB" });
    refused(&app, me, "offers-packages-add-sprint", foreign, "BBB").await;
    Ok(())
}

#[laravel::test]
async fn sends_only_the_exact_number_once_confirmed(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let me = &o.w.a.user;
    let _mail = mail::fake();
    let status = async || {
        Offer::query()
            .filter(Offer::id.eq(o.offer.id))
            .value(Offer::status)
            .await
    };
    for arguments in [
        json!({ "offer": "2026-001" }),
        json!({ "offer": "Fase 1", "confirm": true }),
    ] {
        let preview = mcp::call_tool(&app, me, "offers-send", arguments).await;
        let text = mcp::error_text(&preview);
        for part in [
            "Nothing has been sent",
            "2.057 € with VAT",
            "portal@clinica.test",
            "“2026-001” and confirm: true",
        ] {
            assert!(text.contains(part), "{part}: {text}");
        }
    }
    assert_eq!(status().await?.as_deref(), Some("draft"));

    let sent = done(&app, me, "offers-send", json!({ "offer": "2026-001", "confirm": true })).await;
    assert_eq!(sent["notified"], json!(["portal@clinica.test"]));
    assert_eq!(sent["offer"]["status"], "sent");
    assert_eq!(status().await?.as_deref(), Some("sent"));
    for (tool, more) in [
        ("offers-send", json!({ "confirm": true })),
        ("offers-update", json!({ "title": "X" })),
        ("offers-packages-add", json!({ "title": "X", "price": "1" })),
    ] {
        let mut arguments = more;
        arguments["offer"] = json!("2026-001");
        refused(&app, me, tool, arguments, "already sent").await;
    }

    let empty = offer_for(&o.w, &o.w.other_client, "2026-002").await?;
    package(&empty, "Vacío", 100, 1).await?;
    let again = json!({ "offer": "2026-002", "confirm": true });
    refused(&app, me, "offers-send", again, "have no tasks: Vacío").await;
    let task = o.issue(600, "Pantalla", &o.w.other_project, None).await?;
    let filled = OfferPackage::query()
        .filter(OfferPackage::offer_id.eq(empty.id))
        .first_or_fail()
        .await?;
    put_in(&filled, &task).await?;
    refused(
        &app,
        me,
        "offers-send",
        json!({ "offer": "2026-002" }),
        "NO email would arrive",
    )
    .await;
    Ok(())
}

/// Each tool that writes: not for guests, not on another workspace's offer, not on a guess.
#[laravel::test]
async fn the_writing_tools_never_reach_too_far(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let _mail = mail::fake();
    let (_, other) = foreign(&o).await?;
    offer_for(&o.w, &o.w.client, "2026-002").await?;
    let guest = User::factory().create().await?;
    join(&o.w.a.workspace, &guest, "guest").await?;
    for (tool, more) in [
        ("offers-update", json!({ "title": "X" })),
        ("offers-packages-add", json!({ "title": "X", "price": "1" })),
        ("offers-packages-update", json!({ "package": "1", "price": "1" })),
        ("offers-packages-remove", json!({ "package": "1", "confirm": true })),
        ("offers-packages-add-sprint", json!({ "package": "1" })),
        ("offers-send", json!({ "confirm": true })),
        (
            "offers-deck-save",
            json!({ "slides": [{ "title": "a", "html": "<p>a</p>" }] }),
        ),
    ] {
        let of = |offer: &str| {
            let mut arguments = more.clone();
            arguments["offer"] = json!(offer);
            arguments
        };
        refused(&app, &o.w.a.user, tool, of("Oferta ajena"), "No offer matches").await;
        let by_id = mcp::call_tool(&app, &o.w.a.user, tool, of(&other.id.to_string())).await;
        assert_eq!(by_id["isError"], true, "{tool}");
        refused(&app, &o.w.a.user, tool, of("Fase 1"), "Several offers match").await;
        assert_eq!(
            mcp::call_tool(&app, &guest, tool, of("2026-001")).await["isError"],
            true,
            "{tool}"
        );
    }
    for (tool, arguments) in [
        ("offers-create", json!({ "client": "clinica", "title": "X" })),
        ("plan-reorder", json!({ "packages": ["1"] })),
    ] {
        assert_eq!(
            mcp::call_tool(&app, &guest, tool, arguments).await["isError"],
            true,
            "{tool}"
        );
    }
    let prices = OfferPackage::query()
        .order_by(OfferPackage::id)
        .pluck(OfferPackage::price_cents)
        .await?;
    assert_eq!(prices, [50_000, 120_000, 100]);
    assert_eq!(Offer::query().filter(Offer::status.ne("draft")).count().await?, 0);
    assert_eq!(Offer::query().count().await?, 3);
    Ok(())
}

#[laravel::test]
async fn tells_the_plan_and_why_a_package_waits(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let me = &o.w.a.user;
    let empty = done(&app, me, "plan-get", json!({})).await;
    assert_eq!(empty["summary"], "There are no accepted packages left to develop.");
    accept(&app, &o, &[&o.exports, &o.bookings]).await?;

    let plan = done(&app, me, "plan-get", json!({ "client": "clinica" })).await;
    assert_eq!(titles(&plan), ["Exportaciones", "Citas online"]);
    assert_eq!(plan["packages"][0]["status"], "ready");
    assert_eq!(plan["packages"][1]["status"], "blocked");
    assert_eq!(
        plan["packages"][1]["blocked_reason"],
        "depends on “Exportaciones”, which is not finished yet"
    );
    assert_eq!(done(&app, me, "plan-get", json!({ "client": "ana" })).await["count"], 0);

    let finished = o.w.a.states[DONE].id;
    update!(Issue::query().filter(Issue::id.eq(o.loose().id)) { workflow_state_id: finished }).await?;
    assert_eq!(titles(&done(&app, me, "plan-get", json!({})).await), ["Citas online"]);
    assert_eq!(
        done(&app, me, "plan-get", json!({ "include_done": true })).await["count"],
        2
    );
    Ok(())
}

#[laravel::test]
async fn reorders_the_plan_as_far_as_what_each_package_needs(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let me = &o.w.a.user;
    refused(
        &app,
        me,
        "plan-reorder",
        json!({ "packages": ["1"] }),
        "The plan is empty",
    )
    .await;
    accept(&app, &o, &[&o.exports, &o.bookings]).await?;
    let wanted = json!({ "packages": ["Citas", "Exportaciones"] });
    let told = done(&app, me, "plan-reorder", wanted).await;
    assert_eq!(titles(&told), ["Exportaciones", "Citas online"]);
    assert!(
        told["summary"].as_str().unwrap().contains("Dependencies force"),
        "{told}"
    );

    let need = OfferPackageDependency::query().first_or_fail().await?;
    need.delete().await?;
    let told = done(&app, me, "plan-reorder", json!({ "packages": ["Citas online"] })).await;
    assert_eq!(told["summary"], "Plan reordered: 1. Citas online; 2. Exportaciones.");
    // The numbers are plan-get's: 2 is now Exportaciones.
    let told = done(&app, me, "plan-reorder", json!({ "packages": [2] })).await;
    assert_eq!(titles(&told), ["Exportaciones", "Citas online"]);
    for (packages, why) in [
        (json!(["Paquete ajeno"]), "No package of the plan matches"),
        (json!(["clinica"]), "Several packages of the plan match"),
        (json!(["5"]), "no number 5"),
        (json!(["1", "Exportaciones"]), "twice"),
    ] {
        refused(&app, me, "plan-reorder", json!({ "packages": packages }), why).await;
    }
    Ok(())
}

#[laravel::test]
async fn briefs_what_is_on_my_plate(app: Application) -> laravel::Result<()> {
    let o = offers_world(&app).await?;
    let me = &o.w.a.user;
    let nothing = done(&app, me, "briefing", json!({})).await;
    assert_eq!(
        nothing["summary"],
        "You have no open tasks. Nothing new from clients in the last 7 days."
    );

    let cycle = sprint(&o, 7).await?;
    let finished = o.w.a.states[DONE].id;
    let (mine, urgent) = (me.id, o.loose().id);
    update!(Issue::query().filter(Issue::id.eq(urgent)) { assignee_user_id: mine, priority: 1_u8, cycle_id: cycle.id })
        .await?;
    update!(Issue::query().filter(Issue::id.eq(o.internal.id)) { assignee_user_id: mine }).await?;
    update!(Issue::query().filter(Issue::id.eq(o.story.id)) {
        assignee_user_id: mine,
        workflow_state_id: finished,
        cycle_id: cycle.id,
    })
    .await?;
    accept(&app, &o, &[&o.bookings]).await?;
    let two_days_ago = laravel::now().timestamp() - 48.hours();
    update!(OfferPackage::query().filter(OfferPackage::id.eq(o.bookings.id)) { decided_at: two_days_ago }).await?;
    for (user, body) in [
        (o.w.contact.id, "¿Para cuándo el PDF?"),
        (o.w.contact.id, "Antiguo"),
        (mine, "interno"),
    ] {
        create!(Comment {
            issue_id: urgent,
            user_id: user,
            body: body,
            visibility: "client"
        })
        .await?;
    }
    let long_ago = laravel::now().timestamp() - (20 * 24).hours();
    update!(Comment::query().filter(Comment::body.eq("Antiguo")) { created_at: long_ago }).await?;

    // The other workspace's news.
    let (client, offer) = foreign(&o).await?;
    update!(Offer::query().filter(Offer::id.eq(offer.id)) { status: "sent" }).await?;
    let theirs = Issue::factory()
        .in_team(&o.w.b.team, &o.w.b.states[2], &o.w.b.user)
        .create()
        .number(9_u64)
        .title("Ajena")
        .assignee_user_id(mine)
        .await?;
    let contact = create!(User::factory() { email: "c@ajena.test", client_id: client.id }).await?;
    create!(Comment {
        issue_id: theirs.id,
        user_id: contact.id,
        body: "secreto ajeno",
        visibility: "client"
    })
    .await?;

    let told = done(&app, me, "briefing", json!({})).await;
    assert_eq!(told["my_tasks"]["count"], 2);
    assert_eq!(told["my_tasks"]["items"][0]["identifier"], "AAA-100");
    assert_eq!(told["my_tasks"]["items"][1]["identifier"], "AAA-301");
    let sprint = &told["sprints"][0];
    assert_eq!((&sprint["total"], &sprint["completed"]), (&json!(2), &json!(1)));
    assert_eq!(sprint["days_left"], 4);
    assert_eq!(told["blocked_packages"][0]["title"], "Citas online");
    assert_eq!(told["client_comments"]["count"], 1);
    assert_eq!(told["client_comments"]["items"][0]["client"], "Clínica Ejemplo SL");
    assert_eq!(told["decisions"][0]["package"], "Citas online");
    assert_eq!(told["pending_offers"].as_array().unwrap().len(), 1);
    assert_eq!(told["pending_offers"][0]["pending_cents"], 50_000);
    assert!(!told.to_string().contains("jen"), "{told}");
    let summary = told["summary"].as_str().unwrap();
    for part in [
        "2 open tasks",
        "Sprint 7 of AAA: 1 of 2 tasks done, 4 days left",
        "1 client comment in the last 7 days",
    ] {
        assert!(summary.contains(part), "{part}: {summary}");
    }

    assert_eq!(
        done(&app, me, "briefing", json!({ "days": 30 })).await["client_comments"]["count"],
        2
    );
    assert_eq!(
        done(&app, me, "briefing", json!({ "days": 1 })).await["decisions"],
        json!([])
    );
    Ok(())
}
