use laravel::console::{Console, command};

use crate::oauth::prune::prune;

/// Delete expired OAuth codes and tokens, and registered clients nobody used.
#[command("oauth:prune")]
pub async fn oauth_prune(console: &mut Console) -> laravel::Result<()> {
    let pruned = prune().await?;
    console.info(format!(
        "Pruned {} tokens, {} codes and {} clients.",
        pruned.tokens, pruned.codes, pruned.clients
    ));

    Ok(())
}
