//! `IssueActivityRecorder` (`app/Modules/Issues/Support/IssueActivityRecorder.php`): PHP's
//! `tests/Feature/Activity/ActivityRecorderTest.php` (its two issue cases; the two project cases
//! belong to `ProjectActivityRecorder`), one test per `kind` with its exact payload, and the leak
//! tests: a reference outside the workspace records `null` names, never a foreign one.

mod support;

use app::core::workspace::CurrentWorkspace;
use app::models::User;
use app::modules::cycles::models::Cycle;
use app::modules::issues::activity::{self, snapshot};
use app::modules::issues::models::{Issue, IssueActivity};
use app::modules::projects::models::{Project, ProjectMilestone};
use app::modules::teams::models::{IssueLabel, Label};
use laravel::db;
use laravel::model::{Fill, create};
use laravel::testing::prelude::*;
use laravel::time::civil::Date;
use laravel::validation::Sometimes;
use serde_json::{Value, json};
use support::{WsFixture, two_workspaces};

#[derive(Default, Fill)]
#[fills(Issue)]
struct Changes {
    title: Sometimes<String>,
    description: Sometimes<Option<String>>,
    workflow_state_id: Sometimes<u64>,
    priority: Sometimes<u8>,
    assignee_user_id: Sometimes<Option<u64>>,
    project_id: Sometimes<Option<u64>>,
    project_milestone_id: Sometimes<Option<u64>>,
    cycle_id: Sometimes<Option<u64>>,
    estimate: Sometimes<Option<f64>>,
    due_date: Sometimes<Option<Date>>,
}

struct Scene {
    a: WsFixture,
    ws: CurrentWorkspace,
}

async fn scene(app: &Application) -> laravel::Result<(Scene, WsFixture)> {
    let (a, b) = two_workspaces(app).await?;
    let ws = a.door().await?;
    Ok((Scene { a, ws }, b))
}

impl Scene {
    fn issue(&self) -> &Issue {
        &self.a.issues[0]
    }

    fn actor(&self) -> Option<u64> {
        Some(self.a.user.id)
    }

    /// PHP's controller shape: snapshot, update, read back, record.
    async fn edit(&self, changes: Changes) -> laravel::Result<Vec<IssueActivity>> {
        let issue = self.stored().await?;
        let before = snapshot(&self.ws, &issue).await?;
        let after = self.ws.update(&issue, changes).await?;
        activity::record(&self.ws, &after, &before, self.actor()).await?;
        self.rows().await
    }

    async fn stored(&self) -> laravel::Result<Issue> {
        Ok(self
            .ws
            .query::<Issue>()
            .filter(Issue::id.eq(self.issue().id))
            .first()
            .await?
            .expect("the issue is stored"))
    }

    async fn rows(&self) -> laravel::Result<Vec<IssueActivity>> {
        self.ws
            .query::<IssueActivity>()
            .filter(IssueActivity::issue_id.eq(self.issue().id))
            .order_by(IssueActivity::id)
            .get()
            .await
    }

    async fn sync_labels(&self, ids: &[u64]) -> laravel::Result<()> {
        self.ws
            .pivot(IssueLabel::issue_id, self.issue().id, IssueLabel::label_id)
            .sync(ids)
            .await?;
        Ok(())
    }
}

fn kinds(rows: &[IssueActivity]) -> Vec<&str> {
    rows.iter().map(|row| row.kind.as_str()).collect()
}

/// The one row `edit` wrote, as `(kind, payload)`.
fn only(rows: &[IssueActivity]) -> (&str, Value) {
    assert_eq!(rows.len(), 1, "{:?}", kinds(rows));
    (&rows[0].kind, rows[0].payload.clone().unwrap_or(Value::Null))
}

fn present<T>(value: T) -> Sometimes<T> {
    Sometimes::Present(value)
}

// ---------------------------------------------------------------------------------------------
// ActivityRecorderTest.php

#[laravel::test]
async fn logs_a_created_activity(app: Application) -> laravel::Result<()> {
    let (s, _) = scene(&app).await?;

    activity::created(&s.ws, s.issue(), s.actor()).await?;

    let rows = s.rows().await?;
    assert_eq!(kinds(&rows), ["created"]);
    assert_eq!(rows[0].actor_user_id, s.actor());
    assert!(rows[0].payload.is_none());
    Ok(())
}

#[laravel::test]
async fn logs_status_changed_and_assigned_from_a_snapshot_record_diff(app: Application) -> laravel::Result<()> {
    let (s, _) = scene(&app).await?;
    let in_progress = &s.a.states[3];

    let rows = s
        .edit(Changes {
            workflow_state_id: present(in_progress.id),
            assignee_user_id: present(Some(s.a.user.id)),
            ..Changes::default()
        })
        .await?;

    assert_eq!(kinds(&rows), ["status_changed", "assigned"]);
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// One test per kind

#[laravel::test]
async fn archived_and_unarchived_have_no_payload(app: Application) -> laravel::Result<()> {
    let (s, _) = scene(&app).await?;

    activity::archived(&s.ws, s.issue(), s.actor(), true).await?;
    activity::archived(&s.ws, s.issue(), None, false).await?;

    let rows = s.rows().await?;
    assert_eq!(kinds(&rows), ["archived", "unarchived"]);
    assert_eq!((rows[0].actor_user_id, rows[1].actor_user_id), (s.actor(), None));
    assert!(rows.iter().all(|row| row.payload.is_none()));
    Ok(())
}

#[laravel::test]
async fn title_description_and_unchanged_values(app: Application) -> laravel::Result<()> {
    let (s, _) = scene(&app).await?;

    let rows = s
        .edit(Changes {
            title: present("Renamed".into()),
            description: present(Some("Body".into())),
            ..Changes::default()
        })
        .await?;
    assert_eq!(rows[0].kind, "title_changed");
    assert_eq!(rows[0].payload, Some(json!({ "from": "AAA-1", "to": "Renamed" })));
    assert_eq!(
        (rows[1].kind.as_str(), rows[1].payload.clone()),
        ("description_changed", None)
    );
    assert_eq!(rows.len(), 2);

    let again = s
        .edit(Changes {
            title: present("Renamed".into()),
            description: present(Some("Body".into())),
            ..Changes::default()
        })
        .await?;
    assert_eq!(again.len(), 2, "an unchanged value writes nothing");
    Ok(())
}

#[laravel::test]
async fn status_changed_carries_both_states(app: Application) -> laravel::Result<()> {
    let (s, _) = scene(&app).await?;
    let (from, to) = (&s.a.states[1], &s.a.states[3]);

    let rows = s
        .edit(Changes {
            workflow_state_id: present(to.id),
            ..Changes::default()
        })
        .await?;

    let (kind, payload) = only(&rows);
    assert_eq!(kind, "status_changed");
    assert_eq!(
        payload,
        json!({
            "from": { "id": from.id, "name": "Backlog", "type": "backlog", "color": from.color },
            "to": { "id": to.id, "name": "In Progress", "type": "started", "color": to.color },
        })
    );
    Ok(())
}

#[laravel::test]
async fn priority_changed_has_labels(app: Application) -> laravel::Result<()> {
    let (s, _) = scene(&app).await?;

    let rows = s
        .edit(Changes {
            priority: present(2),
            ..Changes::default()
        })
        .await?;
    let (kind, payload) = only(&rows);
    assert_eq!(kind, "priority_changed");
    assert_eq!(
        payload,
        json!({ "from": 0, "from_label": "No priority", "to": 2, "to_label": "High" })
    );

    let rows = s
        .edit(Changes {
            priority: present(4),
            ..Changes::default()
        })
        .await?;
    assert_eq!(
        rows[1].payload,
        Some(json!({ "from": 2, "from_label": "High", "to": 4, "to_label": "Low" }))
    );
    Ok(())
}

#[laravel::test]
async fn assigned_and_unassigned(app: Application) -> laravel::Result<()> {
    let (s, _) = scene(&app).await?;

    let rows = s
        .edit(Changes {
            assignee_user_id: present(Some(s.a.user.id)),
            ..Changes::default()
        })
        .await?;
    let (kind, payload) = only(&rows);
    assert_eq!(kind, "assigned");
    assert_eq!(payload, json!({ "user_id": s.a.user.id, "user_name": s.a.user.name }));

    let rows = s
        .edit(Changes {
            assignee_user_id: present(None),
            ..Changes::default()
        })
        .await?;
    assert_eq!((rows[1].kind.as_str(), rows[1].payload.clone()), ("unassigned", None));
    Ok(())
}

#[laravel::test]
async fn project_set_and_unset(app: Application) -> laravel::Result<()> {
    let (s, _) = scene(&app).await?;
    let project = create!(Project::factory() { workspace: &s.a.workspace, name: "Platform", slug: "platform" }).await?;

    let rows = s
        .edit(Changes {
            project_id: present(Some(project.id)),
            ..Changes::default()
        })
        .await?;
    let (kind, payload) = only(&rows);
    assert_eq!(kind, "project_set");
    assert_eq!(
        payload,
        json!({ "project_id": project.id, "project_name": "Platform", "project_slug": "platform" })
    );

    let rows = s
        .edit(Changes {
            project_id: present(None),
            ..Changes::default()
        })
        .await?;
    assert_eq!(
        (rows[1].kind.as_str(), rows[1].payload.clone()),
        ("project_unset", None)
    );
    Ok(())
}

#[laravel::test]
async fn cycle_set_and_unset(app: Application) -> laravel::Result<()> {
    let (s, _) = scene(&app).await?;
    let cycle = create!(Cycle::factory() { team: &s.a.team, name: "Cycle 7", number: 7_u32 }).await?;

    let rows = s
        .edit(Changes {
            cycle_id: present(Some(cycle.id)),
            ..Changes::default()
        })
        .await?;
    let (kind, payload) = only(&rows);
    assert_eq!(kind, "cycle_set");
    assert_eq!(
        payload,
        json!({ "cycle_id": cycle.id, "cycle_name": "Cycle 7", "cycle_number": 7 })
    );

    let rows = s
        .edit(Changes {
            cycle_id: present(None),
            ..Changes::default()
        })
        .await?;
    assert_eq!((rows[1].kind.as_str(), rows[1].payload.clone()), ("cycle_unset", None));
    Ok(())
}

#[laravel::test]
async fn milestone_set_and_unset(app: Application) -> laravel::Result<()> {
    let (s, _) = scene(&app).await?;
    let project = create!(Project::factory() { workspace: &s.a.workspace }).await?;
    let milestone = create!(ProjectMilestone::factory() { project: &project, name: "Alpha" }).await?;

    let rows = s
        .edit(Changes {
            project_id: present(Some(project.id)),
            project_milestone_id: present(Some(milestone.id)),
            ..Changes::default()
        })
        .await?;
    assert_eq!(kinds(&rows), ["project_set", "milestone_set"]);
    assert_eq!(
        rows[1].payload,
        Some(json!({ "milestone_id": milestone.id, "milestone_name": "Alpha" }))
    );

    let rows = s
        .edit(Changes {
            project_milestone_id: present(None),
            ..Changes::default()
        })
        .await?;
    assert_eq!(
        (rows[2].kind.as_str(), rows[2].payload.clone()),
        ("milestone_unset", None)
    );
    Ok(())
}

#[laravel::test]
async fn due_date_and_estimate_changes(app: Application) -> laravel::Result<()> {
    let (s, _) = scene(&app).await?;
    let day = Date::constant(2026, 3, 9);

    let rows = s
        .edit(Changes {
            due_date: present(Some(day)),
            estimate: present(Some(3.0)),
            ..Changes::default()
        })
        .await?;
    assert_eq!(kinds(&rows), ["due_date_changed", "estimate_changed"]);
    assert_eq!(rows[0].payload, Some(json!({ "from": null, "to": "2026-03-09" })));
    assert_eq!(rows[1].payload, Some(json!({ "from": null, "to": 3.0 })));

    let rows = s
        .edit(Changes {
            due_date: present(None),
            estimate: present(Some(5.5)),
            ..Changes::default()
        })
        .await?;
    assert_eq!(rows[2].payload, Some(json!({ "from": "2026-03-09", "to": null })));
    assert_eq!(rows[3].payload, Some(json!({ "from": 3.0, "to": 5.5 })));

    // `(float) null === (float) 0`: clearing a zero estimate is no change.
    s.edit(Changes {
        estimate: present(Some(0.0)),
        ..Changes::default()
    })
    .await?;
    let rows = s
        .edit(Changes {
            estimate: present(None),
            ..Changes::default()
        })
        .await?;
    assert_eq!(rows.iter().filter(|row| row.kind == "estimate_changed").count(), 3);
    Ok(())
}

#[laravel::test]
async fn label_added_and_removed(app: Application) -> laravel::Result<()> {
    let (s, _) = scene(&app).await?;
    let backend = create!(Label::factory() { team: &s.a.team, name: "backend", color: "#22c55e" }).await?;
    let design = create!(Label::factory() { team: &s.a.team, name: "design", color: "#ef4444" }).await?;
    s.sync_labels(&[backend.id]).await?;

    let issue = s.stored().await?;
    let before = snapshot(&s.ws, &issue).await?;
    s.sync_labels(&[design.id]).await?;
    activity::record(&s.ws, &issue, &before, s.actor()).await?;

    let rows = s.rows().await?;
    assert_eq!(kinds(&rows), ["label_added", "label_removed"]);
    assert_eq!(
        rows[0].payload,
        Some(json!({ "label_id": design.id, "label_name": "design", "label_color": "#ef4444" }))
    );
    assert_eq!(
        rows[1].payload,
        Some(json!({ "label_id": backend.id, "label_name": "backend", "label_color": "#22c55e" }))
    );
    Ok(())
}

#[laravel::test]
async fn every_change_in_php_order_with_one_instant(app: Application) -> laravel::Result<()> {
    let (s, _) = scene(&app).await?;
    let project = create!(Project::factory() { workspace: &s.a.workspace }).await?;
    let milestone = create!(ProjectMilestone::factory() { project: &project }).await?;
    let cycle = create!(Cycle::factory() { team: &s.a.team }).await?;
    let label = create!(Label::factory() { team: &s.a.team }).await?;

    let issue = s.stored().await?;
    let before = snapshot(&s.ws, &issue).await?;
    let after =
        s.ws.update(
            &issue,
            Changes {
                title: present("T".into()),
                description: present(Some("D".into())),
                workflow_state_id: present(s.a.states[2].id),
                priority: present(1),
                assignee_user_id: present(Some(s.a.user.id)),
                project_id: present(Some(project.id)),
                project_milestone_id: present(Some(milestone.id)),
                cycle_id: present(Some(cycle.id)),
                estimate: present(Some(2.0)),
                due_date: present(Some(Date::constant(2026, 1, 2))),
            },
        )
        .await?;
    s.sync_labels(&[label.id]).await?;
    activity::record(&s.ws, &after, &before, s.actor()).await?;

    let rows = s.rows().await?;
    assert_eq!(
        kinds(&rows),
        [
            "title_changed",
            "description_changed",
            "status_changed",
            "priority_changed",
            "assigned",
            "project_set",
            "cycle_set",
            "milestone_set",
            "due_date_changed",
            "estimate_changed",
            "label_added",
        ]
    );
    assert!(rows.iter().all(|row| row.occurred_at == rows[0].occurred_at));
    assert!(rows.iter().all(|row| row.actor_user_id == s.actor()));
    Ok(())
}

#[laravel::test]
async fn resource_payloads(app: Application) -> laravel::Result<()> {
    let (s, _) = scene(&app).await?;

    activity::resource_added(&s.ws, s.issue(), s.actor(), 5, "link", "Docs", Some("https://x.test/d")).await?;
    activity::resource_added(&s.ws, s.issue(), s.actor(), 6, "file", "a.pdf", None).await?;
    activity::resource_removed(&s.ws, s.issue(), s.actor(), "link", "Docs").await?;

    let rows = s.rows().await?;
    assert_eq!(kinds(&rows), ["resource_added", "resource_added", "resource_removed"]);
    assert_eq!(
        rows[0].payload,
        Some(json!({
            "resource_id": 5, "resource_type": "link", "resource_name": "Docs", "resource_url": "https://x.test/d",
        }))
    );
    assert_eq!(
        rows[1].payload,
        Some(json!({ "resource_id": 6, "resource_type": "file", "resource_name": "a.pdf" }))
    );
    assert_eq!(
        rows[2].payload,
        Some(json!({ "resource_type": "link", "resource_name": "Docs" }))
    );
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Leaks: names of rows outside the workspace never reach a payload

/// Points the stored issue at rows of other workspaces with raw SQL (the door would refuse): what a
/// row copied from PHP, which never checked, could hold.
async fn corrupt(
    issue_id: u64,
    state: u64,
    project: u64,
    milestone: u64,
    cycle: u64,
    assignee: u64,
) -> laravel::Result<()> {
    db::query!(
        "UPDATE issues SET workflow_state_id = {state}, project_id = {project}, project_milestone_id = {milestone},
         cycle_id = {cycle}, assignee_user_id = {assignee} WHERE id = {issue_id}"
    )
    .update()
    .await?;
    Ok(())
}

#[laravel::test]
async fn leak_activity_records_null_names_for_foreign_references(app: Application) -> laravel::Result<()> {
    let (s, b) = scene(&app).await?;
    let b_project = create!(Project::factory() { workspace: &b.workspace, name: "Secret B", slug: "secret-b" }).await?;
    let b_milestone = create!(ProjectMilestone::factory() { project: &b_project, name: "Hidden" }).await?;
    let b_cycle = create!(Cycle::factory() { team: &b.team, name: "B cycle", number: 9_u32 }).await?;
    let stranger = create!(User::factory() { name: "Stranger" }).await?;
    let issue_id = s.issue().id;

    let issue = s.stored().await?;
    let before = snapshot(&s.ws, &issue).await?;
    corrupt(
        issue_id,
        b.states[3].id,
        b_project.id,
        b_milestone.id,
        b_cycle.id,
        stranger.id,
    )
    .await?;
    let after = s.stored().await?;

    activity::record(&s.ws, &after, &before, s.actor()).await?;

    let rows = s.rows().await?;
    let payload = |kind: &str| {
        rows.iter()
            .find(|row| row.kind == kind)
            .unwrap_or_else(|| panic!("no {kind}: {:?}", kinds(&rows)))
            .payload
            .clone()
            .unwrap()
    };
    assert_eq!(payload("status_changed")["to"], Value::Null);
    assert_eq!(payload("status_changed")["from"]["name"], "Backlog");
    assert_eq!(
        payload("project_set"),
        json!({ "project_id": b_project.id, "project_name": null, "project_slug": null })
    );
    assert_eq!(
        payload("cycle_set"),
        json!({ "cycle_id": b_cycle.id, "cycle_name": null, "cycle_number": null })
    );
    assert_eq!(
        payload("milestone_set"),
        json!({ "milestone_id": b_milestone.id, "milestone_name": null })
    );
    assert_eq!(
        payload("assigned"),
        json!({ "user_id": stranger.id, "user_name": null })
    );

    let stored = serde_json::to_string(&rows)?;
    for secret in ["Secret B", "secret-b", "Hidden", "B cycle", "Stranger"] {
        assert!(!stored.contains(secret), "{secret} leaked into {stored}");
    }
    Ok(())
}

#[laravel::test]
async fn leak_activity_skips_a_label_of_another_workspace(app: Application) -> laravel::Result<()> {
    let (s, b) = scene(&app).await?;
    let b_label = create!(Label::factory() { team: &b.team, name: "b-only" }).await?;
    let issue = s.stored().await?;
    let before = snapshot(&s.ws, &issue).await?;

    let (issue_id, label_id) = (issue.id, b_label.id);
    db::query!("INSERT INTO issue_labels (issue_id, label_id) VALUES ({issue_id}, {label_id})")
        .update()
        .await?;
    activity::record(&s.ws, &issue, &before, s.actor()).await?;

    assert!(s.rows().await?.is_empty(), "PHP skips a label it cannot load");
    let b_rows = b.door().await?.query::<IssueActivity>().get().await?;
    assert!(b_rows.is_empty(), "B's activity is untouched");
    Ok(())
}
