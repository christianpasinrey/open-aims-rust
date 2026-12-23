mod oauth_prune;
mod user_create;

use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule.command("oauth:prune").daily();
}
