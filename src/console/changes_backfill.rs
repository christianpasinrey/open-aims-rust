use laravel::console::{Console, command};
use laravel::prelude::*;

use crate::modules::changes::sync::backfill;
use crate::modules::github::app;

/// Bring recent pull requests from GitHub, for the change map.
#[command("changes:backfill")]
pub async fn changes_backfill(
    /// Pull requests updated in the last days.
    #[arg(long, value_name = "DAYS", default_value_t = 30, value_parser = clap::value_parser!(i64).range(1..=3650))]
    days: i64,
    console: &mut Console,
) -> laravel::Result<()> {
    if !app::is_configured() {
        return Err(laravel::Error::msg("The GitHub App is not configured on this server."));
    }
    let done = backfill((laravel::now() - days.days()).timestamp()).await?;
    if done.is_empty() {
        console.warn("No workspace has GitHub connected.");
        return Ok(());
    }
    for (account, synced) in done {
        console.line(format!(
            "{account}: {} repositories, {} pull requests.",
            synced.repos, synced.pulls
        ));
    }
    console.info("Done. The queue reads the files of each pull request now.");

    Ok(())
}
