use laravel::auth::{Authenticatable, MustVerifyEmail, RememberToken};
use laravel::hash::PasswordHash;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

#[model]
// `MustVerifyEmail` gives the methods PHP's `User` inherits from Laravel's base class; nothing
// requires a verified email (no `RequireVerifiedEmail`), as PHP's model lacks the interface.
#[derive(Authenticatable, MustVerifyEmail)]
pub struct User {
    pub id: u64,
    /// Set for a contact of a client, who only enters the portal and is never a member of a workspace.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<u64>,
    pub name: String,
    pub email: String,
    #[serde(serialize_with = "super::telegram_username::serialize")]
    pub telegram_username: Option<String>,
    #[serde(serialize_with = "super::php_date::serialize")]
    pub email_verified_at: Option<Timestamp>,
    pub github_id: Option<String>,
    pub github_login: Option<String>,
    pub github_avatar_url: Option<String>,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub two_factor_secret: Option<String>,
    #[serde(skip)]
    pub two_factor_recovery_codes: Option<String>,
    #[serde(serialize_with = "super::php_date::serialize")]
    pub two_factor_confirmed_at: Option<Timestamp>,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    #[serde(serialize_with = "super::php_date::serialize")]
    pub created_at: Option<Timestamp>,
    #[serde(serialize_with = "super::php_date::serialize")]
    pub updated_at: Option<Timestamp>,
    /// When the account lost its access. The row stays: comments hang from it.
    #[serde(skip)]
    pub disabled_at: Option<Timestamp>,
}

#[factory(User)]
pub struct UserFactory;

impl UserFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<User> {
        create!(User {
            name: fake.name(),
            email: fake.unique().email(),
            email_verified_at: laravel::now(),
            password: "password",
        })
    }

    pub fn unverified(self) -> Self {
        self.state(|user, _| user.email_verified_at(None::<Timestamp>))
    }
}
