# Parity matrix: open-aims (PHP) to open-aims-rust

Definition of done for the port. Every row was derived from the PHP code, not from memory.

- PHP source: repo `open-aims`, commit `7076386` (Laravel 13, PHP 8.4). Read-only; route table from `php artisan route:list --json`.
- Rust baseline: this repo at the Phase 0 close-out (`feat/phase-0-task-13`, 2026-12-11). The Summary table and the test total are recomputed from the Status columns by `tools/reference/parity-check.sh --write`; per-row text is maintained by hand and may name earlier commits.
- Status values, exactly one per row: `done` (implemented in Rust and covered by a test), `partial` (see Notes for what is missing), `todo`, `n/a` (with the reason; deviations are those in `docs/framework-notes.md`, "Deliberate deviations from the PHP app").
- `⚠` in Notes marks something a porter must know (public endpoint, scope bypass, raw SQL, N+1, a PHP bug). File and line refer to the PHP app unless stated.
- When unsure the status is `todo`. `Phase` columns use the numbering of section 9.
- The status of a Rust test case is not re-run here: "covered by a test" was decided by reading the test names in `tests/*.rs` and the oauth unit tests.
- Regenerate the mechanical counts with `tools/reference/parity-check.sh`.

## 1. Routes

Two numbers must reconcile with `route:list`:

- PHP `php artisan route:list --json` returns **157** entries. The rows below add up to 157 (per module, in the sub-headings). `route:list` merges `GET|HEAD` into one entry and lists the three `Route::redirect` routes (`dashboard`, `settings`, `settings/github`) once with all seven methods, so the number of distinct `(method, URI)` pairs is higher: 169 excluding `HEAD` and `OPTIONS`, 241 counting every listed method. This document tracks the 157 entries.
- Rust `~/.laravel/bin/laravel route:list --json` (run at `01811f6`) lists **21** routes; Task 1.1 adds 7 (28 on `feat/phase-1-task-1`), one per PHP entry of section 1.1 it ports. Task 1.2 adds 12 more, likewise (41 on `feat/phase-1-task-2` after merging Task 7). At `01811f6`, 15 of them correspond to the 16 PHP entries marked `done`/`partial` (the single `GET|PUT|PATCH|DELETE /mcp` 405 row covers PHP's separate `GET /mcp` and `DELETE /mcp`); the other 6 are Rust-only (1.15). `/up` is registered by `.health("/up")` and does not appear in the Rust listing.
- Vendor routes the app really exposes are included: Fortify (features enabled in `config/fortify.php`: reset passwords, email verification, two-factor with `confirm` and `confirmPassword`; **registration is not enabled**, so there is no `/register`), Passport (authorize, token, device flow, transient token refresh), laravel/mcp (`/mcp`, `.well-known/*`, `/oauth/register`), `/up` and the local-disk `storage/{path}` pair.
- Telegram has no routes of its own: it is configured through `PATCH /workspace/{slug}` and `PATCH /settings/profile` (section 6.3).
- Comments and issue relations have no web route: they are written only by MCP tools (section 3); the web app only reads them on the issue detail page (`comments` and `relations` props). Subscriptions are read by nothing at all: `Issue::subscriptions()` is declared and no code calls it (checked against PHP at `7076386`).
- "Returns" is read from the controller method body (Inertia component, JSON, redirect). Middleware is as printed by `route:list` (`web` and `api` are groups).
### 1.1 Auth (25)

| Method | URI | Name | Handler | Middleware | Returns | Phase | Status | Notes |
|---|---|---|---|---|---|---|---|---|
| POST | `/email/verification-notification` | verification.send | `Laravel\Fortify\EmailVerificationNotificationController@store` | web,auth:web,throttle:6,1 | redirect (Fortify) | P1 | done | `email_verification::resend`, `Authenticate` + `Throttle::per_minute(6)`; sends the mail synchronously, as PHP. Inert in practice: `User` is not `MustVerifyEmail`, so `verified` never blocks anyone. `sends_verification_notification`, `does_not_send_verification_notification_if_email_is_verified`. |
| GET | `/email/verify/{id}/{hash}` | verification.verify | `Laravel\Fortify\VerifyEmailController@__invoke` | web,auth:web,signed,throttle:6,1 | redirect (Fortify) | P1 | done | `email_verification::verify` (framework `EmailVerification`), `Authenticate` + `ValidateSignature` + `Throttle::per_minute(6)`; redirects to the intended URL or `/dashboard?verified=1`. Rust signs its own links (PHP links do not verify here). `email_can_be_verified`, `tampered_verification_link_is_refused`, `expired_verification_link_is_refused`. |
| GET | `/email/verify` | verification.notice | `Laravel\Fortify\EmailVerificationPromptController@__invoke` | web,auth:web | Inertia `auth/VerifyEmail` | P1 | done | `email_verification::notice`; a verified user goes to the intended URL or `/dashboard`. `verify_email_page_matches_php_fixture`. |
| GET | `/forgot-password` | password.request | `Laravel\Fortify\PasswordResetLinkController@create` | web,guest:web | Inertia `auth/ForgotPassword` | P1 | done | `password_reset_link::create`. `forgot_password_page_matches_php_fixture`. |
| POST | `/forgot-password` | password.email | `Laravel\Fortify\PasswordResetLinkController@store` | web,guest:web | redirect (Fortify) | P1 | done | `password_reset_link::store`. ⚠ As PHP, an unknown email gets the `email` error "We can't find a user with that email address." (reveals accounts; framework-notes "PHP quirks carried over"). One link a minute per account, 200 ms timebox, mail sent synchronously. `unknown_email_gets_the_php_validation_error`, `reset_link_requests_are_throttled_for_60_seconds`. |
| GET | `/gh/callback` | oauth.github.callback | `Http\Controllers\Auth\GithubOAuthController@callback` | web | redirect | P1 | done | `github_oauth::callback` -> `auth::sign_in` (the one session-establishing function). ⚠ Deviations: confirmed two-factor now passes the challenge on GitHub sign-in (PHP skipped it); connect needs a recent password confirmation (start and callback; PHP asks nothing); adoption of a 2FA account is written only after the challenge passes; `Login.vue` never shows `errors.github` (inherited), so failures are silent in the browser; `state` checked per attempt, single use, constant time, before any `error=` text is shown; email adoption only for an account with no GitHub link yet. PHP already requires the verified primary email. Never creates users. `tests/github_oauth.rs`, framework-notes "GitHub sign-in (Task 1.3)". |
| DELETE | `/gh/disconnect` | oauth.github.disconnect | `Http\Controllers\Auth\GithubOAuthController@disconnect` | web,auth | redirect | P1 | done | `github_oauth::disconnect`, behind `Authenticate`; nulls the three columns, `status=github-unlinked`, lands on `/settings/profile` (Phase 6: a 404 page until then). `disconnect_*` tests. |
| GET | `/gh/redirect` | oauth.github.redirect | `Http\Controllers\Auth\GithubOAuthController@redirect` | web | redirect | P1 | done | `github_oauth::redirect`; connect intent needs a recent password confirmation (deviation); stores `gh_intent` and a fresh `gh_state`; authorize URL on `APP_URL` (never the request host). Fixture `github-oauth-redirect.json`. |
| GET | `/login` | login | `Laravel\Fortify\AuthenticatedSessionController@create` | web,guest:web | Inertia `auth/Login` | - | done | `auth::create`; `login_page_renders_the_vue_login_component`. |
| POST | `/login` | login.store | `Laravel\Fortify\AuthenticatedSessionController@store` | web,guest:web,throttle:login | redirect (Fortify) | P1 | partial | `auth::store` + `auth::sign_in` (the one place that logs a verified user in or starts the two-factor challenge). Two-factor branch done: a confirmed-2FA user gets `login.id`/`login.remember` in the session and `/two-factor-challenge` (JSON `{"two_factor": true}`, else `{"two_factor": false}`), an undecryptable secret fails closed. Still differs: throttle is token-bucket not fixed window, empty-field requests not counted, no password rehash (all in framework-notes). `users_with_two_factor_enabled_are_redirected_to_two_factor_challenge`, `two_factor_login_requires_the_code`, `unconfirmed_two_factor_does_not_challenge`, `undecryptable_two_factor_secret_fails_closed`. |
| POST | `/logout` | logout | `Laravel\Fortify\AuthenticatedSessionController@destroy` | web,auth:web | redirect (Fortify) | - | done | `auth::destroy`; `logout_ends_the_session`. |
| GET | `/reset-password/{token}` | password.reset | `Laravel\Fortify\NewPasswordController@create` | web,guest:web | Inertia `auth/ResetPassword` | P1 | done | `new_password::create`. `reset_password_page_matches_php_fixture`. |
| POST | `/reset-password` | password.update | `Laravel\Fortify\NewPasswordController@store` | web,guest:web | redirect (Fortify) | P1 | partial | `new_password::store` over `password_reset_tokens` (bcrypt token, 60 min, single use), then the password rules, then `/login` with status. Differs: ends the user's other sessions (framework guard), `uncompromised` missing in production (framework-notes deviations). `password_can_be_reset_with_valid_token` and the security tests in `tests/password_reset.rs`. |
| GET | `/two-factor-challenge` | two-factor.login | `Laravel\Fortify\TwoFactorAuthenticatedSessionController@create` | web,guest:web | Inertia `auth/TwoFactorChallenge` | P1 | done | `two_factor_challenge::create`, `RedirectIfAuthenticated`; no pending login (or its user gone) redirects to `/login`. `two_factor_challenge_can_be_rendered` (fixture), `challenge_without_a_pending_login_redirects_to_login`. |
| POST | `/two-factor-challenge` | two-factor.login.store | `Laravel\Fortify\TwoFactorAuthenticatedSessionController@store` | web,guest:web,throttle:two-factor | JSON / redirect (Fortify) | P1 | done | `two_factor_challenge::store`: recovery code first, then TOTP, as Fortify; failure keeps the pending login and redirects to the challenge with the error on `code` or `recovery_code` (JSON 422); success logs in with the remembered flag, intended URL (same-origin rule) else `/dashboard` (JSON 204). Limiter in the handler (token bucket). Deviations: replay key per secret, atomic recovery-code swap (framework-notes). `code_completes_the_login`, `totp_code_cannot_be_replayed`, `totp_code_outside_the_window_is_refused`, `recovery_code_is_single_use_and_replaced`, `challenge_is_rate_limited`, `remember_me_is_honoured_after_the_challenge`, `intended_url_survives_the_challenge`, `challenge_answers_json`. |
| GET | `/user/confirm-password` | password.confirm | `Laravel\Fortify\ConfirmablePasswordController@show` | web,auth:web | Inertia `auth/ConfirmPassword` | P1 | done | `confirmable_password::create`. `confirm_password_screen_can_be_rendered`, `confirm_password_page_matches_the_php_props`. |
| POST | `/user/confirm-password` | password.confirm.store | `Laravel\Fortify\ConfirmablePasswordController@store` | web,auth:web | JSON / redirect (Fortify) | P1 | done | `confirmable_password::store`: `hash::check` without rehash, stores `auth.password_confirmed_at`, intended URL else `/dashboard` (JSON 201 `""`), wrong password back with `password` error (JSON 422). Deviation: a 5/min limiter per user (any address) that PHP lacks. `confirming_stores_the_time_and_returns_to_the_intended_page`, `wrong_password_is_not_confirmed`, `password_confirmation_is_rate_limited`, `confirming_never_rehashes_the_password`. |
| GET | `/user/confirmed-password-status` | password.confirmation | `Laravel\Fortify\ConfirmedPasswordStatusController@show` | web,auth:web | JSON / redirect (Fortify) | P1 | done | `confirmed_password_status::show`: `{confirmed}`, `X-Retry-After` when confirmed, `seconds` query. `confirmed_password_status_reports_the_confirmation`. |
| POST | `/user/confirmed-two-factor-authentication` | two-factor.confirm | `Laravel\Fortify\ConfirmedTwoFactorAuthenticationController@store` | web,auth:web,password.confirm | JSON / redirect (Fortify) | P1 | done | `confirmed_two_factor_authentication::store`; wrong code in error bag `confirmTwoFactorAuthentication` on `code` (JSON 422). `confirming_two_factor_needs_a_valid_code`, `confirmation_errors_reach_the_page_in_their_error_bag`. |
| DELETE | `/user/two-factor-authentication` | two-factor.disable | `Laravel\Fortify\TwoFactorAuthenticationController@destroy` | web,auth:web,password.confirm | JSON / redirect (Fortify) | P1 | done | `two_factor_authentication::destroy`. `disabling_two_factor_clears_all_three_columns`. |
| POST | `/user/two-factor-authentication` | two-factor.enable | `Laravel\Fortify\TwoFactorAuthenticationController@store` | web,auth:web,password.confirm | JSON / redirect (Fortify) | P1 | done | `two_factor_authentication::store` (`force` honoured); secret and codes encrypted with the app key. `enabling_generates_a_secret_and_eight_recovery_codes`, `two_factor_secrets_are_encrypted_at_rest`. |
| GET | `/user/two-factor-qr-code` | two-factor.qr-code | `Laravel\Fortify\TwoFactorQrCodeController@show` | web,auth:web,password.confirm | JSON / redirect (Fortify) | P1 | done | `two_factor_qr_code::show`: `{svg, url}`, `[]` when off. Same otpauth URL; SVG markup differs (deviation). `qr_code_and_secret_key_describe_the_secret`, `json_shapes_match_the_php_reference`. |
| GET | `/user/two-factor-recovery-codes` | two-factor.recovery-codes | `Laravel\Fortify\RecoveryCodeController@index` | web,auth:web,password.confirm | JSON / redirect (Fortify) | P1 | done | `recovery_codes::index`; `[]` when off. `recovery_codes_can_be_listed_and_regenerated`. |
| POST | `/user/two-factor-recovery-codes` | two-factor.regenerate-recovery-codes | `Laravel\Fortify\RecoveryCodeController@store` | web,auth:web,password.confirm | JSON / redirect (Fortify) | P1 | done | `recovery_codes::store`. `recovery_codes_can_be_listed_and_regenerated`. |
| GET | `/user/two-factor-secret-key` | two-factor.secret-key | `Laravel\Fortify\TwoFactorSecretKeyController@show` | web,auth:web,password.confirm | JSON / redirect (Fortify) | P1 | done | `two_factor_secret_key::show`: `{secretKey}`, 404 "Two factor authentication has not been enabled." when off. `secret_endpoints_answer_like_fortify_when_two_factor_is_off`. |

### 1.2 Settings (15)

| Method | URI | Name | Handler | Middleware | Returns | Phase | Status | Notes |
|---|---|---|---|---|---|---|---|---|
| GET | `/settings/appearance` | appearance.edit | `Inertia\Controller` | web,auth,verified | Inertia `settings/Appearance` | P6 | todo |  |
| POST | `/settings/developer/clients/dedupe` | settings.developer.dedupe | `Http\Controllers\Settings\DeveloperController@keepLatestPerClient` | web,auth,verified | redirect | P6 | todo | ⚠ Raw `DB::table` updates on oauth tables (DeveloperController.php:177-192), scoped by user id. |
| POST | `/settings/developer/clients/{clientId}/keep-latest` | settings.developer.client.keep-latest | `Http\Controllers\Settings\DeveloperController@keepLatestForClient` | web,auth,verified | redirect | P6 | todo | ⚠ Raw `DB::table` revoke (DeveloperController.php:148-159), scoped by user id. |
| DELETE | `/settings/developer/clients/{clientId}` | settings.developer.client.revoke | `Http\Controllers\Settings\DeveloperController@revokeClient` | web,auth,verified | redirect | P6 | todo | ⚠ Raw `DB::table` revoke (DeveloperController.php:118-124), scoped by user id. |
| DELETE | `/settings/developer/tokens/{tokenId}` | settings.developer.tokens.destroy | `Http\Controllers\Settings\PersonalTokenController@destroy` | web,auth,verified | 204 | P6 | todo |  |
| GET | `/settings/developer/tokens` | settings.developer.tokens.index | `Http\Controllers\Settings\PersonalTokenController@index` | web,auth,verified | JSON | P6 | todo |  |
| POST | `/settings/developer/tokens` | settings.developer.tokens.store | `Http\Controllers\Settings\PersonalTokenController@store` | web,auth,verified,throttle:10,1 | JSON | P6 | todo |  |
| GET | `/settings/developer` | settings.developer | `Http\Controllers\Settings\DeveloperController@show` | web,auth,verified | Inertia `settings/Developer` | P6 | todo | ⚠ Raw `DB::table` on `oauth_access_tokens`/`oauth_clients`/`oauth_client_metadata` (DeveloperController.php:37), scoped by user id. |
| GET\|POST\|PUT\|PATCH\|DELETE\|OPTIONS | `/settings/github` | settings.github | `RedirectController` | web,auth,verified | redirect | P6 | todo |  |
| PUT | `/settings/password` | user-password.update | `Http\Controllers\Settings\SecurityController@update` | web,auth,verified,throttle:6,1 | redirect | P6 | todo |  |
| DELETE | `/settings/profile` | profile.destroy | `Http\Controllers\Settings\ProfileController@destroy` | web,auth,verified | redirect | P6 | todo |  |
| GET | `/settings/profile` | profile.edit | `Http\Controllers\Settings\ProfileController@edit` | web,auth | Inertia `settings/Profile` | P6 | todo | Behind `auth` only, not `verified` (routes/settings.php:9-12). `verified` is a no-op anyway: `User` does not implement `MustVerifyEmail` (app/Models/User.php:18). |
| PATCH | `/settings/profile` | profile.update | `Http\Controllers\Settings\ProfileController@update` | web,auth | redirect | P6 | todo | Behind `auth` only (routes/settings.php:9-12). |
| GET | `/settings/security` | security.edit | `Http\Controllers\Settings\SecurityController@edit` | web,auth,verified,password.confirm | Inertia `settings/Security` | P6 | todo | Needs `password.confirm` (Fortify `confirmPassword` option); the 2FA state props only exist when the feature is on. |
| GET\|POST\|PUT\|PATCH\|DELETE\|OPTIONS | `/settings` |  | `RedirectController` | web,auth | redirect | P6 | todo |  |

### 1.3 Workspaces (18)

| Method | URI | Name | Handler | Middleware | Returns | Phase | Status | Notes |
|---|---|---|---|---|---|---|---|---|
| GET | `/invitations/pending` | invitations.pending | `Workspaces\InvitationInboxController@pending` | web,auth,verified | JSON | P1 | done | ⚠ Cross-workspace by design: all pending invitations for the caller email (case-insensitive raw `LOWER(email)`, InvitationInboxController.php:25). Replayed against `invitations-calls.json` (`tests/workspace_invitations.rs::the_routes_answer_like_php`). Door `pending_invitations`; no workspace needed. Deviation: empty for an unverified email. |
| POST | `/invitations/{id}/accept` | invitations.inbox.accept | `Workspaces\InvitationInboxController@accept` | web,auth,verified | redirect | P1 | done | Replayed against `invitations-calls.json` (`tests/workspace_invitations.rs::the_routes_answer_like_php`). Door `accept_invitation(Id)`; the session workspace does not change (PHP only goes back). Deviation: every refusal is 404 (PHP: 403 for someone else's), unverified email refused. |
| POST | `/invitations/{id}/decline` | invitations.inbox.decline | `Workspaces\InvitationInboxController@decline` | web,auth,verified | redirect | P1 | done | Replayed against `invitations-calls.json` (`tests/workspace_invitations.rs::the_routes_answer_like_php`). Same refusals as accept. |
| GET | `/invite/{token}` | invitations.accept.show | `Workspaces\InvitationAcceptController@show` | web,throttle:10,1 | Inertia `auth/AcceptInvitation` | P1 | done | ⚠ Guest route (throttle 10/min). Reveals invited email, workspace name and whether an account exists (InvitationAcceptController.php:27-35). Replayed against `invitations-calls.json` (`tests/workspace_invitations.rs::the_routes_answer_like_php`). Page matches `inertia-accept-invitation*.json`. `Referrer-Policy: same-origin` added (token in the path). Throttle 10/min, one counter with the POST. |
| POST | `/invite/{token}` | invitations.accept | `Workspaces\InvitationAcceptController@accept` | web,throttle:10,1 | redirect | P1 | done | ⚠ Guest route; may create a user and log them in; raw `LOWER(email)` lookups (InvitationAcceptController.php:48). Replayed against `invitations-calls.json` (`tests/workspace_invitations.rs::the_routes_answer_like_php`). Door `accept_invitation(Token)`; a new account takes the invitation's email (a posted one is ignored), `email_verified_at` now, one transaction, signed in through `auth::sign_in`. Also in the per-address guest-POST bucket. |
| GET | `/onboarding` | onboarding | `Workspaces\OnboardingController@index` | web,auth,verified | Inertia `workspace/Onboarding` | P1 | done | `workspaces::onboarding`; page props equal fixture `inertia-onboarding.json` (a user with no workspace). `onboarding_matches_the_php_contract`, `onboarding_renders_for_a_user_with_a_workspace_too`. |
| POST | `/workspace/invitations` | workspace.invitations.store | `Workspaces\InvitationWriteController@store` | web,auth,verified | redirect | P1 | done | Replayed against `invitations-calls.json` (`tests/workspace_invitations.rs::the_routes_answer_like_php`). Door `ws.invite`; role checked before the body, as PHP; mail queued (PHP's notification is `ShouldQueue`). Close-out: two invites of one new address at once deadlocked (500); the request's transaction now retries (`transaction_with_attempts(3)`) and the loser re-issues the winner's invitation, as a sequential re-invite (`real_server.rs::concurrent_invites_of_one_address_never_fail`). |
| GET | `/workspace/members` | workspace.members | `Workspaces\WorkspaceMembersPageController@index` | web,auth,verified | Inertia `workspace/Members` / JSON | P1 | done | `workspaces::members`: the Inertia page (fixture `inertia-workspace-members.json`) or, for `?json=1` / `Accept: application/json` without `X-Inertia`, `{data: [{id, name, email}]}` ordered by name (fixture `workspace-members-json.json`). Only `id/name/email` of each user. With no workspace and JSON: `{data: []}`. `members_matches_the_php_contract`, `members_json_matches_the_php_contract`, `members_inertia_request_that_accepts_json_gets_the_page`, `leak_workspace_members_and_settings`. |
| POST | `/workspace/requests/{id}/approve` | workspace.requests.approve | `Workspaces\JoinRequestController@approve` | web,auth,verified | redirect | P1 | done | Replayed against `invitations-calls.json` (`tests/workspace_invitations.rs::the_routes_answer_like_php`). Request looked up in the current workspace only (deviation: another workspace's id is 404, PHP 403). |
| POST | `/workspace/requests/{id}/reject` | workspace.requests.reject | `Workspaces\JoinRequestController@reject` | web,auth,verified | redirect | P1 | done | Replayed against `invitations-calls.json` (`tests/workspace_invitations.rs::the_routes_answer_like_php`). As approve. |
| GET | `/workspace/requests` | workspace.requests.index | `Workspaces\JoinRequestController@index` | web,auth,verified | JSON | P1 | done | Replayed against `invitations-calls.json` (`tests/workspace_invitations.rs::the_routes_answer_like_php`). |
| GET | `/workspace/settings` | workspace.settings | `Workspaces\WorkspaceSettingsController@index` | web,auth,verified | Inertia `workspace/Settings` | P1 | done | `workspaces::settings`; props equal fixture `inertia-workspace-settings.json`; `telegram.enabled` follows PHP's `(bool)`. `settings_matches_the_php_contract`, `settings_shows_telegram_and_the_color_as_php_reads_them`, `leak_workspace_members_and_settings`. |
| POST | `/workspace/switch` | workspace.switch | `Workspaces\WorkspaceWriteController@switch` | web,auth,verified | redirect | P1 | done | `workspaces::switch`: slug from the query string, else the body; sets `current_workspace_id`, redirects to the intended URL else `/issues`. Deviation: a workspace the user is not in answers `404` like an unknown slug (PHP: `403`, which reveals the slug exists). Replay cases `switch_*`, `switching_only_reaches_workspaces_the_user_belongs_to`, `switching_returns_to_the_page_the_guest_asked_for`, `leak_workspace_switch`. |
| GET | `/workspace/users/search` | workspace.users.search | `Workspaces\WorkspaceUserSearchController@index` | web,auth,verified | JSON | P1 | done | ⚠ Owner/admin only, but searches ALL users of the instance by name/email, excluding current members (WorkspaceUserSearchController.php:42-47): a cross-tenant user directory. Replayed against `invitations-calls.json` (`tests/workspace_invitations.rs::the_routes_answer_like_php`). Door `users_to_invite`. |
| PATCH | `/workspace/{slug}` | workspace.update | `Workspaces\WorkspaceWriteController@update` | web,auth,verified | redirect | P1 | done | `workspaces::update` with `ws.update_workspace_with`: only `name` and the `settings` keys `color`, `telegram.enabled`, `telegram.chat_id` change, merged into the locked row; slug, owner, id and policy cannot change through any input. Order as PHP: unknown slug `404`, member who is not owner/admin `403` (before validation), then the rules. Deviation: another tenant's slug is `404` (PHP: `403`). An emptied `settings` is stored as `[]`, as PHP. Replay cases `update_*`, `editing_*` tests, `leak_workspace_update`. |
| GET | `/workspaces/search` | workspaces.search | `Workspaces\WorkspaceDiscoveryController@search` | web,auth,verified | JSON | P1 | done | ⚠ Lists every workspace with join_policy open/request from all tenants, by name/slug (WorkspaceDiscoveryController.php:88-95), up to 10. Discovery by design. Replayed against `invitations-calls.json` (`tests/workspace_invitations.rs::the_routes_answer_like_php`). Door `discover_workspaces`. |
| POST | `/workspaces/{slug}/join` | workspaces.join | `Workspaces\WorkspaceDiscoveryController@join` | web,auth,verified | redirect | P1 | done | ⚠ `join_policy=open` creates a `member` row with no approval (WorkspaceDiscoveryController.php:41-48). Replayed against `invitations-calls.json` (`tests/workspace_invitations.rs::the_routes_answer_like_php`). Door `join_workspace`; sets the session workspace for a member, mails owners and admins for `request`. |
| POST | `/workspaces` | workspaces.store | `Workspaces\WorkspaceWriteController@store` | web,auth,verified | redirect | P1 | done | `workspaces::store`: validation, the 10-owned-workspaces limit, `create_workspace` (creator is `owner`, PHP's slug), session key, redirect to `/issues`. The first team and its six workflow states are created in the same transaction (`teams::provisioner`), so a failure rolls the workspace and membership back. Deviation: a null or empty `team_name`/`team_key` counts as not sent (PHP 422s the form's own payload; framework-notes). Replay cases `store_*`, `creating_a_workspace_makes_the_creator_its_owner`, `two_workspaces_with_the_same_name_get_different_slugs`, `a_user_with_too_many_workspaces_cannot_create_another`. |

### 1.4 Teams (12)

| Method | URI | Name | Handler | Middleware | Returns | Phase | Status | Notes |
|---|---|---|---|---|---|---|---|---|
| GET | `/labels/{id}/preview` | labels.preview | `Teams\LabelPreviewController@show` | web,auth,verified | JSON | P1 | done | ⚠ PHP answers 500 (counts from table `issue_label`, LabelPreviewController.php:34). Ported working: `issues.total` = the label's live issues of the workspace (the labels page's `issues_count`). Hand-written fixture `tests/fixtures/handwritten/label-preview.json` (`the_preview_answers_the_handwritten_contract`); PHP's 500 is recorded in `labels-calls.json`. Leak: `leak_label_routes`, `leak_label_preview_and_delete_with_a_corrupt_issue_label`. |
| DELETE | `/labels/{id}` | labels.destroy | `Teams\LabelWriteController@destroy` | web,auth,verified | redirect | P1 | done | `labels-calls.json` (`the_label_requests_answer_like_php`). Hard delete through `ws.force_delete`; `issue_labels` and `project_labels` rows cascade (`deleting_a_label_a_project_uses_cascades_its_project_labels`); a corrupt cross-workspace row refuses the delete (`leak_label_delete_with_a_corrupt_project_label`). |
| PATCH | `/labels/{id}` | labels.update | `Teams\LabelWriteController@update` | web,auth,verified | redirect | P1 | done | `labels-calls.json`. Renaming onto a taken name is a validation error on `name` (PHP: 500 from the unique index): deliberate deviation, see framework-notes. |
| GET | `/teams/{key}/labels` | teams.labels.index | `Teams\LabelWriteController@index` | web,auth,verified | Inertia `teams/Labels` | P1 | done | `the_labels_page_matches_the_php_contract` against `inertia-team-labels.json`. |
| POST | `/teams/{key}/labels` | teams.labels.store | `Teams\LabelWriteController@store` | web,auth,verified | JSON / redirect | P1 | done | `labels-calls.json`: 201 JSON `{id, team_id, name, color}` for JSON requests, redirect back otherwise; `firstOrCreate` on (team, name), case-insensitive. Close-out: one transaction that locks the team row, the insert in a savepoint, a unique-key refusal read back: concurrent creates of one name all answer the label (PHP: the losers 500; `real_server.rs::web_quick_creates_of_one_name_all_answer_the_one_label`). |
| DELETE | `/teams/{key}/members/{userId}` | teams.members.destroy | `Teams\TeamMemberWriteController@destroy` | web,auth,verified | redirect | P1 | done | Owner/admin only; removing a non-member, the last member or yourself is a no-op, as PHP. Replayed against PHP in `tests/teams.rs` (`the_write_routes_answer_like_php`, `the_write_routes_by_role_follow_php`), leak tests in `tests/leaks.rs`. |
| GET | `/teams/{key}/members` | teams.members | `Teams\TeamMemberListController@index` | web,auth,verified | Inertia `teams/Members` | P1 | done | No role check (as PHP); rows in `user_id` order. Fixtures `inertia-teams-members*.json`. |
| POST | `/teams/{key}/members` | teams.members.store | `Teams\TeamMemberWriteController@store` | web,auth,verified | redirect | P1 | done | Owner/admin only; `firstOrCreate` keeps the first role; user must be in the workspace (422 on `user_id`). Replayed against PHP in `tests/teams.rs` (`the_write_routes_answer_like_php`, `the_write_routes_by_role_follow_php`), leak tests in `tests/leaks.rs`. |
| GET | `/teams/{key}/settings` | teams.settings | `Teams\TeamSettingsController@index` | web,auth,verified | Inertia `teams/Settings` | P1 | done | No role check (as PHP). Fixture `inertia-teams-settings.json`. |
| PATCH | `/teams/{key}` | teams.update | `Teams\TeamWriteController@update` | web,auth,verified | redirect | P1 | done | ⚠ PHP quirk kept: no role check, any member (a guest too) edits the team, GitHub repo included; the key never changes. Deviation: `color: null` is a 422 (PHP 500). Replayed against PHP in `tests/teams.rs` (`the_write_routes_answer_like_php`, `the_write_routes_by_role_follow_php`), leak tests in `tests/leaks.rs`. |
| POST | `/teams` | teams.store | `Teams\TeamWriteController@store` | web,auth,verified | redirect | P1 | done | Owner/admin only; a key colliding after normalising is a 422 (PHP 500); key normalised, unique per workspace; team + 6 states in one transaction (`create_team`). Replayed against PHP in `tests/teams.rs` (`the_write_routes_answer_like_php`, `the_write_routes_by_role_follow_php`), leak tests in `tests/leaks.rs`. |
| GET | `/workspace/teams` | workspace.teams | `Teams\TeamListController@index` | web,auth,verified | Inertia `workspace/Teams` / JSON | P1 | done | Returns Inertia `workspace/Teams` (`currentRole` only) or JSON when `?json=1` / `wantsJson` (TeamListController.php:~25-60).  Fixtures `inertia-workspace-teams*.json`, `teams-json.json`. |

### 1.5 Issues (11)

| Method | URI | Name | Handler | Middleware | Returns | Phase | Status | Notes |
|---|---|---|---|---|---|---|---|---|
| GET | `/inbox` | inbox.index | `Issues\InboxController@index` | web,auth,verified | Inertia `inbox/Index` | P2 | done | Replayed against `inertia-inbox.json`, `inertia-inbox-preview.json` and `inbox-cases.json` (`tests/inbox.rs`); fixed query count (`tests/inbox_queries.rs`); leaks in `tests/leaks.rs` (`inbox_and_raw_plans`). Deviation: a user is named only while a member of the workspace (PHP names any user); `?preview=` is read as PHP does after `TrimStrings` (trimmed, array is null). |
| POST | `/issues/{identifier}/archive` | issues.archive | `Issues\IssueWriteController@archive` | web,auth,verified | redirect | P2 | done | guests may write (PHP quirk, D1). `tests/issues_write.rs` |
| DELETE | `/issues/{identifier}/resources/{id}` | issues.resources.destroy | `Issues\IssueResourceController@destroy` | web,auth,verified | redirect | P2 | done | Replayed against `issues-resources.json` (`tests/issues_resources.rs`). Removes the media rows and their files with the resource (a file that cannot be removed is logged, not a 500). Any member may, a guest too (D1). A resource of another issue or workspace is 404 "Resource not found." |
| POST | `/issues/{identifier}/resources` | issues.resources.store | `Issues\IssueResourceController@store` | web,auth,verified | redirect | P2 | done | Replayed against `issues-resources.json`. Route upload limit 26 MB (PHP: 25 MB rule). Deviations in framework-notes "Task 2.4": executable uploads stored as `bin` (D10), `url` accepts http/https only, 10-25 MB files accepted (PHP 500s above 10 MB), a file name over 255 characters is a 422. Close-out cases from PHP: `filename=""` is "The file field is required." and Windows-1252 text is stored as `txt`/`csv`, as PHP (review 2.4 M7, M4). |
| GET | `/issues/{identifier}/preview` | issues.preview | `Issues\IssuePreviewController@show` | web,auth,verified | JSON | P2 | done | `src/modules/issues/preview.rs`; `tests/issues_show.rs`, `issues-preview.json`. A user is shown only while a member of the workspace (Task 2.3 deviation). |
| POST | `/issues/{identifier}/unarchive` | issues.unarchive | `Issues\IssueWriteController@unarchive` | web,auth,verified | redirect | P2 | done | `tests/issues_write.rs` |
| DELETE | `/issues/{identifier}` | issues.destroy | `Issues\IssueWriteController@destroy` | web,auth,verified | redirect | P2 | done | soft delete, no activity, as PHP. `tests/issues_write.rs` |
| GET | `/issues/{identifier}` | issues.show | `Issues\IssueDetailController@show` | web,auth,verified | Inertia `issues/Show` | P2 | done | `src/modules/issues/detail.rs`; the page matches `inertia-issues-show*.json` (whole document, key order). Deviations D5, D6, members-only users; GitHub props wait for Phase 5. 32 queries for a fully filled issue, constant in the number of rows. |
| PATCH | `/issues/{identifier}` | issues.update | `Issues\IssueWriteController@update` | web,auth,verified | redirect | P2 | done | D2, D4, D13 (state of another team: 422 "Invalid state for this team."). `tests/issues_write.rs` |
| GET | `/issues` | issues.index | `Issues\IssueListController@index` | web,auth,verified | Inertia `issues/Index` | P2 | done | Task 7: `src/modules/issues/handlers.rs` (`Authenticate` + `resolve_workspace`; `verified` not ported). `issues_index_matches_the_php_contract`, `issues_index_honours_each_filter`, `issues_index_requires_membership`, `leak_issues_index*` (3). Close-out: the assignee is shown only while a member of the workspace (deviation, as `issues/Show`; `leak_issues_index_and_issues_list_name_assignees_only_while_members`). |
| POST | `/issues` | issues.store | `Issues\IssueWriteController@store` | web,auth,verified | redirect | P2 | done | D2, D4; a team without states is a 422 (PHP: 500). `tests/issues_write.rs` |

### 1.6 Projects (18)

| Method | URI | Name | Handler | Middleware | Returns | Phase | Status | Notes |
|---|---|---|---|---|---|---|---|---|
| DELETE | `/projects/{slug}/force` | projects.force-destroy | `Projects\ProjectWriteController@forceDestroy` | web,auth,verified | redirect | P3 | done | `projects::lifecycle::force_destroy` (`force_delete_project`). Deviations: only a trashed project (a live one is 404 "Project not found.", D26); the plans, the media rows of its resources and their files go too (D27; files removed after commit). A delete whose foreign keys would reach another workspace's row (an issue of B carrying the id) is refused whole by the door. Redirects to `/trash` (D28, Phase 6). `tests/projects_lifecycle.rs` (replay of `projects-lifecycle.json`, section `p3-3-projects-lifecycle.php`), `tests/projects_write_locks.rs`, `tests/projects_write_atomic.rs`, leaks in `tests/leaks.rs` (Phase 3 task 3). |
| DELETE | `/projects/{slug}/labels/{labelId}` | projects.labels.detach | `Projects\ProjectWriteController@detachLabel` | web,auth,verified | redirect | P3 | done | `projects::labels::destroy` (`detach_label`): `label_removed` only if it was attached, the label read through the door (a corrupt link to B's label records nulls). `tests/projects_lifecycle.rs` (replay of `projects-lifecycle.json`, section `p3-3-projects-lifecycle.php`), `tests/projects_write_locks.rs`, `tests/projects_write_atomic.rs`, leaks in `tests/leaks.rs` (Phase 3 task 3). |
| POST | `/projects/{slug}/labels` | projects.labels.attach | `Projects\ProjectWriteController@attachLabel` | web,auth,verified | redirect | P3 | done | `projects::labels::store` (`attach_label`): a label of another workspace is 422 like an unknown id (D22; PHP 403); a label of this workspace outside the project's teams 403 (D51); `label_added` only when newly attached. The link rows are stamped (PHP leaves them NULL). `tests/projects_lifecycle.rs` (replay of `projects-lifecycle.json`, section `p3-3-projects-lifecycle.php`), `tests/projects_write_locks.rs`, `tests/projects_write_atomic.rs`, leaks in `tests/leaks.rs` (Phase 3 task 3). |
| DELETE | `/projects/{slug}/members/{userId}` | projects.members.detach | `Projects\ProjectWriteController@detachMember` | web,auth,verified | redirect | P3 | done | `projects::members::destroy` (`remove_member`): `ws.pivot(..).detach`, `member_removed` only when a row went (name only while the user is a member). Non-numeric `{userId}` 404. `tests/projects_lifecycle.rs` (replay of `projects-lifecycle.json`, section `p3-3-projects-lifecycle.php`), `tests/projects_write_locks.rs`, `tests/projects_write_atomic.rs`, leaks in `tests/leaks.rs` (Phase 3 task 3). |
| POST | `/projects/{slug}/members` | projects.members.attach | `Projects\ProjectWriteController@attachMember` | web,auth,verified | redirect | P3 | done | `projects::members::store` (`add_member`): PHP's `firstOrCreate` (a present member keeps the role), `member_added` only when created, project locked first. Deviation (ruling on D23): a user who is not a member of the workspace is 422 "The selected user id is invalid.", like an id nobody has (PHP: 403, which tells that the id exists). `tests/projects_lifecycle.rs` (replay of `projects-lifecycle.json`, section `p3-3-projects-lifecycle.php`), `tests/projects_write_locks.rs`, `tests/projects_write_atomic.rs`, leaks in `tests/leaks.rs` (Phase 3 task 3). |
| GET | `/projects/{slug}/milestones/{milestone}` | projects.milestones.show | `Projects\ProjectMilestoneDetailController@show` | web,auth,verified | Inertia `projects/milestones/Show` | P3 | done | `projects::milestone_show::show`; `tests/projects_read.rs`, fixtures `inertia-project-milestone*.json`. A non-numeric or oversized `{milestone}` answers 404 (D37). |
| PATCH | `/projects/{slug}/milestones/{milestone}` | projects.milestones.update | `Projects\ProjectWriteController@updateMilestone` | web,auth,verified | redirect | P3 | done | Replayed against `projects-write.json` (`tests/projects_write.rs`). One transaction (D32); any member writes (D21). |
| POST | `/projects/{slug}/milestones` | projects.milestones.store | `Projects\ProjectWriteController@storeMilestone` | web,auth,verified | redirect | P3 | done | `milestones::add_milestone`, `sort_order` = max live + 1. One transaction (D32). |
| GET | `/projects/{slug}/preview` | projects.preview | `Projects\ProjectPreviewController@show` | web,auth,verified | JSON | P3 | done | `projects::preview::show`; `projects-preview.json`. `issues.progress` is `0`/`1` (not `0.0`/`1.0`): PHP's JSON drops the zero fraction; rounded like PHP's `round()` on the decimal value. |
| DELETE | `/projects/{slug}/resources/{id}` | projects.resources.destroy | `Projects\ProjectResourceController@destroy` | web,auth,verified | redirect | P3 | todo |  |
| POST | `/projects/{slug}/resources` | projects.resources.store | `Projects\ProjectResourceController@store` | web,auth,verified | redirect | P3 | todo |  |
| POST | `/projects/{slug}/restore` | projects.restore | `Projects\ProjectWriteController@restore` | web,auth,verified | redirect | P3 | done | `projects::lifecycle::restore` (`restore_project`): `deleted_at` ± 1 s window, project first, then milestones and issues with `ws.restore_all` (only this workspace: PHP's `withoutGlobalScopes` revives B's issues, D24). Deviation: the milestones come back (PHP never restores them: `SoftDeletes` adds `deleted_at IS NULL` to its window query). A live project redirects to it. `tests/projects_lifecycle.rs` (replay of `projects-lifecycle.json`, section `p3-3-projects-lifecycle.php`), `tests/projects_write_locks.rs`, `tests/projects_write_atomic.rs`, leaks in `tests/leaks.rs` (Phase 3 task 3). |
| DELETE | `/projects/{slug}` | projects.destroy | `Projects\ProjectWriteController@destroy` | web,auth,verified | redirect | P3 | done | `projects::lifecycle::destroy` (`trash_project`): one instant for the project, its live issues (archived too) and live milestones (`ws.trash_all`), activity `trashed`, one transaction, project locked first. Only this workspace's rows (D24). `tests/projects_lifecycle.rs` (replay of `projects-lifecycle.json`, section `p3-3-projects-lifecycle.php`), `tests/projects_write_locks.rs`, `tests/projects_write_atomic.rs`, leaks in `tests/leaks.rs` (Phase 3 task 3). |
| GET | `/projects/{slug}` | projects.show | `Projects\ProjectDetailController@show` | web,auth,verified | Inertia `projects/Show` | P3 | done | `projects::show::show`; the three GitHub props are `[]` until Phase 5 (D29). `tests/projects_read.rs`. |
| PATCH | `/projects/{slug}` | projects.update | `Projects\ProjectWriteController@update` | web,auth,verified | redirect | P3 | done | 404 before validation; web `completed_at` rule; `lead_user_id` must be a member (D22). |
| GET | `/projects` | projects.index | `Projects\ProjectListController@index` | web,auth,verified | Inertia `projects/Index` | P3 | done | `projects::list::index`; `tests/projects_read.rs`, fixtures `inertia-projects-index*.json`. |
| POST | `/projects` | projects.store | `Projects\ProjectWriteController@store` | web,auth,verified | redirect | P3 | done | `write::create_project`; lead must be a member (D22); one transaction with retries on a deadlock. |
| GET | `/trash` | trash.index | `Projects\TrashController@index` | web,auth,verified | Inertia `trash/Index` | P6 | todo | ⚠ Per-project count query with `withoutGlobalScopes` (TrashController.php:33), N+1 (one count per trashed project). |

### 1.7 Cycles (6)

| Method | URI | Name | Handler | Middleware | Returns | Phase | Status | Notes |
|---|---|---|---|---|---|---|---|---|
| DELETE | `/cycles/{number}/resources/{id}` | cycles.resources.destroy | `Cycles\CycleResourceController@destroy` | web,auth,verified | redirect | P3 | todo |  |
| POST | `/cycles/{number}/resources` | cycles.resources.store | `Cycles\CycleResourceController@store` | web,auth,verified | redirect | P3 | todo |  |
| GET | `/cycles/{number}` | cycles.show | `Cycles\CycleDetailController@show` | web,auth,verified | Inertia `cycles/Show` | P3 | done | `src/modules/cycles/{routes,list,show,write,lookup,burndown}.rs`; fixtures `inertia-cycles-*`, `cycles-show-errors`, `cycles-write` (`tests/cycles.rs`), `tests/cycles_queries.rs`, `leak_cycle_*`. See framework-notes "Task 3.6". |
| PATCH | `/cycles/{number}` | cycles.update | `Cycles\CycleWriteController@update` | web,auth,verified | redirect | P3 | done | D36 (no date order check), D37 (a number beyond u32 is a 404). |
| GET | `/cycles` | cycles.index | `Cycles\CycleListController@index` | web,auth,verified | Inertia `cycles/Index` | P3 | done | 13 queries whatever the number of cycles and issues. Burndown: at most 366 points (deviation). |
| POST | `/cycles` | cycles.store | `Cycles\CycleWriteController@store` | web,auth,verified | redirect | P3 | done | D33: the team row is locked before `max(number)+1`; a number in use is a 422 on `number` (PHP 500). Web dates `YYYY-MM-DD` only, 1970-01-02 to 2038-01-19. |

### 1.8 Initiatives (6)

| Method | URI | Name | Handler | Middleware | Returns | Phase | Status | Notes |
|---|---|---|---|---|---|---|---|---|
| DELETE | `/initiatives/{slug}/projects/{project}` | initiatives.projects.detach | `Initiatives\InitiativeWriteController@detachProject` | web,auth,verified | redirect | P3 | todo |  |
| POST | `/initiatives/{slug}/projects` | initiatives.projects.attach | `Initiatives\InitiativeWriteController@attachProject` | web,auth,verified | redirect | P3 | todo |  |
| GET | `/initiatives/{slug}` | initiatives.show | `Initiatives\InitiativeDetailController@show` | web,auth,verified | Inertia `initiatives/Show` | P3 | todo |  |
| PATCH | `/initiatives/{slug}` | initiatives.update | `Initiatives\InitiativeWriteController@update` | web,auth,verified | redirect | P3 | todo |  |
| GET | `/initiatives` | initiatives.index | `Initiatives\InitiativeListController@index` | web,auth,verified | Inertia `initiatives/Index` | P3 | todo |  |
| POST | `/initiatives` | initiatives.store | `Initiatives\InitiativeWriteController@store` | web,auth,verified | redirect | P3 | todo |  |

### 1.9 Views (6)

| Method | URI | Name | Handler | Middleware | Returns | Phase | Status | Notes |
|---|---|---|---|---|---|---|---|---|
| POST | `/views/{view}/favorite` | views.favorite | `Views\IssueViewWriteController@favorite` | web,auth,verified | redirect | P3 | todo |  |
| DELETE | `/views/{view}` | views.destroy | `Views\IssueViewWriteController@destroy` | web,auth,verified | redirect | P3 | todo |  |
| GET | `/views/{view}` | views.show | `Views\IssueViewShowController@show` | web,auth,verified | redirect | P3 | todo |  |
| PATCH | `/views/{view}` | views.update | `Views\IssueViewWriteController@update` | web,auth,verified | redirect | P3 | todo |  |
| GET | `/views` | views.index | `Views\IssueViewListController@index` | web,auth,verified | Inertia `views/Index` | P3 | todo |  |
| POST | `/views` | views.store | `Views\IssueViewWriteController@store` | web,auth,verified | redirect | P3 | todo |  |

### 1.10 Favourites (3)

| Method | URI | Name | Handler | Middleware | Returns | Phase | Status | Notes |
|---|---|---|---|---|---|---|---|---|
| POST | `/favourites/toggle` | favourites.toggle | `Favourites\FavouriteController@toggle` | web,auth,verified | JSON / redirect | P3 | todo |  |
| DELETE | `/favourites/{id}` | favourites.destroy | `Favourites\FavouriteController@destroy` | web,auth,verified | redirect | P3 | todo |  |
| PATCH | `/favourites/{id}` | favourites.update | `Favourites\FavouriteController@update` | web,auth,verified | redirect | P3 | todo |  |

### 1.11 Graphs (5)

| Method | URI | Name | Handler | Middleware | Returns | Phase | Status | Notes |
|---|---|---|---|---|---|---|---|---|
| GET | `/graphs/map` | graphs.map | `Graphs\GraphMapController@show` | web,auth,verified | JSON | P4 | todo |  |
| GET | `/graphs/owners/{type}/{id}` | graphs.owner | `Graphs\OwnerGraphsController@show` | web,auth,verified | JSON | P4 | todo |  |
| GET | `/graphs/{graph}/impact` | graphs.impact | `Graphs\GraphImpactController@show` | web,auth,verified | JSON | P4 | todo |  |
| GET | `/graphs/{graph}` | graphs.show | `Graphs\GraphShowController@show` | web,auth,verified | JSON | P4 | todo |  |
| GET | `/map` | graphs.map.page | `Graphs\MapPageController@show` | web,auth,verified | Inertia `graphs/Map` | P4 | todo | Inertia shell for the graph map; data comes from `graphs/map` (JSON). |

### 1.12 Integrations/GitHub (8)

| Method | URI | Name | Handler | Middleware | Returns | Phase | Status | Notes |
|---|---|---|---|---|---|---|---|---|
| GET | `/gh/install/callback` | github-app.install.callback | `Integrations\Github\GithubAppController@installCallback` | web,auth,verified | redirect | P5 | todo | ⚠ `state` is the workspace slug, unsigned and not checked against membership (GithubAppController.php:56-58); `updateOrCreate` keyed by `installation_id` (line 72) can re-point an installation at any workspace. |
| GET | `/gh/install` | github-app.install | `Integrations\Github\GithubAppController@install` | web,auth,verified | redirect | P5 | todo | ⚠ Redirects to the GitHub App install URL with `state` = workspace slug (see install/callback). No owner/admin role check in GithubAppController: any member can start it. |
| POST | `/gh/reconcile` | github-app.reconcile | `Integrations\Github\GithubAppController@reconcile` | web,auth,verified | redirect | P5 | todo | ⚠ Pulls installations/repos via the App JWT (RS256, 10 min). No owner/admin role check. |
| POST | `/gh/sync` | github-app.sync | `Integrations\Github\GithubAppController@sync` | web,auth,verified | redirect | P5 | todo | ⚠ Syncs repos, branches and PRs for the workspace installations (GithubAppController.php:111). No owner/admin role check. |
| POST | `/gh/webhook` | github-app.webhook | `Integrations\Github\GithubAppController@webhook` |  | JSON | P5 | todo | ⚠ No middleware at all (no `web`, no auth); CSRF-exempt at bootstrap/app.php:36; HMAC check at GithubAppService.php:391 (empty secret or header rejects). Every delivery, including bad signatures, is persisted before the check (GithubWebhookHandler.php:50): unauthenticated write amplification. |
| DELETE | `/github-links/{id}` | github-links.destroy | `Integrations\Github\GithubLinkController@destroy` | web,auth,verified | redirect | P5 | todo |  |
| POST | `/github-links` | github-links.store | `Integrations\Github\GithubLinkController@store` | web,auth,verified | redirect | P5 | todo |  |
| GET | `/workspace/github` | workspace.github | `Integrations\Github\GithubIntegrationSettingsController@show` | web,auth,verified | Inertia `workspace/Github` | P5 | todo |  |

### 1.13 MCP/OAuth (18)

| Method | URI | Name | Handler | Middleware | Returns | Phase | Status | Notes |
|---|---|---|---|---|---|---|---|---|
| GET | `/.well-known/oauth-authorization-server/{path}` | mcp.oauth.authorization-server.nested | `Closure` | api | JSON | - | done | `nested_authorization_server_metadata_matches_root`. |
| GET | `/.well-known/oauth-authorization-server` | mcp.oauth.authorization-server | `Closure` |  | JSON | - | done | `metadata_matches_the_php_fixture_fields`; Rust adds `revocation_endpoint`. |
| GET | `/.well-known/oauth-protected-resource/{path}` | mcp.oauth.protected-resource.nested | `Closure` | api | JSON | - | done | `nested_protected_resource_metadata_names_the_mcp_resource`. |
| GET | `/.well-known/oauth-protected-resource` | mcp.oauth.protected-resource | `Closure` |  | JSON | - | done | `metadata_matches_the_php_fixture_fields`. |
| DELETE | `/mcp` |  | `Closure` | api | 405 | - | done | 405 handler, `get_and_delete_are_405`. |
| GET | `/mcp` |  | `Closure` | api | 405 | - | done | 405 handler, `get_and_delete_are_405`. |
| POST | `/mcp` |  | `Closure` | api,ReorderJsonAccept,AddWwwAuthenticateHeader,auth:api | JSON-RPC | P2-P6 | partial | JSON-RPC core done and tested (`tests/mcp_protocol.rs`), Bearer guard done; the registry holds 19 of 40 tools (section 3 lists them; each module's `tools()`, gathered by `mcp_registry()` in src/app.rs), 0 of 4 resources, 0 of 3 prompts (Phase 2 close-out). |
| DELETE | `/oauth/authorize` | passport.authorizations.deny | `Laravel\Passport\DenyAuthorizationController@deny` | web,auth:web | JSON / redirect (Passport) | - | n/a | Replaced by design: deny is `POST /oauth/authorize` with `decision=deny` (deviation "OAuth (Task 9)"). |
| GET | `/oauth/authorize` | passport.authorizations.authorize | `Laravel\Passport\AuthorizationController@authorize` | web | Blade `mcp::authorize` | - | done | `oauth::show`, Inertia `oauth/Authorize` (replaces laravel/mcp Blade view). Errors render a 400 page instead of redirecting (deviation list). |
| POST | `/oauth/authorize` | passport.authorizations.approve | `Laravel\Passport\ApproveAuthorizationController@approve` | web,auth:web | JSON / redirect (Passport) | - | done | `oauth::store` (approve, and deny via `decision=deny`). |
| DELETE | `/oauth/device/authorize` | passport.device.authorizations.deny | `Laravel\Passport\DenyDeviceAuthorizationController` | web,auth:web | JSON / redirect (Passport) | - | n/a | Passport device-code grant, see `oauth/device`. |
| GET | `/oauth/device/authorize` | passport.device.authorizations.authorize | `Laravel\Passport\DeviceAuthorizationController` | web,auth:web | JSON / redirect (Passport) | - | n/a | Passport device-code grant, see `oauth/device`. |
| POST | `/oauth/device/authorize` | passport.device.authorizations.approve | `Laravel\Passport\ApproveDeviceAuthorizationController` | web,auth:web | JSON / redirect (Passport) | - | n/a | Passport device-code grant, see `oauth/device`. |
| POST | `/oauth/device/code` | passport.device.code | `Laravel\Passport\DeviceCodeController` | throttle | JSON / redirect (Passport) | - | n/a | Passport device-code grant, see `oauth/device`. |
| GET | `/oauth/device` | passport.device | `Laravel\Passport\DeviceUserCodeController` | web | JSON / redirect (Passport) | - | n/a | Passport device-code grant: exposed by Passport defaults, not advertised in the metadata (`grant_types_supported` is authorization_code + refresh_token), no client uses it. Not ported. |
| POST | `/oauth/register` |  | `Laravel\Mcp\Server\OAuthRegisterController` | api | JSON | - | done | `oauth::register`; adds redirect-URI caps and a 10/min limit (deviation list). |
| POST | `/oauth/token/refresh` | passport.token.refresh | `Laravel\Passport\TransientTokenController@refresh` | web,auth:web | JSON / redirect (Passport) | - | n/a | Passport `CreateFreshApiToken` transient-token refresh for first-party SPA cookies; the app does not add that middleware, no caller. |
| POST | `/oauth/token` | passport.token | `Laravel\Passport\AccessTokenController@issueToken` | throttle | JSON | - | done | `oauth::token`; form bodies only, Rust-issued opaque tokens (PHP-issued tokens are invalid after cutover). |

### 1.14 Misc (6)

| Method | URI | Name | Handler | Middleware | Returns | Phase | Status | Notes |
|---|---|---|---|---|---|---|---|---|
| GET | `/` | home | `Closure` | web | redirect / Inertia `Welcome` | - | done | Rust `welcome::show` (src/routes/web.rs); authenticated redirect covered by `home_redirects_authenticated_users`; the `/issues` target renders since Task 7. |
| GET\|POST\|PUT\|PATCH\|DELETE\|OPTIONS | `/dashboard` | dashboard | `RedirectController` | web,auth,verified | redirect | P2 | done | `route.any` behind `Authenticate`: every verb answers 302 to `/issues` (guest: `/login`); `verified` not ported. Deviation: the framework's forgery check passes a non-GET request that carries `Sec-Fetch-Site: same-origin` (the test client sets it) and otherwise needs the session token (`_token`, `X-CSRF-TOKEN` or `X-XSRF-TOKEN`); without either it answers 403 `X-CSRF-Error: token-mismatch` before the redirect (the test sends `Sec-Fetch-Site: cross-site` and no token), where PHP answers 419. `every_verb_redirects_a_signed_in_user_to_the_issues`, `every_verb_sends_a_guest_to_the_login_page`, `state_changing_verbs_are_csrf_protected` (`tests/dashboard.rs`). |
| GET | `/plans/{plan}/raw` | plans.raw | `Http\Controllers\PlanRawController` | web,auth,verified | raw html/text | P2 | done | Correction: the 403 branch is unreachable (an issue's or project's scope hides it first), so a member of another workspace gets 404; the port answers 404 for another workspace's plan, a trashed owner's plan, a non-numeric or unknown id (`tests/inbox.rs::every_raw_plan_case_matches_the_php_contract`, leak tests). Deviation D9: also sends `Content-Security-Policy: sandbox allow-scripts allow-popups`. ⚠ Implicit binding on `Plan` (not workspace scoped); membership checked by hand (PlanRawController.php:20-23). Serves stored HTML as `text/html` from the app origin (line 28): stored-XSS surface for anyone who can attach a plan. A plan of another workspace answers 404, not 403: `$plan->planable` goes through the planable model's workspace scope, comes back null and `abort_if($planable === null, 404)` fires before the membership check (which therefore only ever fails for a model the scope let through: 403 is practically unreachable). |
| GET | `/storage/{path}` | storage.local | `Closure` |  | file | - | n/a | Laravel local-disk serving route (config/filesystems.php:36 `serve => true`, private root). No app code builds temporary URLs, uploads go to the `public` disk. Revisit when media is ported. |
| PUT | `/storage/{path}` | storage.local.upload | `Closure` |  | file | - | n/a | Same as above (signed upload for temporary URLs); unused by app code. |
| GET | `/up` |  | `Closure` |  | health | - | n/a | Framework-provided: `.health("/up")` in src/app.rs (answers 200, noted in framework-notes). No dedicated test. |

### 1.15 Rust-only routes (not in the PHP table, not counted)

- `POST /broadcasting/auth`, `GET|POST /_workflow/resume`: framework-provided. (The scaffold's `GET /api/version` and `/api` group were removed: PHP has neither.)
- `POST /oauth/revoke` (RFC 7009), `GET /.well-known/*` extra keys: additions documented in framework-notes ("Additions with no PHP counterpart").
- `GET|PUT|PATCH|DELETE /mcp` answers 405 for the non-POST methods in one handler; PHP lists `GET` and `DELETE` separately.
- `GET /up` is registered by `.health("/up")` (`src/app.rs`) and is absent from `route:list`.
- `GET /{fallback}` (`src/routes/web.rs`): any unmatched web route aborts 404 (rendered as the Inertia `Error` page, `resources/js/pages/Error.vue`); `resources/js/pages/oauth/Authorize.vue` is the Inertia consent page that replaces laravel/mcp's Blade view.

## 2. Inertia pages

35 `.vue` files under `resources/js/pages/**` in the PHP app. All of them exist verbatim in this repo; what matters is whether a Rust route renders them (column 4). Shared props on every page come from `HandleInertiaRequests::share` (`name`, `auth.user`, lazy `workspace`, lazy `user_workspaces`, `sidebarOpen`, plus Inertia's `errors`/flash); see section 7.1 for the Rust state. A component name that two controller branches render (list vs. JSON/partial) shows both prop sets separated by `;`. `auth/Register` is referenced by `Fortify::registerView` (FortifyServiceProvider.php:69) but no such `.vue` file exists and registration is off.

| Page | Rendered by | Props (top level) | Rust route renders it | Status | Notes |
|---|---|---|---|---|---|
| `resources/js/pages/Dashboard.vue` |  |  | no | n/a | No PHP route renders it: `dashboard` is `Route::redirect` to `/issues`. |
| `resources/js/pages/Welcome.vue` | `GET /` | (none) | yes | done | Rendered by `welcome::show` (`the_welcome_page_renders`). |
| `resources/js/pages/auth/AcceptInvitation.vue` | `GET /invite/{token}` | valid ; valid, token, email, workspaceName, accountExists | yes | done | Rendered by `accept::show`; props match fixtures `inertia-accept-invitation.json`, `-existing-account.json`, `-invalid.json` (`the_invitation_page_matches_php`). |
| `resources/js/pages/auth/ConfirmPassword.vue` | `GET /user/confirm-password` | Fortify view closure (FortifyServiceProvider.php:73), no props. | yes | done | Rendered by `confirmable_password::create`; props match fixture `inertia-confirm-password.json`. |
| `resources/js/pages/auth/ForgotPassword.vue` | `GET /forgot-password` | status (session flash) | yes | done | Props match fixture `inertia-forgot-password.json`. |
| `resources/js/pages/auth/Login.vue` | `GET /login` | canResetPassword, canRegister, status | yes | done | Rendered by `auth::create`; props match fixture `inertia-login.json`. |
| `resources/js/pages/auth/ResetPassword.vue` | `GET /reset-password/{token}` | email (query), token (route) | yes | done | Props match fixture `inertia-reset-password.json`. |
| `resources/js/pages/auth/TwoFactorChallenge.vue` | `GET /two-factor-challenge` | Fortify view closure (FortifyServiceProvider.php:71), no props. | yes | done | Rendered by `two_factor_challenge::create`; props match fixture `inertia-two-factor-challenge.json`. Works through the real form (TOTP, recovery code, wrong code) since the one-line Vue fix (deliberate deviation in framework-notes). |
| `resources/js/pages/auth/VerifyEmail.vue` | `GET /email/verify` | status (session flash) | yes | done | Page props match fixture `inertia-verify-email.json` (shared workspace props are still Phase 0's static values). |
| `resources/js/pages/cycles/Index.vue` | `GET /cycles` | team, cycles, filters ; cycles, team, filters | no | done | Replays of 11 fixtures. |
| `resources/js/pages/cycles/Show.vue` | `GET /cycles/{number}` | team, cycle, progress, assignees, labels_breakdown, priority_breakdown, projects_breakdown, states, issues | no | done | Replays of 6 fixtures; 22 queries whatever the number of issues, labels, assignees, resources. |
| `resources/js/pages/graphs/Map.vue` | `GET /map` | filters, projects, contexts | no | todo |  |
| `resources/js/pages/inbox/Index.vue` | `GET /inbox` | feed, counts, preview ; feed, counts | no | done | `tests/inbox.rs` (fixtures from `p2-5-inbox-plans.php`). |
| `resources/js/pages/initiatives/Index.vue` | `GET /initiatives` | initiatives, states, members, filters | no | todo |  |
| `resources/js/pages/initiatives/Show.vue` | `GET /initiatives/{slug}` | tab, initiative, projects, available_projects, members, progress | no | todo |  |
| `resources/js/pages/issues/Index.vue` | `GET /issues` | team, states, labels, projects, issues, priorities, filters ; issues, states, labels, projects, team, priorities, filters | yes | done | Whole page compared with `tests/fixtures/php/inertia-issues-index.json` (`issues_index_matches_the_php_contract`); empty-team branch in `issues_index_honours_each_filter`. |
| `resources/js/pages/issues/Show.vue` | `GET /issues/{identifier}` | team, issue, comments, states, priorities, cycles, labels, projects, legacy_linked_pull_requests, linked_branches, linked_pull_requests, available_github_sources, activities, relations (`blocks`, `blocked_by`, `related`, `duplicate_of`; `IssueDetailController.php:319`) | no | partial | The four GitHub props (`legacy_linked_pull_requests`, `linked_branches`, `linked_pull_requests`, `available_github_sources`) are `[]` until Phase 5 (D8). `children` lists the real children (D6; the page renders them as "Sub-issues"). |
| `resources/js/pages/projects/Index.vue` | `GET /projects` | team, projects, states, members, filters ; projects, states, team, members, filters | no | done | Same props and order as PHP; a lead or member who left the workspace is `null`/absent (D46). |
| `resources/js/pages/projects/Show.vue` | `GET /projects/{slug}` | tab, progress, assignees, labels, available_labels, available_members, activities, states, project, issues, linked_branches, linked_pull_requests, available_github_sources | no | partial | `linked_branches`, `linked_pull_requests` and `available_github_sources` are `[]` until Phase 5 (D29). Users who left are `null`/absent (D46); payload names that do not resolve in the workspace are `null` (D47); an activity of an unknown kind has every value `null`. |
| `resources/js/pages/projects/milestones/Show.vue` | `GET /projects/{slug}/milestones/{milestone}` | project, milestone, progress, state_breakdown, assignees, states, milestones, issues | no | done | Same props and order as PHP; the issues of an assignee who left count in the single unassigned bucket (D46). |
| `resources/js/pages/settings/Appearance.vue` | `GET /settings/appearance` | (none; `Route::inertia`) | no | todo |  |
| `resources/js/pages/settings/Developer.vue` | `GET /settings/developer` | mcp | no | todo |  |
| `resources/js/pages/settings/Profile.vue` | `GET /settings/profile` | mustVerifyEmail, status | no | todo |  |
| `resources/js/pages/settings/Security.vue` | `GET /settings/security` | canManageTwoFactor, twoFactorEnabled, requiresConfirmation (last two only when 2FA feature on); built in `$props` (SecurityController.php:~33-44) | no | todo |  |
| `resources/js/pages/teams/Labels.vue` | `GET /teams/{key}/labels` | team, labels | yes | done | `inertia-team-labels.json`. |
| `resources/js/pages/teams/Members.vue` | `GET /teams/{key}/members` | team, currentRole, members | yes | done |  |
| `resources/js/pages/teams/Settings.vue` | `GET /teams/{key}/settings` | team | yes | done |  |
| `resources/js/pages/teams/partials/AddMemberDialog.vue` |  |  | no | n/a | Vue partial component, not an Inertia page. |
| `resources/js/pages/trash/Index.vue` | `GET /trash` | projects | no | todo |  |
| `resources/js/pages/views/Index.vue` | `GET /views` | views, teams, filters ; views, teams, filters, scopes | no | todo |  |
| `resources/js/pages/workspace/Github.vue` | `GET /workspace/github` | configured, installUrl, appName, installations, teams, recentPullRequests, branches, pulls, events | no | todo |  |
| `resources/js/pages/workspace/Members.vue` | `GET /workspace/members` | members, count ; members, count, currentRole | yes | done | Fixture `inertia-workspace-members.json`. |
| `resources/js/pages/workspace/Onboarding.vue` | `GET /onboarding` | (none) | yes | done | Fixture `inertia-onboarding.json`. |
| `resources/js/pages/workspace/Settings.vue` | `GET /workspace/settings` | ws (workspace payload incl. telegram settings), rendered at WorkspaceSettingsController.php:23 and :28 | yes | done | Fixture `inertia-workspace-settings.json`. |
| `resources/js/pages/workspace/Teams.vue` | `GET /workspace/teams` | currentRole (page); team list is fetched as JSON from the same route (`?json=1`) | yes | done |  |

## 3. MCP surface

Contract fixtures: `tests/fixtures/php/mcp-tools-list.json` (40 tools), `mcp-resources-list.json` (4), `mcp-prompts-list.json` (3), `mcp-calls.json`, `mcp-initialize.json`, `mcp-transport.json`. The Rust protocol core (`src/mcp/`, `tests/mcp_protocol.rs`) is done. `mcp_registry` in `src/app.rs` lists 3 tools (`issues-list`, `issues-create`, `current`); `tests/mcp_contract.rs` pins each against `mcp-tools-list.json` and prints how many remain. Resources and prompts are `todo`. The server class is `app/Mcp/Servers/AimsServer.php` (name `Aims`, tools contributed by each module manifest through `ProvidesMcpTools`); workspace resolution for every tool is `app/Core/Mcp/ResolvesWorkspace.php` (explicit `workspace_slug`, else the user's first membership; an explicit slug that fails does NOT fall back, line ~64). Tool results in PHP are workspace-bound by `bindWorkspace()` setting `current.workspace`, so the global scope applies inside tools. 18 of the 40 tools write; the other 22 are read-only.

### 3.1 Tools (40)
| # | Tool | PHP class | Module | Writes | Models touched | Rust | Status | Notes |
|---|---|---|---|---|---|---|---|---|
| 1 | `cycles-list` | `app/Modules/Cycles/Mcp/Tools/CyclesList.php` | Cycles | no | Cycle, Team | none (registry empty) | todo |  |
| 2 | `cycles-get` | `app/Modules/Cycles/Mcp/Tools/CyclesGet.php` | Cycles | no | Cycle, Issue, Team | none (registry empty) | todo |  |
| 3 | `cycles-create` | `app/Modules/Cycles/Mcp/Tools/CyclesCreate.php` | Cycles | yes | Cycle, Team | none (registry empty) | todo |  |
| 4 | `graphs-schema` | `app/Modules/Graphs/Mcp/Tools/GraphsSchema.php` | Graphs | no |  | none (registry empty) | todo |  |
| 5 | `graphs-attach` | `app/Modules/Graphs/Mcp/Tools/GraphsAttach.php` | Graphs | yes |  | none (registry empty) | todo | Runs `IngestGraph` (transactional, `lockForUpdate`, several `withoutGlobalScopes` reads keyed by workspace_id). |
| 6 | `graphs-list` | `app/Modules/Graphs/Mcp/Tools/GraphsList.php` | Graphs | no | Graph, GraphReference | none (registry empty) | todo |  |
| 7 | `graphs-get` | `app/Modules/Graphs/Mcp/Tools/GraphsGet.php` | Graphs | no | Graph, GraphEdge, GraphReference | none (registry empty) | todo |  |
| 8 | `graphs-delete` | `app/Modules/Graphs/Mcp/Tools/GraphsDelete.php` | Graphs | yes | Graph | none (registry empty) | todo |  |
| 9 | `graphs-map` | `app/Modules/Graphs/Mcp/Tools/GraphsMap.php` | Graphs | no | GraphNode | none (registry empty) | todo | Raw `selectRaw COUNT(DISTINCT ...)` in GraphMapQuery (lines 218, 290) and `withoutGlobalScopes` node query (line 275). |
| 10 | `graphs-impact` | `app/Modules/Graphs/Mcp/Tools/GraphsImpact.php` | Graphs | no | Graph | none (registry empty) | todo | BFS over graph edges; node load uses `withoutGlobalScopes` + explicit workspace_id (GraphImpact.php:53). |
| 11 | `initiatives-list` | `app/Modules/Initiatives/Mcp/Tools/InitiativesList.php` | Initiatives | no | Initiative | none (registry empty) | todo |  |
| 12 | `initiatives-create` | `app/Modules/Initiatives/Mcp/Tools/InitiativesCreate.php` | Initiatives | yes | Initiative | none (registry empty) | todo |  |
| 13 | `inbox-list` | `app/Modules/Issues/Mcp/Tools/InboxList.php` | Issues | no | Comment, Issue | `src/modules/issues/mcp/inbox_list.rs` | done | Fixture cases `inbox_list_*` (5), `leak_mcp_inbox_list`. Every resolution failure answers `No active workspace.` (PHP quirk). Comment snippets strip tags with a small port of `strip_tags` (see notes). Authors who are not members show as `null`. |
| 14 | `issues-list` | `app/Modules/Issues/Mcp/Tools/IssuesList.php` | Issues | no | Issue, Team | `src/modules/issues/mcp/issues_list.rs` | done | Fixture cases `issues_list_*` (17) in `tests/mcp_tools.rs`, `leak_mcp_issues_list`. Priority order via `in_order_of` (no raw SQL); milestone name compared by the column collation. Answers every resolution failure "No active workspace." (PHP quirk). Close-out: the assignee is named only while a member of the workspace (deviation, as the read tools; `leak_issues_index_and_issues_list_name_assignees_only_while_members`). |
| 15 | `issues-get` | `app/Modules/Issues/Mcp/Tools/IssuesGet.php` | Issues | no | Plan, Comment, Issue, Team | `src/modules/issues/mcp/issues_get.rs`, `graph.rs` | done | Fixture cases `issues_get_*` (14), `leak_mcp_issues_get`, `leak_mcp_read_tools_with_corrupt_rows`, `tests/mcp_issues_read.rs`. Relations read from the source side through the door; the other issue re-read through the door. Users shown only while members of the workspace (override in 2 replay cases). |
| 16 | `board-issues` | `app/Modules/Issues/Mcp/Tools/BoardIssues.php` | Issues | no | Issue, Team | `src/modules/issues/mcp/board_issues.rs`, `board.rs`, `filters.rs` | done | Fixture cases `board_issues_*` (54), `leak_mcp_board_issues`. `query` is bound through the framework `contains` (no raw SQL); `CASE WHEN priority = 0` via `in_order_of`. Query count fixed (`tests/mcp_issues_read_queries.rs`). |
| 17 | `board-issue` | `app/Modules/Issues/Mcp/Tools/BoardIssue.php` | Issues | no | Comment, Issue, WorkflowState | `src/modules/issues/mcp/board_issue.rs`, `board.rs` | done | Fixture cases `board_issue_*` (14), `leak_mcp_board_issue`. Branch names use `deunicode` (decision D19). |
| 18 | `issues-create` | `app/Modules/Issues/Mcp/Tools/IssuesCreate.php` | Issues | yes | Cycle, Issue, Project, Team, WorkflowState | `src/modules/issues/mcp/issues_create.rs` | done | Fixture cases `issues_create_*` (11), ported PHP cases, `leak_mcp_issues_create`, `issues_create_is_atomic`, `concurrent_issue_creates_get_distinct_numbers`. Writes issue, labels, activity and `Plan` in one transaction (counter via `ws.increment`). `IssueObserver` mail and the Telegram observer are Phase 5. |
| 19 | `issues-update` | `app/Modules/Issues/Mcp/Tools/IssuesUpdate.php` | Issues | yes | Cycle, Issue, Project, Team, WorkflowState | `src/modules/issues/mcp/issues_update.rs` | done | Fixture cases `issues_update_*` (109, each with the issue, activity, plan and relation rows PHP left), `tests/mcp_issues_write.rs`, `leak_mcp_issues_update*`, `tests/mcp_issues_write_atomic.rs`, `concurrent_plan_updates_leave_one_current_plan` (outcome only: a test shares one connection, the race is task 2.9's), `tests/mcp_issues_write_locks.rs` (parent and issue locked in one id-ordered statement). Goes through `write::save_edit` (the web route's `save_update`): write, labels, activity and plan in one transaction, plan attach under `ws.lock`. Deviations: `title` max 255 (D4), `due_date` ISO only. `IssueObserver` mail is Phase 5. |
| 20 | `issues-transition` | `app/Modules/Issues/Mcp/Tools/IssuesTransition.php` | Issues | yes | Issue, Team, WorkflowState | `src/modules/issues/mcp/issues_transition.rs` | done | Fixture cases `issues_transition_*` (23), `leak_mcp_issues_transition`, `tests/mcp_issues_write_atomic.rs`. `write::save_update`: stamps, milestone rule, activity, one transaction. `IssueObserver` status mail is Phase 5. |
| 21 | `issues-start` | `app/Modules/Issues/Mcp/Tools/IssuesStart.php` | Issues | yes | Issue, WorkflowState | `src/modules/issues/mcp/issues_start.rs` | done | Fixture cases `issues_start_*` (18) and `read_back_*`, PHP's `IssuesStartTest` (12, `tests/mcp_issues_actions.rs`), `leak_mcp_issues_start`. Move, assignee, stamp, branch and activity are one transaction (`write_start`; `a_start_that_fails_after_the_write_leaves_nothing`). |
| 22 | `issues-archive` | `app/Modules/Issues/Mcp/Tools/IssuesArchive.php` | Issues | yes | Issue, Team | `src/modules/issues/mcp/issues_archive.rs`, `lookup.rs`; `write::write_archived` (shared with the web route) | done | Fixture cases `issues_archive_*`/`issues_unarchive*` (17), `leak_mcp_issues_archive`. Records no activity (PHP's tool does not, decision D14; the web route does). Door query: a trashed issue is "Issue … not found." as in PHP. |
| 23 | `issues-delete` | `app/Modules/Issues/Mcp/Tools/IssuesDelete.php` | Issues | yes | Issue, Team | `src/modules/issues/mcp/issues_delete.rs`, `lookup.rs`; `write::trash_issue` (shared with the web route) | done | Fixture cases `issues_delete_*` (18), `leak_mcp_issues_delete`. Soft delete, no activity (D14); echoes the identifier as given. A deleted issue's comments and relations are hidden by the door (`a_deleted_issue_hides_its_comments_and_relations`). |
| 24 | `issues-comment` | `app/Modules/Issues/Mcp/Tools/IssuesComment.php` | Issues | yes | Comment, Issue, Team | `src/modules/issues/mcp/issues_comment.rs`, `lookup.rs` | done | Fixture cases `issues_comment_*` (17), `leak_mcp_issues_comment`. The body is stored raw (no sanitising, trimming or markdown rendering), no activity. There is NO web route that creates comments: this tool is the only writer. `CommentTelegramObserver` is Phase 5: the door's `Created<Comment>` event is the seam. |
| 25 | `issues-link` | `app/Modules/Issues/Mcp/Tools/IssuesLink.php` | Issues | yes | IssueRelation | `src/modules/issues/mcp/issues_link.rs` | done | Fixture cases `issues_link_*` (37), ported `IssuesLinkTest` cases, `leak_mcp_issues_link`, `concurrent_links_of_one_edge_create_one_row` (outcome only: the race is task 2.9's). Both issues locked in id order before the duplicate check (D18), unique key `(source, target, type)` as backstop. |
| 26 | `labels-list` | `app/Modules/Issues/Mcp/Tools/LabelsList.php` | Issues | no | Label, Team | `src/modules/issues/mcp/labels_list.rs` | done | Fixture cases `labels_list_*` (9), `leak_mcp_labels_list`. |
| 27 | `labels-ensure` | `app/Modules/Issues/Mcp/Tools/LabelsEnsure.php` | Issues | yes | Label, Team | `src/modules/issues/mcp/labels_ensure.rs` | done | Fixture cases `labels_ensure_*` (28), `leak_mcp_labels_ensure`. One transaction after `ws.lock(&team)` (D18); a name the column's collation calls equal (accents) is reported as existing where PHP answers a 500 (deviation). |
| 28 | `projects-list` | `app/Modules/Projects/Mcp/Tools/ProjectsList.php` | Projects | no | Project, Team | none (registry empty) | todo |  |
| 29 | `projects-get` | `app/Modules/Projects/Mcp/Tools/ProjectsGet.php` | Projects | no | Plan, Initiative, Issue, Project | none (registry empty) | todo |  |
| 30 | `projects-create` | `app/Modules/Projects/Mcp/Tools/ProjectsCreate.php` | Projects | yes | Project, Team | none (registry empty) | todo | Writes `project_teams` pivot with `DB::table(...)->updateOrInsert` (ProjectsCreate.php:149); fires `ProjectObserver::created` (mail to all other members). |
| 31 | `projects-update` | `app/Modules/Projects/Mcp/Tools/ProjectsUpdate.php` | Projects | yes | Project | none (registry empty) | todo | Fires `ProjectObserver::updated` (status mail to creator) and project activity. |
| 32 | `projects-add-milestone` | `app/Modules/Projects/Mcp/Tools/ProjectsAddMilestone.php` | Projects | yes | Project, ProjectMilestone | none (registry empty) | todo |  |
| 33 | `teams-create` | `app/Modules/Teams/Mcp/Tools/TeamsCreate.php` | Teams | yes | Team, WorkspaceMember | `src/modules/teams/mcp/teams_create.rs` | done | Fixture cases `teams_create_*` (12) in `tests/mcp_tools.rs`, `leak_mcp_teams_create`. Owner/admin only (`teams_create_as_member`, `_as_guest`); provisions through `teams::create_team`. A key that collides only after normalising to 8 characters is a tool error here, a 500 in PHP (deviation). |
| 34 | `teams-list` | `app/Modules/Teams/Mcp/Tools/TeamsList.php` | Teams | no | Team | `src/modules/teams/mcp/teams_list.rs` | done | Fixture cases `teams_list*` (6), `leak_mcp_teams_list`. Ordered by name; `issue_count` excludes soft-deleted issues, as PHP's `withCount`. |
| 35 | `views-list` | `app/Modules/Views/Mcp/Tools/ViewsList.php` | Views | no | IssueView | none (registry empty) | todo |  |
| 36 | `current` | `app/Modules/Workspaces/Mcp/Tools/Current.php` | Workspaces | no | Team, Workspace, WorkspaceMember | `src/modules/workspaces/mcp/current.rs` | done | Fixture cases `current_*` (4), `no_slug_uses_first_membership_by_id`, `leak_mcp_current`. Resolver: `src/modules/workspaces/mcp/resolve.rs`. |
| 37 | `board-overview` | `app/Modules/Workspaces/Mcp/Tools/BoardOverview.php` | Workspaces | no | Cycle, Project, Team, WorkflowState, Workspace, WorkspaceMember | none (registry empty) | todo |  |
| 38 | `workspaces-list` | `app/Modules/Workspaces/Mcp/Tools/WorkspacesList.php` | Workspaces | no | Workspace, WorkspaceMember | none (registry empty) | todo | Cross-workspace by design: lists every workspace the caller is a member of. |
| 39 | `workspaces-create` | `app/Modules/Workspaces/Mcp/Tools/WorkspacesCreate.php` | Workspaces | yes | Team | none (registry empty) | todo | ⚠ `Team::query()->withoutGlobalScopes()` (WorkspacesCreate.php:66) right after provisioning; creates a workspace + owner membership (WorkspaceProvisioner), so it runs before any workspace exists. |
| 40 | `search` | `app/Modules/Workspaces/Mcp/Tools/Search.php` | Workspaces | no | Cycle, Issue, Project, Team | `src/modules/workspaces/mcp/search.rs` | done | Moved from Phase 6 to Phase 2 (D20). Fixture cases `search_*` (21), `leak_mcp_search`. PHP leaves `\` unescaped in the LIKE pattern (quirk kept; the pattern is bound as a parameter). |

### 3.2 Resources (4)

| # | Resource | PHP class | Module | Writes | Models touched | Rust | Status | Notes |
|---|---|---|---|---|---|---|---|---|
| 1 | `documentation-guide` | `app/Mcp/Resources/DocumentationGuide.php` | core (app/Mcp) | no | none | none (registry empty) | todo | Static markdown text (`aims://guides/...`); fixture `mcp-resources-list.json`. |
| 2 | `planning-guide` | `app/Mcp/Resources/PlanningGuide.php` | core (app/Mcp) | no | none | none (registry empty) | todo | Static markdown text (`aims://guides/...`); fixture `mcp-resources-list.json`. |
| 3 | `diagrams-guide` | `app/Mcp/Resources/DiagramsGuide.php` | core (app/Mcp) | no | none | none (registry empty) | todo | Static markdown text (`aims://guides/...`); fixture `mcp-resources-list.json`. |
| 4 | `graphs-guide` | `app/Mcp/Resources/GraphsGuide.php` | core (app/Mcp) | no | none | none (registry empty) | todo | Static markdown text (`aims://guides/...`); fixture `mcp-resources-list.json`. |

### 3.3 Prompts (3)

| # | Prompt | PHP class | Module | Writes | Models touched | Rust | Status | Notes |
|---|---|---|---|---|---|---|---|---|
| 1 | `plan-sprint` | `app/Mcp/Prompts/PlanSprint.php` | core (app/Mcp) | no | none | none (registry empty) | todo | Static message template; fixture `mcp-prompts-list.json`. |
| 2 | `breakdown-epic` | `app/Mcp/Prompts/BreakdownEpic.php` | core (app/Mcp) | no | none | none (registry empty) | todo | Static message template; fixture `mcp-prompts-list.json`. |
| 3 | `write-issue` | `app/Mcp/Prompts/WriteIssue.php` | core (app/Mcp) | no | none | none (registry empty) | todo | Static message template; fixture `mcp-prompts-list.json`. |

## 4. Models and tables

Tables: all 48 tables of the PHP schema (`tests/fixtures/php/schema.json`) are migrated in Rust and compared by `tests/schema.rs` (`schema_matches_the_php_reference`); this section tracks the Eloquent models and their behaviour. 42 app models plus vendor/pivot rows. `BelongsToWorkspace` (global `WorkspaceScope`) is on 8 models; `SoftDeletes` on Issue, Project, ProjectMilestone, GithubBranch only (as framework-notes states); `HasFactory` on 10; `HasMedia` (`InteractsWithMedia`) on IssueResource, ProjectResource, CycleResource; `Notifiable` and `HasApiTokens` only on `User`. Observers are listed in the Observers column.
| Model | Module | Table | Traits | Observers / hooks | Notable casts | Rust model | Status | Notes |
|---|---|---|---|---|---|---|---|---|
| Plan | core | `plans` |  |  | libs:array, is_current:bool, version:int | `src/modules/plans/models.rs` | done | Owned through its polymorphic planable: `in_workspace` lists Issue and Project by PHP class name, any other type matches nothing (`plan_of_another_workspace_is_not_readable`, `plan_with_unknown_planable_type_is_invisible`). Versioning and demotion of earlier plans: `plans/attach.rs` (`attach_issue_plan`, used by `issues-update`; `concurrent_plan_updates_leave_one_current_plan`). |
| TelegramBatch | core | `telegram_batches` |  |  | first_event_at:datetime, flush_at:datetime | - | todo | Locked with `lockForUpdate` in `TelegramBatcher`; unique per workspace. |
| TelegramPendingEvent | core | `telegram_pending_events` |  |  |  | - | todo |  |
| User | core | `users` | HasApiTokens, HasFactory, Notifiable, TwoFactorAuthenticatable |  | email_verified_at:datetime, password:hashed, two_factor_confirmed_at:datetime, telegram_username:TelegramUs... | `src/models/user.rs` | partial | struct + factory; 2FA columns behaviour ported in `src/actions/two_factor.rs` (framework encrypter; PHP-written values unreadable, fail closed); missing: Notifiable, telegram_username cast, github link columns behaviour. Traits: HasApiTokens (Passport), Notifiable (mail), TwoFactorAuthenticatable (Fortify). Does NOT implement `MustVerifyEmail` (User.php:18), so `verified` middleware never blocks. Cast `telegram_username` -> `TelegramUsername` value object. |
| Cycle | Cycles | `cycles` | HasFactory |  | starts_at:datetime, ends_at:datetime, completed_at:datetime, number:integer | `src/modules/cycles/models.rs` | done | Struct, factory, owned through its team; read by the shared `workspace` prop, the cycle pages and (Task 3.6) written by `cycles::write`. `issues` and `resources` are read through the door by the pages (no relation declared). `team_id`, `number` `IMMUTABLE` (Task 3.0). |
| CycleResource | Cycles | `cycle_resources` | InteractsWithMedia |  |  | `src/modules/cycles/models.rs` (`CycleResource`) | done | Model, factory and door rules (Task 3.0): owned through its cycle, creator a member, `cycle_id`/`created_by_user_id` `IMMUTABLE`; files are `Media` of type `CYCLE_RESOURCE_MEDIA`, and `force_delete` of a resource or cycle that still owns one refuses (`tests/workspace_scope.rs` (`phase_3_door::*`)). Upload and delete handlers: Task 3.5 (CycleResourceController.php:46).
| UserFavourite | Favourites | `user_favourites` | BelongsToWorkspace |  | sort_order:integer, target_id:integer | `src/modules/favourites/models.rs` | partial | Owned (`workspace_id`), `user_id` declared as a member (Task 7); read by the shared `workspace` prop (`shared_props_have_the_php_shape`, `leak_issues_index`). Missing: the polymorphic `target` relation. |
| Graph | Graphs | `graphs` | BelongsToWorkspace |  | owner_id:integer, version:integer, created_by_user_id:integer | - | todo | Trait `BelongsToWorkspace`; polymorphic owner (issue/project/milestone/team/workspace). |
| GraphEdge | Graphs | `graph_edges` |  |  | graph_id:integer, source_node_id:integer, target_node_id:integer | - | todo |  |
| GraphNode | Graphs | `graph_nodes` | BelongsToWorkspace |  | parent_node_id:integer, meta:array, last_referenced_at:datetime | - | todo | Trait `BelongsToWorkspace`; nodes deduplicated per workspace by `key_hash`. |
| GraphReference | Graphs | `graph_references` |  |  | graph_id:integer, graph_node_id:integer, meta:array | - | todo |  |
| Initiative | Initiatives | `initiatives` | BelongsToWorkspace |  | state:InitiativeState::class, start_date:date, target_date:date, completed_at:datetime, sort_order:integer | `src/modules/initiatives/models.rs` | done | Model, factory and door rules (Task 3.0): `workspace_id`, owner a member, parent initiative of the workspace, `slug` `IMMUTABLE`, no soft deletes (`tests/workspace_scope.rs` (`phase_3_door::*`)). The `InitiativeState` cast and pages/tools: Task 3.7.
| InitiativeMember | Initiatives | `initiative_members` |  |  | joined_at:datetime | `src/modules/initiatives/models.rs` | n/a | Model declared for the read and the delete walk; no PHP writer (D44): `CREATABLE`/`UPDATABLE`/`REMOVABLE` off, so the generic door (and `ws.pivot`) writes none (`tests/workspace_scope.rs` (`phase_3_door::*`)).
| GithubBranch | Integrations | `github_branches` | SoftDeletes |  | last_pushed_at:datetime | - | todo | SoftDeletes; no workspace trait (scoped via installation). |
| GithubInstallation | Integrations | `github_installations` | HasFactory |  | suspended_at:datetime | - | todo |  |
| GithubLink | Integrations | `github_links` |  |  | source_id:integer, linkable_id:integer, auto:boolean | - | todo |  |
| GithubLinkedPullRequest | Integrations | `github_linked_pull_requests` | HasFactory |  | pr_number:integer, opened_at:datetime, closed_at:datetime, merged_at:datetime | - | todo |  |
| GithubPullRequest | Integrations | `github_pull_requests` |  |  | merged:boolean, draft:boolean, additions:integer, deletions:integer, changed_files:integer, commits_count:i... | - | todo |  |
| GithubRepo | Integrations | `github_repos` |  |  | private:boolean, archived:boolean, last_pushed_at:datetime | - | todo |  |
| GithubWebhookEvent | Integrations | `github_webhook_events` |  |  | payload:array, signature_ok:boolean, processed_at:datetime, received_at:datetime | - | todo |  |
| Attachment | Issues | `attachments` |  |  | size_bytes:integer | `src/modules/issues/models.rs` (`Attachment`) | n/a | Model declared for the delete walk (decision D16), no PHP reader or writer; generic door writes refused. ⚠ Legacy `attachments` table (issue files), not used by any controller; files go through `IssueResource` + medialibrary. |
| Comment | Issues | `comments` | HasFactory | CommentTelegramObserver | edited_at:datetime | `src/modules/issues/models.rs` (`Comment`) | done | Model, factory and door rules (Task 2.0): owned through the issue, parent issue/comment and member author references, `issue_id`/`user_id` immutable. Written by `issues-comment` (Task 2.8), read on `issues/Show`, the inbox and the read tools (Phase 2 close-out: done; the Telegram observer is Phase 5, its seam is `Created<Comment>`). `deleted_at` column exists but the model has no `SoftDeletes` (matches framework-notes). Written only by MCP `issues-comment`. Observer: `CommentTelegramObserver` (IssuesServiceProvider.php:31). |
| Issue | Issues | `issues` | BelongsToWorkspace, HasFactory, SoftDeletes | IssueObserver; saving | priority:IssuePriority::class, due_date:date, started_at:datetime, completed_at:datetime, canceled_at:datet... | `src/modules/issues/models.rs` | done | Phase 2 close-out: every web route and MCP tool of Phase 2 writes it; the `saving` hook is `issues::milestone::effective`, called by every write path; activity is `issues::activity`; relations through `graph.rs`. `IssueObserver` (mail) is Phase 5 (seam: `Created<IssueActivity>`/`Created<Issue>`, framework-notes "Notification seam"). Scope trait `BelongsToWorkspace` (global `WorkspaceScope`, a no-op when no workspace is bound: WorkspaceScope.php:23-31). Observers: `IssueObserver` (IssuesServiceProvider.php:29). `saving` hook (Issue.php:72-86: nulls `project_milestone_id` when the milestone does not belong to the issue project). |
| IssueActivity | Issues | `issue_activities` | HasFactory | IssueActivityTelegramObserver | payload:array, occurred_at:datetime | `src/modules/issues/models.rs` | done | Owned through its issue; the `created` row is written by `issues-create`. Observer: `IssueActivityTelegramObserver` (IssuesServiceProvider.php:30) is Phase 5. |
| IssueRelation | Issues | `issue_relations` | HasFactory |  |  | `src/modules/issues/models.rs` (`IssueRelation`) | done | Model, factory and door rules (Task 2.0): owned through the source issue, both issues must be in the workspace, source/target immutable. Written by `issues-link` (Task 2.7), read on `issues/Show` and by `graph.rs` (Phase 2 close-out). |
| IssueResource | Issues | `issue_resources` | InteractsWithMedia |  | is_plan:bool | `src/modules/issues/models.rs` (`IssueResource`) | done | Model, factory and door rules (Task 2.0); created and deleted by `src/modules/issues/resources.rs` (Task 2.4). medialibrary collection `attachment` (disk `public`); upload via IssueResourceController.php:54. |
| IssueSubscription | Issues | `issue_subscriptions` |  |  |  | `src/modules/issues/models.rs` (`IssueSubscription`) | n/a | Model declared for the delete walk (decision D16), no PHP reader or writer; generic door writes refused. ⚠ Table and relation exist but no PHP code reads or writes subscriptions (only `Issue::subscriptions()`); dead data model. Port the table only. |
| Reaction | Issues | `reactions` |  |  |  | `src/modules/issues/models.rs` (`Reaction`) | n/a | Model declared for the delete walk (decision D16), no PHP reader or writer; generic door writes refused. ⚠ No PHP code reads or writes reactions (only a relation on `Comment`); dead data model. |
| Project | Projects | `projects` | BelongsToWorkspace, HasFactory, SoftDeletes | ProjectObserver | state:ProjectState::class, priority:integer, start_date:date, target_date:date, completed_at:datetime, sort... | `src/modules/projects/models.rs` | partial | struct + factory + soft-delete flag; ProjectObserver (mail), activity recorder not ported. Observers: `ProjectObserver` (ProjectsServiceProvider.php:27). `slug`, `creator_user_id` `IMMUTABLE` (Task 3.0). |
| ProjectActivity | Projects | `project_activities` |  | ProjectActivityTelegramObserver | payload:array, occurred_at:datetime | `src/modules/projects/models.rs` (`ProjectActivity`) | done | Model, factory and door rules (Task 3.0): owned through its project, actor a member, `project_id`/`actor_user_id` `IMMUTABLE` (`tests/workspace_scope.rs` (`phase_3_door::*`)). The recorder is Task 3.2; the Telegram observer (ProjectsServiceProvider.php:28) is Phase 5.
| ProjectMember | Projects | `project_members` |  |  |  | `src/modules/projects/models.rs` (`ProjectMember`) | done | Join row (rule 15) with data (`role`, default `contributor`): owned through its project, user a member, pair `IMMUTABLE`; created with `ws.create`, removed with `ws.pivot(..).detach` (`tests/workspace_scope.rs` (`phase_3_door::*`)). Handlers: `projects::members` (task 3.3): `add_member` (PHP's `firstOrCreate`) and `remove_member`.
| ProjectMilestone | Projects | `project_milestones` | SoftDeletes | deleting | target_date:date, completed_at:datetime, sort_order:integer | `src/modules/projects/models.rs` | done | struct + factory + soft-delete flag. The `deleting` hook is n/a (D45): no path deletes a single milestone; the trash is a bulk `ws.trash_all` (no hooks, as PHP's query `update`), and the force delete of a project releases `issues.project_milestone_id` through the foreign key (`SET NULL`), pinned by `the_force_delete_takes_plans_media_and_files_and_releases_the_issues`. No workspace trait: scoped through `project`. |
| ProjectResource | Projects | `project_resources` | InteractsWithMedia |  | is_plan:bool | `src/modules/projects/models.rs` (`ProjectResource`) | done | Model, factory and door rules (Task 3.0): owned through its project, creator a member, `project_id`/`created_by_user_id` `IMMUTABLE`; files are `Media` of type `PROJECT_RESOURCE_MEDIA`, and `force_delete` of a resource or project that still owns one refuses (`tests/workspace_scope.rs` (`phase_3_door::*`)). PHP never writes `is_plan`. Upload and delete handlers: Task 3.5 (ProjectResourceController.php:53).
| Label | Teams | `labels` | HasFactory |  |  | `src/modules/teams/models.rs` | done | Owned through its team (Task 7); read on `issues/Index` (`issues_index_honours_each_filter`, `leak_issues_index_corrupted_references`). `Label::issues()` (belongsToMany) is replaced by `IssueLabel` door queries. |
| Team | Teams | `teams` | BelongsToWorkspace, HasFactory |  | private:boolean, issue_counter:integer | `src/modules/teams/models.rs` | done | struct + factory; `issue_counter` allocation, TeamProvisioner is `create_team` in `src/modules/teams/provisioner.rs`. Scoped by `workspace_id` trait; `GithubAppService` reads teams across all workspaces (see 7.6). |
| TeamMember | Teams | `team_members` |  |  |  | `src/modules/teams/models.rs` | done | Join row owned through its team; `JoinRow`, removed with `ws.pivot(..).detach`, created with `ws.create` (carries `role`). |
| WorkflowState | Teams | `workflow_states` | HasFactory |  | position:integer | `src/modules/teams/models.rs` | done | struct + factory; the six default states come from `create_team`/`provision`. |
| IssueView | Views | `issue_views` | BelongsToWorkspace |  | scope:ViewScope::class, filters:array, is_favorite:boolean, sort_order:integer | `src/modules/views/models.rs` | done | Model, factory and door rules (Task 3.0): `workspace_id`, owner a member, optional team of the workspace, `owner_user_id` `IMMUTABLE`; deleting a team cascades into its views through the door (`tests/workspace_scope.rs` (`phase_3_door::*`)). The `ViewScope` cast, pages and tools: Task 3.8.
| Workspace | Workspaces | `workspaces` | HasFactory |  | settings:array | `src/modules/workspaces/models.rs` | done | struct + factory + `owner` belongs_to; `settings` is read and written as JSON for the Telegram keys only (Phase 5 uses them); the join policy is enforced by the discovery and invitation routes (Task 1.5). `settings` JSON holds `telegram.{enabled,chat_id}`; `join_policy` (open/request/private). No workspace trait (it is the tenant). |
| WorkspaceInvitation | Workspaces | `workspace_invitations` |  |  | expires_at:datetime, accepted_at:datetime, declined_at:datetime | `src/modules/workspaces/models.rs` | done |  |
| WorkspaceJoinRequest | Workspaces | `workspace_join_requests` |  |  |  | `src/modules/workspaces/models.rs` | done |  |
| WorkspaceMember | Workspaces | `workspace_members` |  |  | joined_at:datetime | `src/modules/workspaces/models.rs` | done | struct + factory; PHP model has no workspace scope, Rust treats it as workspace-owned. |
| Passport `Client` | MCP/OAuth | oauth_clients | vendor model |  |  | `src/oauth/models.rs` `Client` | done | Own implementation (deviation "OAuth (Task 9)"); covered by `tests/oauth.rs`. Table excluded from the schema comparison. |
| Passport `AuthCode` | MCP/OAuth | oauth_auth_codes | vendor model |  |  | `src/oauth/models.rs` `AuthCode` | done | Single-use via conditional UPDATE; `code_cannot_be_used_twice`. |
| Passport `Token` | MCP/OAuth | oauth_access_tokens | vendor model | event `AccessTokenCreated` -> `CaptureMcpClientMetadata` | scopes | `src/oauth/models.rs` `AccessToken` | partial | Opaque SHA-256-hashed tokens; UA/IP stored on the token row instead of `oauth_client_metadata`. Personal access tokens (Settings -> Developer) not ported. |
| Passport `RefreshToken` | MCP/OAuth | oauth_refresh_tokens | vendor model |  |  | `src/oauth/models.rs` `RefreshToken` | done | Rotation + family revocation; `refresh_reuse_revokes_the_family`. |
| (no model) `oauth_client_metadata` | MCP/OAuth | oauth_client_metadata | raw `DB::table` | written by `CaptureMcpClientMetadata` |  | - | n/a | Replaced by columns on `oauth_access_tokens` (deviation list). Read by Settings -> Developer (Phase 6). |
| spatie `Media` | core | media | vendor model (medialibrary) |  |  | `src/modules/media/models.rs` (`Media`, `media::url`) | done | Phase 2 close-out: the model is done (plan section 8); its use by project and cycle uploads is Phase 3 (`media` table row). Done for issues (Task 2.4): model, polymorphic ownership (`IssueResource`, and since Task 3.0 `ProjectResource` and `CycleResource`; fail closed for any other `model_type`), `media::url` (Task 2.0) and `media::files` (Task 2.4: row, stored file at `{id}/{file_name}`, removal). Projects and cycles come in Phase 3. Needed by IssueResource/ProjectResource/CycleResource uploads. |
| (no model) `issue_labels` | Issues | issue_labels | pivot |  |  | `IssueLabel` in `src/modules/teams/models.rs` | done | Pivot, no Eloquent model in PHP; in Rust a model owned through its issue with both parents declared, read through the door instead of a `belongs_to_many` (Task 7). `issues_index_honours_each_filter` (labels filter), `leak_issues_index_corrupted_references`. |
| InitiativeProject | Initiatives | initiative_projects | pivot |  |  | `src/modules/initiatives/models.rs` (`InitiativeProject`) | done | Join row (rule 15) with data (`sort_order`, default 0): owned through its initiative, project of the workspace, pair `IMMUTABLE`; created with `ws.create`, re-ordered with `ws.update` (D42), removed with `ws.pivot(..).detach` (`tests/workspace_scope.rs` (`phase_3_door::*`)). Was "migration only".
| ProjectLabel | Projects | project_labels | pivot |  |  | `src/modules/projects/models.rs` (`ProjectLabel`) | done | Join row (rule 15), owned through its project, label of the workspace (`force_delete_judges_project_labels`). Was "migration only".
| ProjectTeam | Projects | project_teams | pivot |  |  | `src/modules/projects/models.rs` (`ProjectTeam`) | done | Join row (rule 15), owned through its project, team of the workspace (`project_teams_join_only_teams_of_the_workspace`). Was "migration only".
| (no model) `password_reset_tokens` | Auth | password_reset_tokens | Fortify broker table |  |  | `src/actions/password_broker.rs` (raw SQL; no `#[model]`) | done | PHP's layout and semantics: one row per email, bcrypt token, `created_at` for expiry (60 min) and resend throttle (60 s). The framework's `Passwords<User>` keeps tokens in the cache, so it is not used. |

## 5. Background work

PHP queue connection: `QUEUE_CONNECTION=database` (`.env.example`); default mailer `log` (`config/mail.php:17`). Rust has the framework `jobs`/`failed_jobs`/`job_batches` tables (migration `0001_01_01_000002`) and `queue::fake`, but no job, notification, observer or listener of the app. Every mail notification below is `ShouldQueue` on the default queue; there are no custom events and no module `Events/`, `Listeners/` or `Console/` directories.

### 5.1 Jobs

| Item | PHP file | What it does | Rust | Status | Notes |
|---|---|---|---|---|---|
| `FlushTelegramBatchJob` | `app/Jobs/FlushTelegramBatchJob.php` | Delayed to `flush_at`. In a transaction locks the `telegram_batches` row, reschedules itself if `flush_at` is still in the future, otherwise deletes the batch and dispatches one `SendTelegramMessage` per message built by `TelegramBatchMessage::build`. No-op when `services.telegram.token` is empty. | - | todo | Dispatch is `afterCommit` with `delay($batch->flush_at)` (TelegramBatcher.php:45). Rust rule 9/10 of framework-notes apply (carry workspace id, never an owned model). |
| `SendTelegramMessage` | `app/Jobs/SendTelegramMessage.php` | `POST https://api.telegram.org/bot{token}/sendMessage` (HTML, previews off, 15 s timeout); `tries=3`, `backoff=10`, `release(10)` on HTTP failure. Falls back to the global `services.telegram.channel` when no chat id. | - | todo | Needs an outbound HTTP client in Rust (fake in tests). |

### 5.2 Queued notifications (all channel `mail`, via `Notifiable` on `User`, except the invitation which is on-demand `Notification::route('mail', email)`)

| Notification | PHP file | Sent when | Recipient | Rust | Status | Notes |
|---|---|---|---|---|---|---|
| `IssueAssignedNotification` | `app/Modules/Issues/Notifications/IssueAssignedNotification.php` | `IssueObserver::created` with an assignee, and `updated` when `assignee_user_id` changed to non-null (IssueObserver.php:41) | The assignee, unless they are the actor | - | todo | Subject `Se te ha asignado {identifier}: {title}` (Spanish copy). Fires for MCP writes too (observer, not controller). |
| `IssueStatusChangedNotification` | `app/Modules/Issues/Notifications/IssueStatusChangedNotification.php` | `IssueObserver::updated` when `workflow_state_id` changed (IssueObserver.php:65) | The issue creator, unless they are the actor | - | todo | Subject `Cambio de estado en {identifier}: {title}`. |
| `NewProjectNotification` | `app/Modules/Projects/Notifications/NewProjectNotification.php` | `ProjectObserver::created` (ProjectObserver.php:37) | Every workspace member except creator and actor | - | todo | One queued mail per member. |
| `ProjectStatusChangedNotification` | `app/Modules/Projects/Notifications/ProjectStatusChangedNotification.php` | `ProjectObserver::updated` when `state` changed (ProjectObserver.php:65) | Project creator, unless actor | - | todo | |
| `WorkspaceInvitationNotification` | `app/Modules/Workspaces/Notifications/WorkspaceInvitationNotification.php` | `POST /workspace/invitations` (InvitationWriteController.php:57) | The invited email (on-demand route) | `src/modules/workspaces/mails.rs` | done | Contains the `invite/{token}` link, built from `APP_URL`; queued. Visible text and links equal `mail-workspace-invitation.json` (`the_mails_match_the_php_fixtures`). |
| `WorkspaceJoinRequestNotification` | `app/Modules/Workspaces/Notifications/WorkspaceJoinRequestNotification.php` | `POST /workspaces/{slug}/join` under `request` policy (WorkspaceDiscoveryController.php:72) | Workspace owners and admins | `src/modules/workspaces/mails.rs` | done | Queued; equal to `mail-workspace-join-request.json`. |
| `WorkspaceJoinDecisionNotification` | `app/Modules/Workspaces/Notifications/WorkspaceJoinDecisionNotification.php` | `POST workspace/requests/{id}/approve / reject` (JoinRequestController.php:103) | The requester | `src/modules/workspaces/mails.rs` | done | Two subjects (`Aceptado en ...`, `Solicitud no aceptada ...`); queued; equal to `mail-workspace-join-approved.json` and `-rejected.json`. |

Covered by PHP `tests/Feature/Notifications/EmailNotificationsTest.php` (8 cases). Password-reset and email-verification mails are Fortify notifications (see section 6, Mail).

### 5.3 Observers and model hooks

| Item | PHP file | Registered in | What it does | Rust | Status | Notes |
|---|---|---|---|---|---|---|
| `IssueObserver` | `app/Modules/Issues/Observers/IssueObserver.php` | `IssuesServiceProvider.php:29` | `created`/`updated` -> the two issue notifications above | - | todo | Runs on every Eloquent save, including MCP tools and the GitHub ingester. |
| `IssueActivityTelegramObserver` | `app/Modules/Issues/Observers/IssueActivityTelegramObserver.php` | `IssuesServiceProvider.php:30` | On `IssueActivity::created` formats the activity (`IssueActivityTelegramFormatter`), resolves the chat (`WorkspaceTelegram::resolveChatId`) and `TelegramBatcher::enqueue` | - | todo | Activity rows are written by `IssueActivityRecorder` (Support), called from controllers and MCP tools. |
| `CommentTelegramObserver` | `app/Modules/Issues/Observers/CommentTelegramObserver.php` | `IssuesServiceProvider.php:31` | On `Comment::created` enqueues a Telegram message | - | todo | Comments are only created by MCP `issues-comment`. |
| `ProjectObserver` | `app/Modules/Projects/Observers/ProjectObserver.php` | `ProjectsServiceProvider.php:27` | `created`/`updated` -> the two project notifications | - | todo | |
| `ProjectActivityTelegramObserver` | `app/Modules/Projects/Observers/ProjectActivityTelegramObserver.php` | `ProjectsServiceProvider.php:28` | Same as the issue one for `ProjectActivity` | - | todo | |
| `Issue::saving` hook | `app/Modules/Issues/Models/Issue.php:72-86` | model `booted` | Nulls `project_milestone_id` when the milestone does not belong to the issue project | - | done | `issues::milestone::effective(ws, previous, project_id, milestone_id)`, called by every write path before `ws.create`/`ws.update` (a model hook has no door). `milestone_rule_five_cases`, `milestone_rule_on_update_follows_the_new_project`, `leak_milestone_of_another_workspace_is_nulled`. |
| `ProjectMilestone::deleting` hook | `app/Modules/Projects/Models/ProjectMilestone.php:39` | model `booted` | Nulls `project_milestone_id` on the milestone's issues (cross-scope write) | - | n/a | D45: no route or tool deletes a single milestone (the trash is a bulk update, the force delete a foreign key `SET NULL`); task 3.3 pins the real path. If Phase 6 adds a milestone delete, it must release the issues. |
| `IssueActivityRecorder`, `ProjectActivityRecorder` | `app/Modules/Issues/Support/IssueActivityRecorder.php`, `app/Modules/Projects/Support/ProjectActivityRecorder.php` | called inline | Write `issue_activities` / `project_activities` rows for field changes; feed the Telegram observers and the activity feed on the detail pages | - | done | `IssueActivityRecorder` is `issues::activity` (`created`, `archived`, `snapshot`, `record`, `resource_added`, `resource_removed`), one test per `kind` in `tests/issues_activity.rs`; names come through the door (D2, a leak fixed: foreign names record `null`). `ProjectActivityRecorder` is `projects::activity` (`log`, `created`, `record`, `milestone_added`, `milestone_updated`, `snapshot`); the controller-written kinds of the member, label, resource and trash routes (3.3, 3.5) go through `log`. `tests/Feature/Activity/ActivityRecorderTest.php` (4 cases). |

### 5.4 Listeners and events

| Item | PHP file | What it does | Rust | Status | Notes |
|---|---|---|---|---|---|
| `CaptureMcpClientMetadata` on Passport `AccessTokenCreated` | `app/Listeners/CaptureMcpClientMetadata.php` (registered AppServiceProvider.php:38) | `updateOrInsert` into `oauth_client_metadata` (user agent, platform, browser, ip) per user+client | `src/oauth` stores UA and IP on `oauth_access_tokens` | n/a | Replaced by design (deviation "User-Agent and IP are columns of `oauth_access_tokens`"). The platform/browser labels belong to Settings -> Developer (Phase 6). |
| Custom domain events | none | The app defines no events; only Passport's `AccessTokenCreated` is listened to | - | n/a | Nothing to port. |
| Fortify events (`Registered`, `PasswordReset`, `TwoFactor*`, `Verified`) | vendor | Fired by Fortify routes; no app listener | - | n/a | No app behaviour attached. |

### 5.5 Scheduled tasks

| Item | PHP source | What it does | Rust | Status | Notes |
|---|---|---|---|---|---|
| (none) | `routes/console.php`, `bootstrap/app.php` | No `Schedule::`, no `withSchedule`. Only the stock `inspire` closure command exists. | - | n/a | ⚠ Nothing prunes `sessions`, `github_webhook_events` (every delivery incl. invalid signatures is stored), `oauth_*` tokens, `telegram_*`, soft-deleted rows. Rust deviation list also notes expired OAuth rows accumulate until a prune job exists. |

### 5.6 Console commands

| Command | PHP file | What it does | Rust | Status | Notes |
|---|---|---|---|---|---|
| `user:create` | `app/Console/Commands/CreateUserCommand.php` | Interactive (Laravel Prompts): name, email, password + confirmation, optional workspace and role (`admin`/`member`/`guest`); creates user with `email_verified_at` set and a `workspace_members` row, in one transaction. Refuses to run non-interactively. | `src/console/user_create.rs` | done | Prompts (`Nombre`, `Email`, `Contraseña` hidden, `Confirma la contraseña` hidden, `Workspace` with `Ninguno`, `Rol` default `member`, `¿Crear el usuario?`), rules (name, email unique, `password` default rule), `email_verified_at` set, bcrypt at `BCRYPT_ROUNDS`, exit codes and `--no-interaction` refusal as PHP. The workspace step uses the door's console-only `list_workspaces_for_operator` and `add_member_as_operator` (`docs/framework-notes.md`, isolation rule 17; the arch rule `operator-only` keeps them in `src/console/**`): `No hay workspaces todavía: el usuario se creará sin pertenencia.` when there are none, `name (role)` in the summary, and the user plus the `workspace_members` row (`firstOrCreate`, `joined_at` now) in one transaction. Password strength = the app's default `password` rule; production strictness comes from `password_defaults` in `src/app.rs` (pinned by `tests/user_create_password_rule.rs`). Success and notice lines go to stdout as in PHP; errors and warnings go to stderr (PHP writes them to stdout). Messages for failed rules are the framework's (`The email field must be a valid email address.`). PHP test: `tests/Feature/Console/CreateUserCommandTest.php` (6 cases); Rust: `tests/user_create.rs`. |
| `inspire` | `routes/console.php` | Prints a quote | - | n/a | Stock scaffold demo command, no contract; not ported (the scaffold copy and its hourly schedule were removed). |

## 6. Integrations

### 6.1 GitHub OAuth (Socialite): sign-in and account linking

| Item | PHP source | Behaviour | Rust | Status | Notes |
|---|---|---|---|---|---|
| Redirect | `GithubOAuthController@redirect` (`gh/redirect`) | Needs `services.github.client_id`; `?intent=connect` requires a session, otherwise `login`; stores `gh_intent` in session; scopes `read:user`, `user:email`, `read:org`. | `src/http/handlers/github_oauth.rs` | done | Plus a per-attempt `state`. Login page link now works. |
| Callback, sign-in | `GithubOAuthController@callback` | Finds user by `github_id`; else adopts an existing user with the same email (line 112); never creates users; `Auth::login(remember: true)` then `intended('/issues')` (line 128). | `github_oauth::callback` | done | 2FA challenge enforced (deviation); PHP already requires the verified primary email (Socialite `getEmailByToken`); adoption refused for accounts linked to another GitHub id. Tests in `tests/github_oauth.rs`. |
| Callback, connect | same | Links `github_id`, `github_login`, `github_avatar_url` to the session user unless that GitHub id belongs to another user. | `github_oauth::connect` | done | Mirrors PHP; a failure goes to `/settings/profile` (404 until Phase 6). |
| Disconnect | `@disconnect` (`DELETE gh/disconnect`) | Nulls the three columns. | `github_oauth::disconnect` | done | `tests/Feature/Settings/ProfileGithubLinkTest.php` (2 cases) ported. |
| Config | `config/services.php` `github` | `GITHUB_CLIENT_ID` / `GITHUB_CLIENT_SECRET` / redirect. | `src/config/services.rs` `Github`, `src/actions/github_oauth.rs` | done | Framework HTTP client, faked in tests; callback is `APP_URL/gh/callback` (`GITHUB_REDIRECT` not read). |

### 6.2 GitHub App (installation, webhook, sync)

| Item | PHP source | Behaviour | Rust | Status | Notes |
|---|---|---|---|---|---|
| App JWT | `GithubAppService.php:35-59` | RS256 JWT, 10 minute lifetime, signed with the App private key (inline `GITHUB_APP_PRIVATE_KEY` with `\n` normalisation, or a `.pem` path); `Firebase\JWT\JWT`. | - | todo | Rust needs an RS256 signer crate. |
| Installation token | `GithubAppService.php:106` | JWT -> installation access token, cached 50 minutes. | - | todo | |
| Install flow | `GithubAppController@install`, `@installCallback` | Redirect to the App install URL with `state` = workspace slug; callback `updateOrCreate`s `github_installations` by `installation_id`, loads metadata with the JWT, runs an initial sync. | - | todo | ⚠ `state` unsigned, no membership check (GithubAppController.php:56-58). No owner/admin role check anywhere in this controller. |
| Reconcile / sync | `@reconcile`, `@sync` | Pull installations/repos; sync repos, branches, open PRs and link PRs to issues (`LinkPullRequestAction`). | - | todo | `tests/Feature/Github/GithubAppControllerTest.php` (6), `GithubAppServiceTest.php` (6), `LinkPullRequestActionTest.php` (5). |
| Webhook endpoint | `POST gh/webhook` -> `GithubWebhookHandler::handle` | Reads `X-GitHub-Event`, `X-GitHub-Delivery` (uuid synthesised when absent), `X-Hub-Signature-256`; HMAC-SHA256 with `services.github_app.webhook_secret`, constant-time compare (`GithubAppService.php:391`); empty secret or header = invalid. Persists the delivery in `github_webhook_events` BEFORE the check (so invalid ones are stored), then 401 `invalid signature` or 422 on other rejects. | - | todo | ⚠ Public, no `web` group, CSRF-exempt (bootstrap/app.php:36). In Rust it must be registered outside the `web` group like the OAuth endpoints (framework-notes "OAuth endpoints"). |
| Webhook events handled | `GithubWebhookHandler.php:58-65` | `installation` (`suspend`, `unsuspend`, `deleted` actions update `github_installations`), `installation_repositories`, `pull_request` (links PR; ignores other actions), `push`/`create`/`delete` (acknowledged; derived data by `GithubEventIngester`), `ping`, anything else `handled=true, reason=ignored`. | - | todo | `GithubEventIngester` derives repos/branches/PRs from the stored payload and can replay history. |
| Team -> repo mapping | `GithubAppService.php:462,483` | Maps a team key to `github_repo_full_name` across ALL workspaces. | - | todo | ⚠ Cross-workspace read by key (see 7.6): two workspaces with the same team key collide. |
| Settings page | `GithubIntegrationSettingsController` (`workspace/github`) | Inertia `workspace/Github` with installations, teams, branches, pulls, events. | - | todo | Phase 5. |
| Issue links | `GithubLinkController` (`github-links`) | Manual link/unlink of a branch or PR to an issue/project. | - | todo | |

### 6.3 Telegram

| Item | PHP source | Behaviour | Rust | Status | Notes |
|---|---|---|---|---|---|
| Bot config | `config/services.php` `telegram` | `TELEGRAM_BOT_TOKEN`, global channel `TELEGRAM_AIMS_CHAT_ID`, `batch_window` 60 s, `batch_max_wait` 300 s. | - | todo | |
| Per-workspace settings | `Workspace.settings.telegram.{enabled,chat_id}`, edited via `PATCH /workspace/{slug}` (`telegram_enabled`, `telegram_chat_id`; WorkspaceWriteController.php:89-116), shown on `workspace/Settings` | `WorkspaceTelegram::resolveChatId`: needs the bot token, `enabled === true`, then the workspace chat id, else the global channel. | - | todo | ⚠ Enabled with an empty chat id falls back to the GLOBAL channel (WorkspaceTelegram.php:35): events of one workspace land in the shared chat. |
| Batching | `TelegramBatcher::enqueue` | Per workspace: row lock, create or extend the batch (`flush_at = min(now + window, first_event_at + max_wait)`), append a `telegram_pending_events` row, dispatch `FlushTelegramBatchJob` delayed to `flush_at` after commit; race on create is caught and re-locked. | - | todo | `tests/Feature/Telegram/TelegramBatcherTest.php` (4), `FlushTelegramBatchJobTest.php` (5), `TelegramFeedTest.php` (13). |
| Message building | `TelegramBatchMessage::build`, `*TelegramFormatter`, `IssueMentionResolver` | Groups events into HTML messages (Telegram 4096 limit handling), mentions via `User.telegram_username` (`TelegramUsername` value object + cast). | - | todo | `tests/Unit/Telegram/TelegramBatchMessageTest.php` (5), `IssueMentionResolverTest.php` (7), `UserTelegramUsernameCastTest.php` (5). Profile field edited on `settings/profile`. |

### 6.4 Mail (see 5.2 for each Notification)

| Item | PHP source | Behaviour | Rust | Status | Notes |
|---|---|---|---|---|---|
| Notification mails | 7 classes in `Modules/*/Notifications` | Queued `MailMessage` with the Blade view `emails.notification`; Spanish copy. | `src/modules/workspaces/mails.rs` (3 of 7) | partial | The three workspace mails (invitation, join request, join decision) are done in Task 1.5 with a port of the layout (`resources/views/mail/workspace.html`); the four issue and project mails wait for Phase 5. |
| Fortify mails | `ResetPassword`, `VerifyEmail` (vendor) | Password reset link; email verification (inert, `User` is not `MustVerifyEmail`). | `src/mail.rs`, `resources/views/mail/notification.html` | done | Sent synchronously, as PHP (not `ShouldQueue`). Subject, sender, recipient and text body equal fixtures `mail-password-reset.json`/`mail-verify-email.json`; HTML equal in visible text and links (framework layout, deviation). |
| Mailer config | `config/mail.php` | Default mailer `log`. | `MAIL_MAILER=log` default; `MAIL_MAILER=resend` + `RESEND_API_KEY` (framework transport) | done | Same default. Resend configured, not exercised (framework-notes "Mail"). |

### 6.5 Media and attachments (spatie/laravel-medialibrary 11)

| Model | Collection | Upload route | Download | Rust | Status | Notes |
|---|---|---|---|---|---|---|
| `IssueResource` (`HasMedia` via `InteractsWithMedia`) | `attachment`, disk `public` | `POST issues/{identifier}/resources` (IssueResourceController.php:54), `DELETE issues/{identifier}/resources/{id}` | URL from `getFirstMedia('attachment')` in `IssueDetailController.php:223` (public disk URL) | - | done | Task 2.4. Rows carry `is_plan`, `url` (link) and optionally one uploaded file. |
| `ProjectResource` | `attachment`, disk `public` | `POST projects/{slug}/resources` (ProjectResourceController.php:53), `DELETE .../{id}` | `ProjectDetailController.php:270` | - | todo | |
| `CycleResource` | `attachment`, disk `public` | `POST cycles/{number}/resources` (CycleResourceController.php:46), `DELETE .../{id}` | `CycleDetailController.php:253` | - | todo | |
| `Attachment` (legacy table) | - | none | none | - | n/a | Unused model (see section 4). |
| `media` table | - | - | - | migrated | partial | Model, `media::url` and `media::files` serve issue resources (Task 2.4); projects and cycles come in Phase 3. No `config/media-library.php` in PHP (package defaults). |

### 6.6 Observability

| Item | PHP source | Behaviour | Rust | Status | Notes |
|---|---|---|---|---|---|
| Nightwatch | `laravel/nightwatch` in `composer.json`, `NIGHTWATCH_TOKEN` in `.env.example` | Server-side APM agent. | - | n/a | Dropped by design (port brief). |
| Cronitor RUM | `resources/js/lib/cronitorRum.ts`, `resources/js/app.ts`, env `VITE_CRONITOR_CLIENT_KEY` | Browser-only real-user monitoring snippet; no server code. | frontend files copied verbatim | n/a | Frontend only; nothing to port server-side. |
| Wayfinder | `laravel/wayfinder` -> `resources/js/routes`, `actions` | Generated typed route helpers. | Committed static files; generator proposed in framework-notes | n/a | No generator. Drift check in CI: `tests/route_drift.rs` compares the route table with these files (framework-notes "Issues (Phase 2)", Task 2.10). |

## 7. Middleware and cross-cutting

### 7.1 Middleware

Web group in PHP (`bootstrap/app.php`): Laravel defaults plus, appended in this order, `HandleAppearance`, `ResolveWorkspace`, `RequireWorkspace`, `HandleInertiaRequests`, `AddLinkHeadersForPreloadedAssets`. Module route files add `['web', 'auth', 'verified']`.

| Middleware | PHP file / where | What it does | Rust | Status | Notes |
|---|---|---|---|---|---|
| `ResolveWorkspace` | `app/Core/Http/Middleware/ResolveWorkspace.php` | For authenticated users picks the workspace from route `{workspace}` slug, else session `current_workspace_id`, else first membership (by `workspace_members.id`); 403 when not a member; binds `current.workspace` in the container and stores the id in the session. | `CurrentWorkspace` extractor + middleware, `src/core/workspace.rs` | done | `tests/workspace_scope.rs` (24 cases). PHP route `{workspace}` slug resolution: no PHP route uses it today. Left-workspace 403 deviation is documented (logout is exempt here). |
| `RequireWorkspace` | `app/Core/Http/Middleware/RequireWorkspace.php` | Authenticated user with no workspace is redirected to `onboarding`, except route names `onboarding, workspaces.store, workspace.switch, invitations.accept(.show), logout, dashboard` and prefixes `login, register, logout, forgot-password, reset-password, email, user/confirm-password, two-factor-challenge, invite, invitations, onboarding, workspaces, gh, build, storage, settings`; JSON requests pass through. | `require_workspace` (`src/http/middleware/onboarding_gate.rs`), right after `resolve_workspace` | done | Same order and allow-list as PHP (route names by handler, prefixes by `resembles`), JSON requests pass, an unknown URL stays a 404. `a_user_without_a_workspace_is_sent_to_onboarding`, `the_onboarding_gate_lets_through_what_php_lets_through`, replay cases `loner_*`. A JSON request that passes still meets the `CurrentWorkspace` extractor's `403` on handlers that need a workspace (PHP's controllers there answer an empty page). |
| `HandleAppearance` | `app/Http/Middleware/HandleAppearance.php` | Shares the `appearance` cookie (`light`/`dark`/`system`) with Blade. | `handle_appearance` (`src/http/middleware/appearance.rs`) + `resources/views/app.html` | done | Cookie value selects one of three fixed strings (anything else is `system`), shared with the root view; `dark` class server-side, inline media-query script for `system`. `tests/appearance.rs` (7, includes the 404 page). |
| `EncryptCookies` exceptions | `bootstrap/app.php` `encryptCookies(except: ['appearance','sidebar_state'])` | Two cookies stay readable by JS/Blade. | `EncryptCookies::except(["appearance", "sidebar_state"])` in `src/app.rs` | done | Both exempt; `sidebar_state` is read for `sidebarOpen` (`shared_props_have_the_php_shape`), `appearance` by `handle_appearance` (`appearance_cookie_is_not_encrypted`). |
| `HandleInertiaRequests` | `app/Http/Middleware/HandleInertiaRequests.php` | Root view `app`; shares `name`, `auth.user`, lazy `workspace` (teams with current/upcoming cycle number, favourites up to 50, role, colour), lazy `user_workspaces`, `sidebarOpen` (cookie `sidebar_state`). | `src/http/middleware/handle_inertia_requests.rs` | done | Task 7: every shared prop real; `workspace`/`user_workspaces` lazy as in PHP; `status` moved to the page props of `auth/Login`, `auth/ForgotPassword` and `auth/VerifyEmail` (Fortify's views), Task 7 and Task 1.1. `shared_props_have_the_php_shape`, `issues_index_matches_the_php_contract`, `login_page_renders_the_vue_login_component`. ⚠ PHP's two cycle queries per team (N+1) are two queries for all teams here. |
| CSRF exception | `bootstrap/app.php` `validateCsrfTokens(except: ['gh/webhook'])` | Webhook is signature-verified. | `PreventRequestForgery` is in the Rust `web` group | todo | Register `gh/webhook` outside the `web` group (as done for `/oauth/*`). |
| `AddLinkHeadersForPreloadedAssets` | `bootstrap/app.php` | Adds `Link: rel=preload` headers for Vite assets. | Rust `vite()` helper emits entry tags only | n/a | Deviation (fonts/preload are plain tags in the root template). |
| `EnsureModuleActive` (alias `module`) | `app/Core/Http/Middleware/EnsureModuleActive.php`, alias in `CoreServiceProvider.php:23` | 404 when a module slug is not registered. | - | n/a | ⚠ Dead code: no route uses the `module` alias. |
| `auth` | Laravel | Redirect guests to `login` (JSON: 401). | `Authenticate` | done | `guest_is_sent_to_login`. |
| `guest:web` | Laravel | Redirect authenticated users away from login/reset. | `RedirectIfAuthenticated` | done | Used on `/login`, `/forgot-password`, `/reset-password` (`reset_pages_are_for_guests_only`). |
| `verified` | Laravel | Requires verified email for `MustVerifyEmail` users. | none (only `Authenticate`) | n/a | `User` does not implement `MustVerifyEmail` (User.php:18), so it never blocks; deviation "verified middleware". |
| `auth:api` + `ReorderJsonAccept` + `AddWwwAuthenticateHeader` on `/mcp` | `routes/ai.php`, laravel/mcp | Bearer (Passport) guard, Accept reordering, `WWW-Authenticate` header. | `McpTokens` guard + `mcp_challenge`, `src/http/guards.rs` | done | `tests/oauth.rs`, `tests/mcp_protocol.rs`. |
| `password.confirm` | Fortify / Laravel | Requires recent password confirmation (`user/confirm-password`) before `settings/security` and all two-factor endpoints. | `require_password`, `src/http/middleware/password_confirmation.rs` | done | `auth.password_confirmed_at` vs `AUTH_PASSWORD_TIMEOUT` (10800 s); JSON 423, else redirect with the intended URL. On the 7 two-factor endpoints; `settings/security` gets it in Phase 6. `password_confirm_guards_every_two_factor_endpoint`, `password_confirm_expires`. |
| `signed` | Laravel | Signed URL for `email/verify/{id}/{hash}`. | `ValidateSignature` | done | Checked before the throttle, as PHP. `tampered_verification_link_is_refused`. |
| `throttle:6,1` / `10,1` | routes | Per-minute throttles: verification send 6, `settings/password` 6, `settings/developer/tokens` store 10, `invite/{token}` 10 (guest). | `Throttle::per_minute(6)` on the verification routes | partial | Verification routes done; `settings/password`, `settings/developer/tokens`, `invite/{token}` with their phases. See 7.4. |

### 7.2 Policies, gates and authorization

There are no `Policy` classes and no `Gate::define` calls (`grep` over `app/`). Authorization is inline:

| Pattern | Where | Rust | Status | Notes |
|---|---|---|---|---|
| Owner/admin only (`in_array($membership->role, ['owner','admin'])`) | `WorkspaceWriteController.php:82`, `InvitationWriteController.php:35`, `JoinRequestController.php:33,78`, `TeamWriteController.php:36`, `TeamMemberWriteController.php:73`, `WorkspaceUserSearchController.php:29` | - | todo | Roles: `owner`, `admin`, `member`, `guest` (invitations accept `admin,member,guest`). Rust offers `#[policy]`. |
| Membership only (any role, `guest` included) | Issue, project, cycle, initiative, view, favourite, label, graph write controllers; all MCP tools | - | todo | ⚠ No role check found in these controllers, so a `guest` member can write issues, projects, cycles and labels in PHP. Preserve or decide explicitly. |
| No role check at all | `GithubAppController` (`gh/install`, `gh/reconcile`, `gh/sync`) | - | todo | ⚠ Any member can connect or sync the GitHub App. |
| Manual membership check on a non-scoped binding | `PlanRawController.php:20-23` | - | todo | `Plan` is bound by id without the workspace scope. |
| `abort(401)` on null user inside `auth` routes | 22 `abort(403)`/`AccessDeniedHttpException` sites, 5 `abort_if/unless` | - | todo | Defensive; unreachable behind `auth`. |

### 7.3 Form requests and validation

| Item | PHP file | What it validates | Rust | Status | Notes |
|---|---|---|---|---|---|
| `ProfileUpdateRequest` | `app/Http/Requests/Settings/ProfileUpdateRequest.php` | name, email (unique except self), telegram username | - | todo | Uses `ProfileValidationRules`. |
| `PasswordUpdateRequest` | `.../PasswordUpdateRequest.php` | current password + new password rules | - | todo | `Password::defaults` is strict only in production (AppServiceProvider.php). |
| `ProfileDeleteRequest` | `.../ProfileDeleteRequest.php` | password confirmation for account deletion | - | todo | |
| `TwoFactorAuthenticationRequest` | `.../TwoFactorAuthenticationRequest.php` | Fortify state check for the security page | - | todo | |
| Fortify actions | `app/Actions/Fortify/CreateNewUser.php`, `ResetUserPassword.php` | Registration is not enabled (no route); reset action sets the password | `new_password::store` (`NewPassword` rules) | partial | `ResetUserPassword` ported (rules after the token check, `forceFill` + save, `CompletePasswordReset` rotates `remember_token`). `CreateNewUser` is unreachable. |
| Inline `$request->validate` | every module controller and MCP tool schema | Per-endpoint rules (e.g. `role` must be `lead` or `member`) | `Valid<T>` available | todo | Ported alongside each controller. |

### 7.4 Rate limiters

| Limiter | Where | Limit | Rust | Status | Notes |
|---|---|---|---|---|---|
| `login` | `FortifyServiceProvider.php:85`, `throttle:login` on `POST /login` | 5/min keyed by lower-cased email plus IP (transliterated) | handler-side limiter, `src/http/handlers/auth.rs` | partial | Token bucket vs fixed window; counts after validation (deviation list). |
| `two-factor` | `FortifyServiceProvider.php:81` | 5/min by session `login.id` | handler-side limiter, `src/http/handlers/two_factor_challenge.rs` | partial | Same key and count; token bucket vs fixed window. `challenge_is_rate_limited`. |
| `throttle:6,1` | `email/verification-notification`, `email/verify/{id}/{hash}`, `settings/password` | 6/min | `Throttle::per_minute(6)`, unnamed, so one counter per user for every such route, as PHP | partial | Verification routes done (`verification_routes_share_the_6_per_minute_throttle`); token bucket, not fixed window. `settings/password` is Phase 6. |
| `throttle:10,1` | `invite/{token}` (GET+POST), `settings/developer/tokens` store | 10/min | `Throttle::per_minute(10)` on both `invite/{token}` routes (one counter, as PHP's unnamed throttle) | partial | Link routes done (`the_link_routes_stop_at_ten_requests_a_minute_per_address`, `the_link_routes_are_throttled_after_ten_requests`); token bucket, not fixed window. The POST also draws on the per-address `guest-ip` bucket (`accepting_draws_on_the_per_address_bucket_of_the_guest_posts`). `settings/developer/tokens` is Phase 6. |
| `throttle` (default) | `oauth/token`, `oauth/device/code` | Passport default | `Throttle::per_minute(600)` + per-client 60/min in handler | done | `token_limit_is_per_client_and_ip`. |
| `oauth/register` | laravel/mcp | none in PHP | 10/min per IP in Rust | done | Rust addition (deviation list). |

### 7.5 Exception handling and other global configuration

| Item | PHP source | Behaviour | Rust | Status | Notes |
|---|---|---|---|---|---|
| `withExceptions` | `bootstrap/app.php` | Empty closure: no custom handling. HTTP errors render Laravel's default views (JSON for `Accept: application/json`). | Inertia `Error` page for web routes (`HandleInertiaRequests::error_page`) | n/a | Deliberate deviation ("Error pages"). |
| `Passport` scopes | `AppServiceProvider.php` `configurePassportScopes` | Scopes `mcp`, `mcp:use`; default scope `mcp`; authorize view `mcp::authorize`. | `src/oauth`, consent page `oauth/Authorize.vue` | done | `mcp_requires_scope_mcp`. |
| `Password::defaults` | `AppServiceProvider.php` | Production only: min 12, mixed case, letters, numbers, symbols, uncompromised. | `password_defaults` in `src/app.rs` (`PasswordRule` instance) | partial | Same split by environment; `uncompromised` omitted (framework has none; deviation). `production_requires_strong_passwords`, `password_rules_run_only_after_the_token_is_accepted`. |
| `DB::prohibitDestructiveCommands` | `AppServiceProvider.php` | In production blocks `migrate:fresh` etc. | - | n/a | Rust migrations are forward-only; no equivalent commands. |
| `Date::use(CarbonImmutable)` | `AppServiceProvider.php` | Immutable dates. | `Timestamp` | n/a | Language-level difference. |
| Module discovery | `app/Core/Support/ModuleDiscovery.php`, `ModuleRegistry`, `*ModuleManifest` | Auto-registers 10 modules and their MCP tools (`ProvidesMcpTools`) and route files. | `src/modules/*`, `mcp_registry()` | partial | Rust modules registered by hand; the registry holds 3 of 40 tools (`current`, `issues-list`, `issues-create`). |
| `WorkspaceScope` | `app/Core/Scopes/WorkspaceScope.php` via `BelongsToWorkspace` | Global `where workspace_id = current` on 8 models (Issue, Project, Team, Graph, GraphNode, Initiative, IssueView, UserFavourite). ⚠ It adds NOTHING when `current.workspace` is not bound (lines 23-31): queue jobs, observers run from jobs, console and any code before `ResolveWorkspace` read all workspaces. | `CurrentWorkspace` door (`src/core/workspace.rs`) | done | Replaced by design; `tests/workspace_scope.rs`, `leaks.rs`, `arch_workspace_scope.rs`. PHP `tests/Unit/Core/WorkspaceScopeTest.php` (5 cases) re-expressed. |
| Route constraint `identifier` | `app/Modules/Issues/routes.php` | `[A-Za-z]+-\d+` on all `issues/{identifier}` routes; `whereNumber` on ids. | - | todo | Keep when porting routes. |

### 7.6 `withoutGlobalScope` / `withoutGlobalScopes` call sites (23)

The Rust port has no global scope. Each site below is a deliberate unscoped read or write that needs an explicit decision (door query, `query_with_trashed`, or a documented allow-list entry). "Filter" says what bounds the query today.

| # | Site | What it reads/writes | Filter in PHP | Cross-workspace? | Suggested Rust decision |
|---|---|---|---|---|---|
| 1 | `app/Modules/Graphs/Actions/IngestGraph.php:69` | `project()` of a graph owner, to learn `workspace_id` | none (owner relation) | no, reads the owner's own workspace id | Derive from the owner loaded through the door. |
| 2 | `.../IngestGraph.php:262` | `GraphNode` by `key_hash` (`existingNodeId`) | `workspace_id` explicit | no | `ws.query::<GraphNode>()`. |
| 3 | `.../IngestGraph.php:402` | `Graph` by owner type/id + title, `lockForUpdate` | owner type/id only, no `workspace_id` | ⚠ only if owner ids collide across types; owner is already workspace-checked | Door query plus `workspace_id`; keep the row lock. |
| 4 | `.../IngestGraph.php:441` | `GraphNode` by `key_hash` (upsert) | `workspace_id` explicit | no | Door. |
| 5 | `app/Modules/Graphs/Support/GraphImpact.php:53` | Nodes by id list | `workspace_id` explicit | no | Door. |
| 6 | `app/Modules/Graphs/Support/GraphMapQuery.php:275` | Base node query for the map | `workspace_id` explicit | no | Door; raw `selectRaw COUNT(DISTINCT)` queries at lines 218/290 also join `graph_references`/`graph_edges`, which the Rust arch test rejects as raw SQL on workspace tables. |
| 7 | `app/Modules/Graphs/Support/GraphScope.php:29` | `Graph` ids in a workspace | `workspace_id` explicit | no | Door. |
| 8 | `.../GraphScope.php:48` | `Project` by slug (excluding trashed) | `workspace_id` + `deleted_at IS NULL` | no | Door (projects soft-delete). |
| 9 | `.../GraphScope.php:59` | `Issue` ids of a project | `workspace_id` explicit | no | Door, include trashed decision (PHP includes soft-deleted issues here: no `deleted_at` filter once the scope is off). |
| 10 | `.../GraphScope.php:84` | `Project` in a `whereHas` for a milestone | `workspace_id` explicit | no | Door through `ProjectMilestone` parent check. |
| 11 | `.../GraphScope.php:91` | `Issue` ids of a milestone | `workspace_id` explicit | no | As 9 (includes soft-deleted). |
| 12 | `app/Modules/Graphs/Support/GraphView.php:169` | Nodes by id (parent chain) | `workspace_id` explicit | no | Door. |
| 13 | `app/Modules/Initiatives/Http/Controllers/InitiativeWriteController.php:171` | Slug uniqueness probe | `workspace_id` + slug | no | Door `exists`. |
| 14 | `app/Modules/Integrations/Github/GithubAppService.php:462` | ALL teams with a repo mapping (`key` -> repo) | none | ⚠ YES, every workspace | Needs a decision: scope the map by installation/workspace; the key can collide between workspaces. |
| 15 | `.../GithubAppService.php:483` | Repo for a team `key` | `key` only | ⚠ YES, first match across workspaces | Same as 14: resolve by workspace. |
| 16 | `app/Modules/Issues/Mcp/Tools/IssuesArchive.php:47` | `Issue` by `team_id` + `number` | team already resolved in the workspace | no (team bounds it) | Door, done (Task 2.8): plain `ws.query::<Issue>()`, same behaviour. ⚠ The call removes only `WorkspaceScope`; `SoftDeletes` still applies, so a trashed issue is NOT found (it answers "not found"), whatever the missing comment suggests. The bypass is redundant here (the team is already resolved in the workspace). |
| 17 | `app/Modules/Issues/Mcp/Tools/IssuesDelete.php:51` | `Issue` by `team_id` + `number` | same as 16 | no | Door, done (Task 2.8): plain `ws.query::<Issue>()`, same behaviour; as 16, trashed issues are not found (`withoutGlobalScope(WorkspaceScope::class)` leaves `SoftDeletes` on). |
| 18 | `app/Modules/Projects/Http/Controllers/ProjectWriteController.php:280` | Restore: un-trash issues of a project in a `deleted_at` window | `project_id` only | no if the project is resolved in the workspace | `ws.query_with_trashed::<Issue>()`; keep in one transaction. Resolved (task 3.3): `ws.restore_all::<Issue>` sees only this workspace's issues; B's issue carrying the id stays as it is (`leak_project_cascades_never_reach_another_workspaces_issue`). |
| 19 | `.../ProjectWriteController.php:490` | Slug uniqueness probe | `workspace_id` + slug | no | Door `exists`. |
| 20 | `app/Modules/Projects/Http/Controllers/TrashController.php:33` | Count of trashed issues per trashed project | `project_id` only | no (projects come from the scoped query) | `query_with_trashed`; N+1 (one count per project), batch it. |
| 21 | `app/Modules/Projects/Models/ProjectMilestone.php:39` | `deleting` hook: `update project_milestone_id = NULL` on issues (`toBase()`) | milestone id only | no | Explicit step in the Rust delete path. Resolved (task 3.3): n/a, no path deletes a single milestone (D45); the project force delete releases the issues through the foreign key. |
| 22 | `app/Modules/Teams/Support/TeamProvisioner.php:106` | Team key uniqueness probe | `workspace_id` + key | no | Door `exists`. |
| 23 | `app/Modules/Workspaces/Mcp/Tools/WorkspacesCreate.php:66` | First team of the just-created workspace | `workspace_id` explicit | no | Door right after provisioning (workspace is not yet "current"). |

Summary: 2 sites read across workspaces without a workspace filter (14, 15); 1 filters by owner reference only (3); the other 20 filter by `workspace_id`, a workspace-resolved parent id, or a uniqueness probe.

Related raw-SQL sites a porter should know (not scope bypasses): `DB::table('oauth_*')` in `DeveloperController` and `PersonalTokenController` (all filtered by `user_id`); `LabelPreviewController.php:34` queries a non-existent table (see routes); `DB::table('issue_labels')`-style raw joins in migrations only; `orderByRaw('CASE WHEN priority = 0 THEN 5 ELSE priority END')` in 6 list/MCP queries (cycle detail, issue list, project detail, milestone detail, board-issues, issues-list), `LOWER(email)` lookups in 4 places, `LOWER(name) = ?` state/milestone lookups in 5 MCP tools.

## 8. PHP tests

96 files under `tests/` in the PHP app: 94 test files with **533** cases (counted as `it(`/`test(` calls plus `public function test_` methods) and 2 support files (`Pest.php`, `TestCase.php`). Rust ports so far: only the cases listed in the Rust column; most PHP areas are not ported yet.
| Test file | Cases | Area | Rust counterpart | Status |
|---|---|---|---|---|
| `tests/Feature/Activity/ActivityRecorderTest.php` | 4 | Issues/Projects activity | `tests/issues_activity.rs` - the two issue cases (`logs_a_created_activity`, `logs_status_changed_and_assigned_from_a_snapshot_record_diff`); the two project cases: `the_recorder_writes_created_and_state_changed` in `tests/projects_write.rs`. | done |
| `tests/Feature/Auth/AuthenticationTest.php` | 6 | Auth | `tests/auth.rs` + `tests/two_factor.rs` - all 6 (`users_with_two_factor_enabled_are_redirected_to_two_factor_challenge`). | done |
| `tests/Feature/Auth/EmailVerificationTest.php` | 6 | Auth | `tests/email_verification.rs` - all 6; the `Verified` event assertions are dropped (no listener in PHP, the framework dispatches none). | done |
| `tests/Feature/Auth/GithubOAuthTest.php` | 7 | Auth | - | todo |
| `tests/Feature/Auth/LoginRenderTest.php` | 2 | Auth | `tests/auth.rs` - `login_page_renders_the_vue_login_component` + fixture comparison. | partial |
| `tests/Feature/Auth/PasswordConfirmationTest.php` | 2 | Auth | `tests/password_confirmation.rs` - both. | done |
| `tests/Feature/Auth/PasswordResetTest.php` | 5 | Auth | `tests/password_reset.rs` - all 5 (mail fake instead of `Notification::fake`). | done |
| `tests/Feature/Auth/RegistrationTest.php` | 2 | Auth | - | todo |
| `tests/Feature/Auth/TwoFactorChallengeTest.php` | 2 | Auth | `tests/two_factor.rs` - both. | done |
| `tests/Feature/Console/CreateUserCommandTest.php` | 6 | Console | `tests/user_create.rs` (11 cases), `tests/user_create_password_rule.rs` (1) | partial |
| `tests/Feature/Auth/VerificationNotificationTest.php` | 2 | Auth | `tests/email_verification.rs` - both. | done |
| `tests/Feature/Cycles/CycleDetailControllerTest.php` | 7 | Cycles | `tests/cycles.rs` (`php_cases`) | done |
| `tests/Feature/Cycles/CycleListControllerTest.php` | 5 | Cycles | `tests/cycles.rs` (`php_cases`) | done |
| `tests/Feature/Cycles/CycleWriteControllerTest.php` | 6 | Cycles | `tests/cycles.rs` (`php_cases`) | done |
| `tests/Feature/DashboardTest.php` | 2 | Core | `tests/auth.rs` - guest redirect and authenticated redirect (`home_redirects_authenticated_users`); `tests/issues_index.rs` - `login_redirect_chain_lands_on_the_issues_page`. | done |
| `tests/Feature/ExampleTest.php` | 1 | Core | `tests/welcome.rs` | done |
| `tests/Feature/Favourites/HandleInertiaPayloadTest.php` | 3 | Favourites | - | todo |
| `tests/Feature/Favourites/IssueDetailWithFavouriteStarTest.php` | 2 | Favourites | - | todo |
| `tests/Feature/Favourites/ToggleTest.php` | 9 | Favourites | - | todo |
| `tests/Feature/Github/GithubAppControllerTest.php` | 6 | GitHub | - | todo |
| `tests/Feature/Github/GithubAppServiceTest.php` | 6 | GitHub | - | todo |
| `tests/Feature/Github/LinkPullRequestActionTest.php` | 5 | GitHub | - | todo |
| `tests/Feature/Graphs/GraphApiTest.php` | 9 | Graphs | - | todo |
| `tests/Feature/Graphs/GraphImpactTest.php` | 8 | Graphs | - | todo |
| `tests/Feature/Graphs/IngestGraphTest.php` | 12 | Graphs | - | todo |
| `tests/Feature/Graphs/MapPageTest.php` | 2 | Graphs | - | todo |
| `tests/Feature/Issues/InboxControllerTest.php` | 5 | Issues | - | done |
| `tests/Feature/Issues/IssueDetailControllerTest.php` | 7 | Issues | `tests/issues_show.rs` | partial | 6 ported; the `->todo()` children test is now real (D6); "includes linked PR rows" waits for Phase 5 (D8). |
| `tests/Feature/Issues/IssueListControllerTest.php` | 13 | Issues | `tests/issues_index.rs` - 12 cases in `issues_index_honours_each_filter` (list, assignee me/unassigned/id, state, priority, project, one and two labels, group, defaults, sort=updated); the onboarding redirect (a user without workspace goes to `/onboarding`, as PHP) and the 403 for a session that points at a workspace the user left are in `issues_index_requires_membership`. The earlier 403 deviation for a workspace-less user was removed by Task 1.4. All 13 cases mapped (checked in the Phase 2 close-out). | done |
| `tests/Feature/Issues/IssueWriteControllerTest.php` | 11 | Issues | `tests/issues_write.rs` (the 11 cases are fixture cases: store_minimal, store_missing_title, store_unknown_team, update_title, update_priority, update_state_started/completed/canceled_stamps, update_labels_replace, update_state_of_another_team_aborts) | done |
| `tests/Feature/Mcp/Graphs/GraphsMapTest.php` | 7 | Graphs | - | todo |
| `tests/Feature/Mcp/Graphs/GraphsSchemaTest.php` | 5 | Graphs | - | todo |
| `tests/Feature/Mcp/Graphs/GraphsToolsTest.php` | 9 | Graphs | - | todo |
| `tests/Feature/Mcp/Issues/BoardIssuePresentationTest.php` | 6 | MCP | `src/modules/issues/mcp/board.rs` unit tests (branch names, slug, priority labels) and the `board_*` fixture cases (row, nulls, state row, stored branch) | done |
| `tests/Feature/Mcp/Issues/BoardIssuesTest.php` | 16 | MCP | `tests/mcp_tools.rs` `board_issues_*` and `board_issue_*` fixture cases (view, query with `%` `_` `!` accents and identifiers, filters, limit bounds, other workspace, malformed identifier), `tests/leaks.rs` | done |
| `tests/Feature/Mcp/Issues/IssueGraphTest.php` | 2 | MCP | `tests/mcp_tools.rs` `issues_get_rich`, `issues_get_plain` (blocks, blocked_by, related, duplicate_of, empty lists) | done |
| `tests/Feature/Mcp/Issues/IssueMilestonesTest.php` | 13 | MCP | `tests/mcp_tools.rs` - `issues_create_milestone_rules` (create by name/id, other project, no project, ambiguous) and the fixture `issues_list_filter_milestone`; the issue cases of `issues-update` (`tests/mcp_issues_write.rs`: by name/id, unlink, project move drops or takes the milestone, other project, ambiguous, activity `milestone_set`/`milestone_unset`); the `projects-get` and milestone-deletion cases are Phase 3. | partial |
| `tests/Feature/Mcp/Issues/IssuesLabelsTest.php` | 9 | MCP | `tests/mcp_tools.rs` - create cases: `issues_create_reports_unknown_labels`, `issues_create_assignee_must_be_a_member`; update cases: `update_reports_unknown_labels_and_refuses_a_non_member_assignee` (`tests/mcp_issues_write.rs`); `tests/mcp_issues_actions.rs` - `issues_create_matches_existing_labels_case_insensitively`, `creates_only_the_missing_labels_with_labels_ensure`, `is_idempotent_when_labels_ensure_runs_twice`; `labels_list_eng` ports the `labels-list` case; "accepts `me` as the assignee" is `issues_create_happy_path` (`tests/mcp_tools.rs`, the stored assignee is the caller). All 9 cases mapped (checked in the close-out). | done |
| `tests/Feature/Mcp/Issues/IssuesLinkTest.php` | 8 | MCP | `tests/mcp_issues_write.rs`, one PHP test each: 1 blocks edge in the stated direction = `link_creates_a_blocks_edge_in_the_stated_direction` (+ `issues_link_blocks`); 2 removes with remove=true = `link_removes_an_edge_and_a_related_edge_from_either_side` (+ `issues_link_remove`); 3 symmetric related removed from either side = same test (+ `issues_link_remove_related_from_the_far_end`); 4 self-link = `link_refuses_a_self_link_a_duplicate_a_reverse_related_and_a_missing_removal` (+ `issues_link_self`); 5 duplicate edge, 6 reverse related, 7 missing removal = the same test (+ `issues_link_blocks_again_is_refused`, `issues_link_related_in_the_reverse_direction_is_refused`, `issues_link_remove_a_missing_edge`); 8 issue of another workspace = `leak_mcp_issues_link` (+ `issues_link_target_of_another_workspace`). | done |
| `tests/Feature/Mcp/Issues/IssuesScrumFieldsTest.php` | 10 | MCP | `tests/mcp_tools.rs` - create cases (criteria required/skipped/heading/Gherkin/Spanish, estimate and parent, unknown parent); the 2 update cases (`update_attaches_and_detaches_a_parent_and_refuses_itself`). | partial |
| `tests/Feature/Mcp/Issues/IssuesStartTest.php` | 12 | MCP | `tests/mcp_issues_actions.rs` (11 tests; the 12th, "is registered", is `tests/mcp_contract.rs`) | done |
| `tests/Feature/Mcp/McpPlanReadTest.php` | 1 | MCP | `tests/mcp_issues_read.rs` `issues_get_inlines_a_plan_up_to_200_kib_only` and the `plan` fields of `issues_get_rich` | done |
| `tests/Feature/Mcp/PlanAttachmentTest.php` | 5 | MCP | `tests/mcp_tools.rs` - HTML plan with libs, invalid libs, md with libs; demotion: `update_demotes_the_previous_plan_and_counts_versions`; the project plan waits for `projects-create`. | partial |
| `tests/Feature/Mcp/Planning/CyclesSprintReviewTest.php` | 3 | Cycles | - | todo |
| `tests/Feature/Mcp/Planning/ProjectsGraphTest.php` | 4 | MCP | - | todo |
| `tests/Feature/Mcp/Planning/ProjectsScrumGateTest.php` | 6 | MCP | - | todo |
| `tests/Feature/Mcp/Planning/WorkspaceScopingTest.php` | 4 | MCP | `tests/mcp_tools.rs` - the slug rules through `current`/`issues-create` (`explicit_foreign_slug_is_an_error_not_a_fallback`); the planning read tools are not ported. | partial |
| `tests/Feature/Mcp/Server/InstructionsTest.php` | 6 | MCP | `tests/mcp_protocol.rs` - `initialize` matches the PHP fixture; instruction text content not asserted from PHP cases. | partial |
| `tests/Feature/Mcp/Server/ServerPrimitivesTest.php` | 8 | MCP | `tests/mcp_protocol.rs` - Protocol part (initialize, tools/list shape, resources, prompts) with test doubles; the real primitives are not registered. | partial |
| `tests/Feature/Mcp/Workspaces/BoardOverviewTest.php` | 8 | MCP | - | todo |
| `tests/Feature/Mcp/Workspaces/CurrentWorkspaceSafetyTest.php` | 7 | MCP | `tests/mcp_tools.rs` (`current_*` fixtures, `no_slug_uses_first_membership_by_id`), `tests/leaks.rs` (`leak_mcp_current`) - 6 of 7; "same slug-listing error from other tools" does not hold for `issues-list` (PHP quirk). | partial |
| `tests/Feature/Mcp/Workspaces/WorkspacesCreateTest.php` | 7 | MCP | - | todo |
| `tests/Feature/Notifications/EmailNotificationsTest.php` | 8 | Notifications | - | todo |
| `tests/Feature/PlanRawControllerTest.php` | 2 | Core | - | done |
| `tests/Feature/Projects/ProjectDetailControllerTest.php` | 4 | Projects | `tests/projects_read.rs` | done |
| `tests/Feature/Projects/ProjectListControllerTest.php` | 9 | Projects | `tests/projects_read.rs` | done |
| `tests/Feature/Projects/ProjectMilestoneDetailTest.php` | 5 | Projects | `tests/projects_read.rs` | done |
| `tests/Feature/Projects/ProjectMilestoneProgressTest.php` | 1 | Projects | `tests/projects_read.rs` | done |
| `tests/Feature/Projects/ProjectMilestoneUpdateTest.php` | 6 | Projects | `tests/projects_write.rs` cases 1-5 (case 6, the milestone page, is `php_milestone_cases` in `tests/projects_read.rs`) | done |
| `tests/Feature/Projects/ProjectWriteControllerTest.php` | 8 | Projects | `tests/projects_write.rs` (the 8 cases, ported) | done |
| `tests/Feature/Settings/PersonalTokensTest.php` | 14 | Settings | - | todo |
| `tests/Feature/Settings/ProfileGithubLinkTest.php` | 2 | GitHub | - | todo |
| `tests/Feature/Settings/ProfileTelegramUsernameTest.php` | 4 | Settings | - | todo |
| `tests/Feature/Settings/ProfileUpdateTest.php` | 5 | Settings | - | todo |
| `tests/Feature/Settings/SecurityTest.php` | 6 | Settings | - | todo |
| `tests/Feature/Teams/TeamCreateTest.php` | 4 | Teams | `tests/teams.rs` | done |
| `tests/Feature/Teams/TeamListControllerTest.php` | 2 | Teams | `tests/teams.rs` | done |
| `tests/Feature/Teams/TeamMembershipTest.php` | 6 | Teams | `tests/teams.rs` | done |
| `tests/Feature/Teams/TeamProvisionerTest.php` | 5 | Teams | `tests/teams.rs` | done |
| `tests/Feature/Teams/TeamSettingsControllerTest.php` | 4 | Settings | `tests/teams.rs` | done |
| `tests/Feature/Teams/TeamWriteControllerTest.php` | 5 | Teams | `tests/teams.rs` | done |
| `tests/Feature/Telegram/FlushTelegramBatchJobTest.php` | 5 | Telegram | - | todo |
| `tests/Feature/Telegram/IssueMentionResolverTest.php` | 7 | Telegram | - | todo |
| `tests/Feature/Telegram/TelegramBatcherTest.php` | 4 | Telegram | - | todo |
| `tests/Feature/Telegram/TelegramFeedTest.php` | 13 | Telegram | - | todo |
| `tests/Feature/Telegram/WorkspaceTelegramTest.php` | 5 | Telegram | - | todo |
| `tests/Feature/UserTelegramUsernameCastTest.php` | 5 | Telegram | - | todo |
| `tests/Feature/Workspaces/InvitationAcceptTest.php` | 7 | Workspaces | `tests/workspace_invitations.rs`, `tests/invitations_behaviour.rs` | done |
| `tests/Feature/Workspaces/InvitationInboxTest.php` | 5 | Workspaces | `tests/workspace_invitations.rs`, `tests/invitations_behaviour.rs` | done |
| `tests/Feature/Workspaces/InvitationSendTest.php` | 6 | Workspaces | `tests/workspace_invitations.rs`, `tests/invitations_behaviour.rs` | done |
| `tests/Feature/Workspaces/JoinRequestDecisionTest.php` | 6 | Workspaces | `tests/workspace_invitations.rs`, `tests/invitations_behaviour.rs` | done |
| `tests/Feature/Workspaces/OnboardingGateTest.php` | 4 | Workspaces | - | todo |
| `tests/Feature/Workspaces/WorkspaceCreateTest.php` | 8 | Workspaces | - | todo |
| `tests/Feature/Workspaces/WorkspaceJoinTest.php` | 6 | Workspaces | `tests/workspace_invitations.rs`, `tests/invitations_behaviour.rs` | done |
| `tests/Feature/Workspaces/WorkspaceMembersPageControllerTest.php` | 3 | Workspaces | - | todo |
| `tests/Feature/Workspaces/WorkspaceSearchTest.php` | 3 | Workspaces | `tests/workspace_invitations.rs`, `tests/invitations_behaviour.rs` | done |
| `tests/Feature/Workspaces/WorkspaceSettingsTelegramTest.php` | 3 | Settings | - | todo |
| `tests/Feature/Workspaces/WorkspaceUserSearchTest.php` | 4 | Workspaces | `tests/workspace_invitations.rs`, `tests/invitations_behaviour.rs` | done |
| `tests/Feature/Workspaces/WorkspaceWriteControllerTest.php` | 6 | Workspaces | - | todo |
| `tests/Unit/Core/WorkspaceScopeTest.php` | 5 | Core | `tests/workspace_scope.rs, tests/leaks.rs, tests/arch_workspace_scope.rs` - The Rust design differs (no global scope, a door instead), so the cases are re-expressed, not ported. | partial |
| `tests/Unit/ExampleTest.php` | 1 | Core | - | todo |
| `tests/Unit/PlanModelTest.php` | 1 | Core | `tests/issues_show.rs::returns_only_the_current_plan_via_the_issue` | done | Through the page: the current plan only, `libs` null. |
| `tests/Unit/Telegram/TelegramBatchMessageTest.php` | 5 | Telegram | - | todo |
| `tests/Unit/TelegramUsernameTest.php` | 2 | Telegram | - | todo |

### 8.1 Rust-only tests

| Rust test file | Cases | Covers |
|---|---|---|
| `tests/arch_workspace_scope.rs` | 81 | Architecture rules for workspace isolation (framework-notes "rules for new code") |
| `tests/mcp_tools.rs` | 72 | MCP tools against `mcp-calls.json` (one test per case, 32 cases, generated by `fixture_cases!`) plus ported PHP cases, atomicity and numbering |
| `tests/oauth.rs` | 49 | OAuth server and `/mcp` bearer guard, credential changes ending grants, no-store (PHP has no OAuth tests) |
| `tests/workspace_scope.rs` | 92 | `CurrentWorkspace` resolution rules, door updates and counters, tenant root, join rows, restore and hard delete, console operators |
| `tests/mcp_protocol.rs` | 21 | MCP JSON-RPC protocol against PHP fixtures |
| `tests/auth.rs` | 11 | Login, logout, throttle, PHP hash, timestamps, error page |
| `tests/two_factor.rs` | 46 | Two-factor: PHP ports, fixtures (page, JSON shapes), challenge security (bypass, replay, window, recovery codes, throttle, fail closed, concurrency, fixation, remember cookies, no flashed codes, trimming), management endpoints, secrets at rest and in logs |
| `tests/password_confirmation.rs` | 12 | Password confirmation: PHP ports, fixture, expiry, status, throttle, no rehash, CSRF |
| `tests/user_create.rs` | 15 | `user:create` (prompts, rules, hidden password, verified user, bcrypt, workspace and role step) |
| `tests/user_create_password_rule.rs` | 1 | `user:create` honours the container's default (production) password rule |
| `tests/appearance.rs` | 7 | `appearance` cookie: server-side `dark` class, `system` script, hostile values |
| `tests/password_reset.rs` | 29 | Password reset: PHP ports, fixtures (pages, mail), token security, throttle, guest/CSRF, rules |
| `tests/email_verification.rs` | 18 | Email verification: PHP ports, fixtures (page, mail), link security, throttle, guest/CSRF |
| `tests/leaks.rs` | 30 | Cross-workspace leak cases (`GET /issues`, plans, the three MCP tools) |
| `tests/mcp_contract.rs` | 7 | Ported tools equal the PHP tool list, in PHP's order; registry checks of rules against schemas; fixture arguments against the schemas |
| `tests/issues_index.rs` | 6 | `GET /issues` and the shared props against PHP fixtures |
| `tests/github_oauth.rs` | 51 | GitHub sign-in and connect: redirect and failure pages against fixtures, state, adoption rules, two-factor, password confirmation, disconnect |
| `tests/workspaces.rs` | 31 | Onboarding, create/switch/edit, settings and members pages against fixtures, the replay of the 70 recorded requests (`workspaces-http.json`) |
| `tests/teams.rs` | 13 | Team write routes (54 recorded cases), members, pages and JSON list against fixtures, provisioning |
| `tests/labels.rs` | 11 | Labels page and write/preview routes: the 40 recorded calls, the handwritten preview contract, deletes |
| `tests/workspace_invitations.rs` | 4 | Replay of `invitations-calls.json`, the three guest pages and the four mails against fixtures |
| `tests/invitations_behaviour.rs` | 20 | What PHP's tests do not cover for invitations, join requests and discovery (verified inbox, session swap, mail content, roles, races) |
| `tests/schema.rs`, `tests/welcome.rs` | 1 each | Schema parity with PHP, welcome page |
| `tests/guest_ip_limit.rs` | 3 | Per-address limit on the guest POSTs, per-identity login limit unchanged, `/oauth/revoke` throttle |
| `tests/identity_switch.rs` | 3 | Sign-in forgets the previous identity's session keys; logout from a `403` workspace |
| `tests/boot_guard.rs` | 1 | Refuses to boot with debug on in production |
| `tests/real_server.rs` | 24 | `#[ignore]`d, run by the CI step "Real-server concurrency tests" (`cargo test --test real_server -- --ignored --test-threads=1`): the built binary on a real port and its own database, concurrent HTTP requests on real connections (numbering, plans, links, parent updates, transitions, labels, starts, archives, `labels-ensure`, comments), lock probes from `performance_schema.data_locks`, a deadlock inside a savepoint, the lock wait bound (task 2.9) |
| inline `#[test]` in `src/oauth/*.rs` | 4 | PKCE, redirect URI, handlers |
| inline `#[test]` in `src/actions/two_factor.rs` | 3 | RFC 6238 vectors, otpauth URL |
| inline `#[test]` in `src/mcp/validation.rs`, `src/modules/issues/mcp/issues_create.rs` | 12 | Laravel validation port, PHP casts, Gherkin matching |
| inline `#[test]` in `src/modules/issues/handlers.rs` | 1 | PHP `is_numeric` + `(int)` coercion of query values |
| inline `#[test]` in `src/app.rs`, `src/modules/teams/provisioner.rs` | 3 | Boot guards, PHP team-key normalisation |

<!-- parity-tests:start -->
Total Rust test functions: 1376 as run by `cargo test` (`tools/reference/parity-check.sh` counts the test attributes in `tests/` and `src/` plus the tests `fixture_cases!` generates).
<!-- parity-tests:end -->

## 9. Summary

Totals are recomputed at each phase close; between closes they may lag the tables.

Counted from the Status column of every table in sections 1 to 8 (section 3 counts 40 tools + 4 resources + 3 prompts; section 4 includes vendor and pivot rows; section 8 counts test files, its 533 cases are in the table). `tools/reference/parity-check.sh` recomputes the Rust-side numbers (routes, tools, test functions) mechanically. Status rule (Phase 2 close-out): `done` means the row's contract is complete; work a later phase owns and that the row's contract does not show (for example `IssueObserver` mail and `CommentTelegramObserver` on the `Issue` and `Comment` models, Phase 5, behind the seam in framework-notes) is named in the note. A row whose own contract is incomplete stays `partial` (`issues/Show`: four of its props are `[]` until Phase 5, D8).

<!-- parity-summary:start -->
| Section | Total | done | partial | todo | n/a |
|---|---|---|---|---|---|
| 1. Routes | 157 | 89 | 3 | 55 | 10 |
| 2. Inertia pages | 35 | 21 | 2 | 10 | 2 |
| 3. MCP surface (tools, resources, prompts) | 47 | 19 | 0 | 28 | 0 |
| 4. Models and tables | 53 | 30 | 5 | 13 | 5 |
| 5. Background work | 23 | 6 | 0 | 12 | 5 |
| 6. Integrations | 29 | 8 | 2 | 15 | 4 |
| 7. Middleware and cross-cutting | 40 | 14 | 8 | 12 | 6 |
| 8. PHP tests (files) | 94 | 43 | 11 | 40 | 0 |
| **Total** | **478** | **230** | **31** | **185** | **32** |
<!-- parity-summary:end -->

### Suggested port order

Totals are recomputed at each phase close; between closes they may lag the tables.

Counts of `todo` routes per phase come from the Phase column of section 1 (52 / 12 / 38 / 5 / 8 / 16 for phases 1 to 6). Every phase depends on the previous ones; the cross-phase dependencies that the brief's grouping hides are called out.

1. **Phase 1, auth, workspaces, teams (52 routes).**
   - Auth: password reset (`forgot-password`, `reset-password`; done in Task 1.1: `password_reset_tokens`, the log/Resend mail path and Laravel's English notification layout; the Spanish `emails.notification` view is for the app's own module notifications: issue assigned/status, new project, workspace invitation, join request/decision), email verification routes (inert in PHP because `User` is not `MustVerifyEmail`; port the routes, keep `verified` a no-op), password confirmation, two-factor (enable/confirm/disable/QR/recovery codes/challenge, `password.confirm`, `throttle:two-factor`; replaces the fail-closed login branch), GitHub sign-in (`gh/redirect|callback|disconnect`; decide the 2FA bypass and email adoption flagged in 6.1).
   - Workspaces: onboarding, create/switch/update (including `settings.telegram`), members page, invitations (send, accept as guest, inbox accept/decline), join requests, discovery/search/join, user search. `RequireWorkspace` redirect to `/onboarding` replaces today's 403. The three workspace mails (invitation, join request, join decision) are needed here, earlier than the "mail notifications" bullet of phase 5: build the mail transport once in this phase.
   - Teams: create/update, settings, members, labels (CRUD + preview, fix the `issue_label` typo), workflow states, `TeamProvisioner`; MCP `teams-create`, `teams-list` can ship with it.
   - (done in Task 8: `user:create` command minus its workspace step, `HandleAppearance` + cookie exemptions) Shared Inertia props (`workspace`, `user_workspaces`, `sidebarOpen`), remaining models (Workspace*, Team*, Label, WorkflowState).
2. **Phase 2, issues (12 routes).** Detail, create/update/archive/unarchive/delete, preview, resources and attachments (needs the media layer: `media` table, `public` disk, upload/delete; the same layer serves projects and cycles later), comments/activity/relations (read on the detail page, written by MCP only), inbox, `plans/{plan}/raw` (decide the `text/html` same-origin serving). `Issue::saving` hook and `IssueActivityRecorder` here. MCP: `issues-*` (10 tools), `board-issues`, `board-issue`, `inbox-list`, `labels-list`, `labels-ensure`. The Issue observer mails belong to phase 5 but hook here.
3. **Phase 3, projects, cycles, initiatives, views, favourites (38 routes).** Projects with milestones, resources, activity, labels/members, trash/restore/force (trash page itself is listed in phase 6), cycles, initiatives, views, favourites (and the favourites prop of the Inertia share). MCP: `projects-*` (5), `cycles-*` (3), `initiatives-*` (2), `views-list`. `ProjectObserver` and `ProjectMilestone::deleting` hook (7.6 item 21).
4. **Phase 4, graphs (5 routes).** `graphs/map`, `graphs/{graph}`, `graphs/{graph}/impact`, `graphs/owners/{type}/{id}`, `map` page, `IngestGraph` and the raw `COUNT(DISTINCT)` queries (7.6 items 1-12; the architecture test rejects raw SQL on workspace tables, so these need allow-list entries or door-level equivalents). MCP: `graphs-schema|attach|list|get|delete|map|impact` (7).
5. **Phase 5, integrations (8 routes).** GitHub App (JWT RS256, installation flow, `gh/webhook` outside the `web` group, HMAC check, `GithubWebhookHandler`/`GithubEventIngester`, link-PR action, sync/reconcile, `workspace/github` page, `github-links`), Telegram (settings already stored in phase 1; batcher, two jobs, observers and formatters, mention resolver), mail notifications for issues and projects (observers). Decide the cross-workspace team-key lookups (7.6 items 14 and 15) before porting the GitHub service.
6. **Phase 6, settings and the rest (16 routes).** Settings: profile (+ delete, GitHub/Telegram fields), security, appearance, developer (OAuth clients list/revoke/dedupe, personal access tokens: raw `oauth_*` queries, `throttle:10,1`), trash, `oauth_client_metadata` replacement view, remaining MCP tools (`current`, `workspaces-list`, `workspaces-create`, `board-overview` (`search` moved to Phase 2, D20)), the 4 resources and 3 prompts, a prune job for expired OAuth rows and webhook events (no PHP counterpart).

Not on the path: Passport device flow and transient token refresh, `storage/{path}`, `EnsureModuleActive`, Nightwatch and `oauth_client_metadata` are `n/a` with reasons in their rows.
