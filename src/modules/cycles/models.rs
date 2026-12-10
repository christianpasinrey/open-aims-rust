use laravel::db::Condition;
use laravel::model::{BelongsTo, Column, Faker, IntoCreate, create, factory, model};
use laravel::time::{Timestamp, ToSpan};

use crate::core::workspace::{Reference, WorkspaceOwned, owned_through};
use crate::modules::teams::models::Team;

/// Owned through its team: the table has no `workspace_id` (PHP does not scope it at all).
#[model]
pub struct Cycle {
    pub id: u64,
    pub team_id: u64,
    pub name: String,
    pub number: u32,
    pub description: Option<String>,
    #[serde(serialize_with = "crate::models::php_date::serialize_required")]
    pub starts_at: Timestamp,
    #[serde(serialize_with = "crate::models::php_date::serialize_required")]
    pub ends_at: Timestamp,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub completed_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "crate::models::php_date::serialize")]
    pub updated_at: Option<Timestamp>,

    #[belongs_to]
    pub team: BelongsTo<Team>,
}

impl WorkspaceOwned for Cycle {
    const WORKSPACE_ID: Option<Column<Self, u64>> = None;
    const REFERENCES: &'static [Reference<Self>] = &[Reference::parent::<Team, _>(Cycle::team_id)];

    fn in_workspace(workspace_id: u64) -> Condition {
        owned_through::<Self, Team>(Cycle::team_id, workspace_id)
    }
}

/// A two-week cycle running now.
#[factory(Cycle)]
pub struct CycleFactory;

impl CycleFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Cycle> {
        let number = fake.unique().number(1..=1_000_000_u32);
        let now = laravel::now();
        create!(Cycle {
            team: Team::factory(),
            name: format!("Cycle {number}"),
            number: number,
            starts_at: now.clone() - 7.days(),
            ends_at: now + 7.days(),
        })
    }
}
