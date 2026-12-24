//! "Sign in with GitHub" and linking a GitHub account, as `GithubOAuthController`.
//!
//! Sign-in only ever finds an account: it never creates users. A user is found by the GitHub id
//! already linked to them, or adopted by the email GitHub has verified as its primary one.

use laravel::auth::Auth;
use laravel::config::Section;
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::github_link::{self, Link};
use crate::actions::github_oauth::{self, Failure, Profile};
use crate::actions::two_factor;
use crate::config::auth::PasswordConfirmation;
use crate::config::services::Github;
use crate::http::handlers::auth::{self, SignIn};
use crate::http::handlers::two_factor_challenge;
use crate::http::middleware::password_confirmation::{is_confirmed, redirect_to_confirmation};
use crate::models::User;

const INTENT: &str = "gh_intent";
const STATE: &str = "gh_state";
const PROFILE_PAGE: &str = "/settings/profile";
const NOT_CONFIGURED: &str = "GitHub OAuth is not configured. Set GITHUB_CLIENT_ID and GITHUB_CLIENT_SECRET in .env.";
const CONFIRM_FIRST: &str = "Confirm your password before connecting a GitHub account.";
const ALREADY_LINKED: &str = "This GitHub account is already linked to another user.";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Intent {
    Login,
    Connect,
}

impl Intent {
    fn as_str(self) -> &'static str {
        match self {
            Self::Login => "login",
            Self::Connect => "connect",
        }
    }

    fn failure_page(self) -> &'static str {
        match self {
            Self::Login => "/login",
            Self::Connect => PROFILE_PAGE,
        }
    }
}

#[laravel::query]
pub struct RedirectQuery {
    intent: Option<String>,
}

pub async fn redirect(
    auth: Auth<User>,
    github: Section<Github>,
    confirmation: Section<PasswordConfirmation>,
    Query(query): Query<RedirectQuery>,
    request: Request,
) -> laravel::Result<Redirect> {
    let Some(client_id) = github.client_id() else {
        return Ok(failure_to("/login", NOT_CONFIGURED));
    };

    let intent = match query.intent.as_deref() {
        Some("connect") => Intent::Connect,
        _ => Intent::Login,
    };
    if intent == Intent::Connect && auth.user().await?.is_none() {
        return Ok(Redirect::to("/login"));
    }
    // Linking adds a way to sign in to the account, so it needs the password again (PHP asks for
    // nothing). The `password.confirm` redirect brings the user back to this URL.
    if intent == Intent::Connect && !is_confirmed(request.session()?, confirmation.timeout_seconds) {
        return Ok(redirect_to_confirmation(&request, request.session()?));
    }

    // A new state for every attempt: the callback is only honoured in the session that started it.
    let state = github_oauth::new_state();
    let Some(url) = github_oauth::authorize_url(client_id, &state)? else {
        return Ok(failure_to("/login", NOT_CONFIGURED));
    };
    let session = request.session()?;
    session.put(INTENT, intent.as_str());
    session.put(STATE, state.as_str());

    Ok(Redirect::to(url))
}

#[laravel::query]
pub struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

pub async fn callback(
    auth: Auth<User>,
    github: Section<Github>,
    confirmation: Section<PasswordConfirmation>,
    Query(query): Query<CallbackQuery>,
    request: Request,
) -> laravel::Result<Redirect> {
    let session = request.session()?;
    let intent = match session.pull::<String>(INTENT).as_deref() {
        Some("connect") => Intent::Connect,
        _ => Intent::Login,
    };
    // Single use: whatever happens next, this state is spent.
    let expected: Option<String> = session.pull(STATE);

    if !github_oauth::state_matches(expected.as_deref(), query.state.as_deref()) {
        return Ok(failure(intent, &Failure::InvalidState.message()));
    }

    // GitHub returns errors as query parameters; their text is only shown for this attempt's state.
    if let Some(error) = query.error.as_deref().filter(|error| !error.is_empty()) {
        let description = query.error_description.as_deref().filter(|text| !text.is_empty());
        return Ok(failure(intent, description.unwrap_or(error)));
    }

    // The confirmation may have lapsed while the visitor was on GitHub.
    if intent == Intent::Connect && auth.user().await?.is_none() {
        return Ok(Redirect::to("/login"));
    }
    if intent == Intent::Connect && !is_confirmed(session, confirmation.timeout_seconds) {
        return Ok(failure(intent, CONFIRM_FIRST));
    }

    let code = query.code.as_deref().unwrap_or_default();
    let profile = if code.is_empty() {
        Err(Failure::Token)
    } else {
        github_oauth::profile(&github, code).await
    };
    let profile = match profile {
        Ok(profile) => profile,
        Err(reason) => return Ok(failure(intent, &reason.message())),
    };

    match intent {
        Intent::Connect => connect(&auth, &profile).await,
        Intent::Login => sign_in(&auth, &request, &profile).await,
    }
}

async fn connect(auth: &Auth<User>, profile: &Profile) -> laravel::Result<Redirect> {
    let Some(user) = auth.user().await? else {
        return Ok(Redirect::to("/login"));
    };

    if !github_link::connect(user.id, &Link::from(profile)).await? {
        return Ok(failure(Intent::Connect, ALREADY_LINKED));
    }

    Ok(Redirect::to(PROFILE_PAGE).with("status", "github-linked"))
}

async fn sign_in(auth: &Auth<User>, request: &Request, profile: &Profile) -> laravel::Result<Redirect> {
    let Some(account) = account_of(profile).await? else {
        return Ok(no_account(profile));
    };

    let user = &account.user;
    if user.disabled_at.is_some() {
        return Ok(no_account(profile));
    }
    let challenged = two_factor::requires_challenge(user);

    // `sign_in` refuses the same case, but with an error meant for the password form; a callback has
    // no form to go back to. Nothing is linked for such an account.
    if challenged && two_factor::secret(user).is_err() {
        return Ok(failure(Intent::Login, two_factor::UNUSABLE));
    }

    // An adoption is written now, or, for an account that must pass the challenge, only once it has.
    let adoption = account.adoption.as_ref();
    if let Some(link) = adoption.filter(|_| !challenged)
        && !github_link::adopt(user.id, link).await?
    {
        return Ok(no_account(profile));
    }

    // The one place a session is established: an account with confirmed two-factor waits for the
    // challenge, GitHub or not. PHP's `Auth::login($user, remember: true)`.
    match auth::sign_in(auth, request, user, true).await? {
        SignIn::Authenticated => Ok(auth::intended_or(request, || Redirect::to("/issues"))),
        SignIn::TwoFactorChallenge => {
            if let Some(link) = adoption {
                github_link::hold_for_challenge(request.session()?, user.id, link);
            }
            Ok(Redirect::route(two_factor_challenge::create, ()))
        }
    }
}

fn no_account(profile: &Profile) -> Redirect {
    let login = profile.login.as_deref().unwrap_or_default();

    failure(
        Intent::Login,
        &format!("No account in this workspace matches GitHub user @{login}. Ask an admin to invite you first."),
    )
}

/// The user a GitHub account signs in as, and the link to write if it was matched by email.
struct Account {
    user: User,
    adoption: Option<Link>,
}

/// The user this GitHub account signs in as, never a new one.
///
/// The account already linked to the GitHub id; else the one whose email is the one GitHub has
/// verified as primary, and only if it is not linked to a GitHub account yet (PHP would relink it)
/// and its own email is verified: anyone can type another person's address in their profile, and
/// must not receive that person's sign-in.
/// Nothing is written here.
async fn account_of(profile: &Profile) -> laravel::Result<Option<Account>> {
    let mut linked = User::query()
        .filter(User::github_id.eq(&profile.id))
        .limit(2)
        .get()
        .await?;
    // `users.github_id` has no unique index: two rows with one id are ambiguous, so nobody signs in.
    if linked.len() > 1 {
        return Ok(None);
    }
    if let Some(user) = linked.pop() {
        return Ok(Some(Account { user, adoption: None }));
    }

    let Some(email) = profile.email.as_deref() else {
        return Ok(None);
    };
    // MySQL's collation already ignores case; the extra check also rules out its accent folding.
    let Some(user) = User::first_where(User::email.eq(email)).await? else {
        return Ok(None);
    };
    if user.github_id.is_some() || user.email_verified_at.is_none() || !user.email.eq_ignore_ascii_case(email) {
        return Ok(None);
    }

    Ok(Some(Account {
        user,
        adoption: Some(Link::from(profile)),
    }))
}

pub async fn disconnect(auth: Auth<User>) -> laravel::Result<Redirect> {
    let Some(user) = auth.user().await? else {
        return Ok(Redirect::to("/login"));
    };

    github_link::disconnect(user.id).await?;

    Ok(Redirect::to(PROFILE_PAGE).with("status", "github-unlinked"))
}

fn failure(intent: Intent, message: &str) -> Redirect {
    failure_to(intent.failure_page(), message)
}

fn failure_to(page: &str, message: &str) -> Redirect {
    Redirect::to(page).with_errors(InvalidInput::new().with("github", message))
}
