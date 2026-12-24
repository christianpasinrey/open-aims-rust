//! The clients a user has connected, for Settings → Developer: what each one is, and ending them.
//!
//! PHP counts live access tokens, which last a year there. Here an access token lasts an hour and is
//! renewed with its refresh token, so a connection is a **grant**: an authorization whose refresh
//! token is live (there is at most one per authorization code, see `tokens::refresh`).
//!
//! `user_id` is always the authenticated user, never an id taken from input.

use std::collections::{HashMap, HashSet};

use laravel::db;
use laravel::time::Timestamp;

use super::models::{AccessToken, AuthCode, OAuthClient, RefreshToken};
use super::tokens;

pub struct ConnectedClient {
    pub client: OAuthClient,
    /// How many live grants the client holds.
    pub grants: usize,
    pub scope: String,
    pub last_authorised_at: Option<Timestamp>,
    /// Who used the latest grant last; `None` when it sent no user agent, as PHP keeps no metadata.
    pub device: Option<Device>,
}

pub struct Device {
    pub user_agent: String,
    pub ip: Option<String>,
}

/// The user's live grants, latest authorization first.
async fn live_grants(user_id: u64) -> laravel::Result<Vec<RefreshToken>> {
    RefreshToken::query()
        .filter(RefreshToken::user_id.eq(user_id) & RefreshToken::revoked_at.is_null())
        .filter(RefreshToken::expires_at.gt(laravel::now().timestamp()))
        .order_by(RefreshToken::auth_code_id.desc())
        .get()
        .await
}

/// The clients with a live grant of the user, latest authorization first.
pub async fn connected_clients(user_id: u64) -> laravel::Result<Vec<ConnectedClient>> {
    let grants = live_grants(user_id).await?;
    let mut counts: HashMap<&str, usize> = HashMap::new();
    let mut latest = Vec::new();
    for grant in &grants {
        let count = counts.entry(&grant.client_id).or_default();
        if *count == 0 {
            latest.push(grant);
        }
        *count += 1;
    }

    let mut clients = by_id(
        OAuthClient::query()
            .filter(OAuthClient::id.is_in(latest.iter().map(|grant| grant.client_id.clone()).collect::<Vec<_>>()))
            .get()
            .await?,
        |client| client.id.clone(),
    );
    let mut codes = by_id(
        AuthCode::query()
            .filter(AuthCode::id.is_in(latest.iter().map(|grant| grant.auth_code_id).collect::<Vec<_>>()))
            .get()
            .await?,
        |code| code.id,
    );
    let mut access = by_id(
        AccessToken::query()
            .filter(AccessToken::id.is_in(latest.iter().map(|grant| grant.access_token_id).collect::<Vec<_>>()))
            .get()
            .await?,
        |token| token.id,
    );

    Ok(latest
        .into_iter()
        .filter_map(|grant| {
            let client = clients.remove(&grant.client_id)?;
            let device = access.remove(&grant.access_token_id).and_then(|token| {
                Some(Device {
                    user_agent: token.user_agent.filter(|agent| !agent.is_empty())?,
                    ip: token.ip,
                })
            });
            Some(ConnectedClient {
                grants: counts[grant.client_id.as_str()],
                scope: grant.scope.clone(),
                last_authorised_at: codes.remove(&grant.auth_code_id).and_then(|code| code.created_at),
                client,
                device,
            })
        })
        .collect())
}

fn by_id<K: Eq + std::hash::Hash, M>(rows: Vec<M>, id: impl Fn(&M) -> K) -> HashMap<K, M> {
    rows.into_iter().map(|row| (id(&row), row)).collect()
}

/// Ends every grant the user gave `client_id`, unredeemed codes included.
pub async fn disconnect(user_id: u64, client_id: &str) -> laravel::Result<()> {
    db::transaction_with_attempts(tokens::DEADLOCK_ATTEMPTS, async |_| {
        tokens::revoke_client_for_user(user_id, client_id).await
    })
    .await
}

/// Keeps the latest grant of each of the user's clients (of `client_id` alone when given) and ends
/// the older ones.
pub async fn keep_latest(user_id: u64, client_id: Option<&str>) -> laravel::Result<()> {
    db::transaction_with_attempts(tokens::DEADLOCK_ATTEMPTS, async |_| {
        let mut kept = HashSet::new();
        let stale: Vec<u64> = live_grants(user_id)
            .await?
            .into_iter()
            .filter(|grant| client_id.is_none_or(|only| only == grant.client_id))
            .filter(|grant| !kept.insert(grant.client_id.clone()))
            .map(|grant| grant.auth_code_id)
            .collect();
        tokens::revoke_families(&stale).await
    })
    .await
}
