//! The four OAuth tables. Codes and tokens are stored only as the hex SHA-256 of their value.

use laravel::db::Json;
use laravel::model::model;
use laravel::time::Timestamp;

/// A dynamically registered public client. Its id is the UUID it was given at registration.
#[model(table = "oauth_clients")]
pub struct Client {
    pub id: String,
    pub name: String,
    pub redirect_uris: Json<Vec<String>>,
    pub revoked_at: Option<Timestamp>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

/// An authorization code, and the root of the token family issued from it.
#[model(table = "oauth_auth_codes")]
pub struct AuthCode {
    pub id: u64,
    #[serde(skip)]
    pub code_hash: String,
    pub client_id: String,
    pub user_id: u64,
    pub redirect_uri: String,
    pub scope: String,
    #[serde(skip)]
    pub code_challenge: String,
    pub expires_at: Timestamp,
    pub used_at: Option<Timestamp>,
    pub created_at: Option<Timestamp>,
}

#[model(table = "oauth_access_tokens")]
pub struct AccessToken {
    pub id: u64,
    #[serde(skip)]
    pub token_hash: String,
    pub auth_code_id: u64,
    pub client_id: String,
    pub user_id: u64,
    pub scope: String,
    pub user_agent: Option<String>,
    pub ip: Option<String>,
    pub expires_at: Timestamp,
    pub revoked_at: Option<Timestamp>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

#[model(table = "oauth_refresh_tokens")]
pub struct RefreshToken {
    pub id: u64,
    #[serde(skip)]
    pub token_hash: String,
    pub auth_code_id: u64,
    pub access_token_id: u64,
    pub client_id: String,
    pub user_id: u64,
    pub scope: String,
    pub expires_at: Timestamp,
    pub revoked_at: Option<Timestamp>,
    pub created_at: Option<Timestamp>,
}

impl Client {
    pub fn is_active(&self) -> bool {
        self.revoked_at.is_none()
    }
}
