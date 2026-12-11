# Reference fixtures from the PHP app

The files in `tests/fixtures/php/` are the contract the Rust port must match. They are real
output of the PHP app (`open-aims`) and of MySQL, never edited by hand.

Generated against the PHP app at commit **7076386** (Laravel 13, PHP 8.4, laravel/mcp 0.7).

## Regenerate

Requirements: PHP 8.4 with `pdo_mysql` and `openssl`, a local MySQL, the PHP app checked out at
`7076386` with its `vendor/` installed. The PHP app is only read; its storage path is redirected to
a temporary directory and its `.env` is not edited.

```sh
# 1. a throwaway database, named exactly like this (the script refuses any other name,
#    because it runs migrate:fresh on it)
mysql -e "CREATE DATABASE IF NOT EXISTS aims_reference CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci"

# 2. connection settings go in the process environment (DB_HOST DB_PORT DB_USERNAME DB_PASSWORD);
#    DB_DATABASE selects the database. On Windows also set OPENSSL_CONF to an openssl.cnf.
export DB_DATABASE=aims_reference

# 3. contract fixtures (first argument: path of the PHP app, default ../dermolinear)
php tools/reference/dump-contract.php [path-to-php-app] [output-dir]

# 4. schema fixture (plain PDO, does not need the PHP app)
php tools/reference/dump-schema.php aims_reference
```

To check that another database (for example the Rust app's `open_aims_rust`) has exactly this
schema, run `php tools/reference/schema-diff.php <database>`: it dumps the database with the same
code as `dump-schema.php` (shared in `schema.php`) and lists every table, column, index and foreign
key that is missing, extra or different, plus column order; it exits 1 on any difference.
`tests/schema.rs` runs the same comparison in Rust against the migrated test database.

Running both twice yields byte-identical files. `password-hash.json` is the one exception by
nature (bcrypt salts are random), so the script keeps the existing hash while it still verifies
against `password`.

## Dataset

`dump-contract.php` runs `migrate:fresh` on `aims_reference` and builds a fixed dataset with
time frozen at 2026-01-15 (no Faker): users `Ada Example <ada@example.test>` and
`Ben Example <ben@example.test>` (password `password`), each owner of one workspace.

| | user_a | user_b |
|---|---|---|
| workspace | Alpha Lab (`alpha-lab`) | Beta Works (`beta-works`) |
| team | Engineering (`ENG`) | Operations (`OPS`) |
| label / project / milestone / cycle | `backend` / `platform` / Alpha / Cycle 1 | `infra` / `rollout` / Alpha / Cycle 1 |
| issues | 1 "Set up CI pipeline" (priority 1, In Progress, assigned, label+project+milestone+cycle), 2 "Write onboarding guide" (priority 3, Todo), 3 "Fix login redirect" (priority 0, Backlog) | same shape: "Provision staging cluster", "Document runbooks", "Rotate API credentials" |

### Every section leaves the dataset as it found it

The sections run in file order on one database, so a section that wrote rows used to change what
the next one saw (user `cy`, the issue the valid `issues-create` call made, a registered OAuth
client, a reset token, the labels, ...). Now every section that writes opens
`DB::beginTransaction()` and ends with `DB::rollBack()` (and `app('cache')->flush()` if it filled
the array cache with limiter keys), and a guard enforces it: right after seeding, the script
`CHECKSUM TABLE`s every table; at each section boundary (`$checkpoint(..)`) it stops with the names
of the tables that changed, an open transaction, a cache that still holds keys, or a clock that is
not the frozen 2026-01-15 12:00:00. A section that needs a user or a cast (`user_c` in 9c, the
`cleo`/`dan`/`eve`/`gus` cast in 10 and 10b) creates it itself inside its own transaction. MySQL does
not roll AUTO_INCREMENT back, so ids keep growing across sections; fixtures only carry them
normalised. Two consecutive full re-dumps leave `tests/fixtures/php` byte-identical.

## Fixtures

| File | Content |
|---|---|
| `mcp-initialize.json` | `result` of `initialize` (request used protocolVersion `2025-11-25`) |
| `mcp-tools-list.json`, `mcp-resources-list.json`, `mcp-prompts-list.json` | `result` of each list call, unpaginated (no `nextCursor`) |
| `mcp-calls.json` | array of `{name, tool, as, arguments, response}`; `as` is `user_a` or `user_b`; `response` is the `tools/call` result (`{content, isError}`), or `{"error": {...}}` if the server answered with a JSON-RPC error. Cases run in file order on one dataset (the valid `issues-create` mutates it before `issues_list_after_create`) |
| `mcp-transport.json` | array of `{name, request:{method, headers, body}, response:{status, headers, body}}` for the HTTP behaviour of `/mcp`: `post_without_authorization`, `post_invalid_bearer_token` (both through the real `auth:api` middleware, no shortcut: 401 `{"message":"Unauthenticated."}`, no WWW-Authenticate header), `get` and `delete` (405, `Allow: POST`), `initialize`, `notification_initialized` (202, empty body), `malformed_json_body` (200, JSON-RPC -32700), `unknown_method` (-32601), `tools_call_unknown_tool` (-32602). Bodies are decoded JSON when valid, else the raw string (empty body = `""`). Only content-type, www-authenticate, mcp-session-id and allow response headers are kept. Authenticated cases use `Passport::actingAs(user_a, ["mcp"])` (token scope `mcp`; the `Authorization: Bearer <token>` header shown is cosmetic there, `auth:api` still runs). The session id returned by `initialize` is `<session_id>`; later requests send the literal `fixture-session` |
| `oauth-metadata.json` | `protected_resource`, `authorization_server`, `register_request`, `register_response` |
| `inertia-issues-index.json`, `inertia-login.json` | `{component, props, url}` from `GET /issues` (as user_a) and `GET /login` (guest) with `X-Inertia: true`; page and shared props together |
| `inertia-forgot-password.json`, `inertia-reset-password.json` | `{component, props, url}` from `GET /forgot-password` and `GET /reset-password/fixture-reset-token?email=ada%40example.test` (guest), as the other Inertia fixtures. They run after every fixture above, so none of those changes |
| `inertia-verify-email.json` | `GET /email/verify` as user_a. The page redirects a verified user, so the script sets user_a's `email_verified_at` to `NULL` for this request (raw update, timestamps untouched) and restores it afterwards; `auth.user.email_verified_at` is therefore `null` in this fixture |
| `mail-password-reset.json`, `mail-verify-email.json` | `{subject, from, to, text, html}` of the mail Laravel sends for `Password::broker()->sendResetLink(['email' => 'ada@example.test'])` and `$user_a->sendEmailVerificationNotification()` (Fortify's vendor `ResetPassword` and `VerifyEmail` notifications; the app customises neither), read from the `array` transport. `from`/`to` are lists of `{address, name}`. The sender is pinned to `.env.example`'s defaults (`hello@example.com`, named after `APP_NAME`) and the mailers are rebuilt, so the PHP app's local `.env` never reaches a fixture |
| `inertia-confirm-password.json` | `GET /user/confirm-password` as user_a, as the other Inertia fixtures. Runs after the mail fixtures |
| `inertia-two-factor-challenge.json` | `GET /two-factor-challenge` (Inertia headers) while user_a's two-factor login is pending, in the cookie-jar session of `two-factor-json.json` (after `login_two_factor`); guest props |
| `two-factor-json.json` | array of `{name, request:{method, uri, body}, status, body}`: Fortify's JSON answers (`Accept: application/json`) along one browser-like session with a cookie jar, in order: `login`, `password_confirmation_required` (423), `confirmed_password_status_unconfirmed`, `confirm_password_wrong` (422), `confirm_password` (201 `""`), `qr_code_disabled` (`[]`), `secret_key_disabled` (404), `recovery_codes_disabled` (`[]`), `enable`, `qr_code`, `secret_key`, `recovery_codes`, `regenerate_recovery_codes`, `confirm_wrong_code` (422), `confirm`, `logout` (204), `login_two_factor` (`{"two_factor": true}`), `challenge_wrong_code` (422), `challenge_recovery_code` (204), `confirm_password_again`, `disable`. Bodies are decoded JSON, an empty body is `""`. Runs last: it turns two-factor on for user_a (and off again at the end) |
| `github-oauth-redirect.json` | `GET /gh/redirect?intent=login` with fake OAuth App credentials: `{status, location, query}` of the redirect to GitHub (Socialite's authorize URL). `state` is `<state:40>` (Socialite's 40 random characters), the host of `redirect_uri` is `<app_url>` |
| `inertia-login-github-error.json` | `GET /login` (Inertia headers) right after `GET /gh/callback?error=access_denied&error_description=User canceled.` in one cookie jar: the page props carry `errors.github`. Appended after `two-factor-json.json`, in a fresh session |
| `invitations-calls.json` | Section 10b of the script (after the teams cases, before GitHub). One stateful run of about 90 JSON requests on a cast it builds: users `fay`, `gil`, ... `mia` (`<key>@example.test`, `ivy` unverified), workspaces `door-open` (policy open), `door-request` (request, with an admin `ned` and a member `rae`) and `door-private`, a rejected join request of `lou`, and invitations with known tokens (`a`*64, `b`*64, ...; accepted, declined and expired ones among them). Each entry: `name`, `as` (a user key, or null for a guest), `method`, `uri` (`{inv:key}` is an invitation's id, `{req:user}` that user's join request's id), `body`, `status`, then `location` and `errors` (the flashed errors) for a redirect or `response` (normalised JSON) otherwise, `session_workspace` (slug) and `authenticated_as` (email) after the request, `mails` (recipients and subject of what it sent) and `changes` (the memberships, invitations, join requests and users that appeared or went, per kind). The last entry, `link_routes_are_throttled_after_ten_requests`, is the status of 11 guest GETs of `/invite/{token}` (`throttle:10,1`). The cache is flushed before each case so the limiter does not stop the guests; the cases run at 14:00 on the dump's day |
| `inertia-accept-invitation.json`, `inertia-accept-invitation-existing-account.json`, `inertia-accept-invitation-invalid.json` | `{component, props, url}` of the guest page `GET /invite/{token}` for a usable token of a new address, one of an address with an account (`accountExists`), and an expired one. The token prop is `<token>` |
| `mail-workspace-invitation.json`, `mail-workspace-join-request.json`, `mail-workspace-join-approved.json`, `mail-workspace-join-rejected.json` | `{subject, from, to, text, html}` of the first mail of each workspace notification (queued with the `sync` driver), as the other `mail-*` fixtures; `text` is empty (PHP sends only HTML). The invitation token in `/invite/{token}` is `<token>` |
| `schema.json` | per table: `columns` (name, type, nullable, default, extra), `indexes` (name, unique, columns), `foreign_keys`. Excludes `migrations`, `sessions`, `cache*`, `jobs*`, `job_batches`, `failed_jobs`, `oauth_*` |
| `password-hash.json` | `{"plain": "password", "hash": "<bcrypt from Hash::make>"}` |

JSON files are pretty-printed (4 spaces), UTF-8 unescaped, slashes unescaped, keys in the order the
app emits them, with a trailing newline. In `mcp-calls.json` the tool payload stays a JSON *string*
in `content[0].text` (compact, as the app emits it), normalized inside.

## Placeholder rules

Timestamps are **not** normalised: the dump freezes the clock (Carbon `setTestNow`, 2026-01-15), so they are deterministic and the exact serialisation the app emits is part of the contract (`2026-01-15T09:03:00+00:00` in MCP payloads and Inertia issue rows, `2026-01-15T09:01:00.000000Z` in serialized models such as `auth.user`). The Rust port must emit the same strings, and its tests should freeze their clock to the same instants (dataset objects are created one minute apart starting 09:01, in creation order).

The Rust tests must apply the same normalisation to their own output before comparing.

| Value | Placeholder |
|---|---|
| integer values of a key named `id` or ending in `_id` | `"<id:{kind}:{n}>"` |
| `client_id` strings (OAuth client UUIDs) | `"<client_id>"` |
| string values of keys `access_token`, `refresh_token`, `token`, `code` | `"<token>"` |
| host of the app's absolute URLs (the dump runs on `http://localhost`) | `<host>`, e.g. `http://<host>/oauth/token` |

`{kind}` is the singular of the key: for `*_id` it is the key without `_id` (`state_id` -> `state`);
for a bare `id` it is the name of the object that holds it (`issues[].id` -> `issue`, `team.id` ->
`team`, `auth.user.id` -> `user`); for a bare `id` at the root of a `current` response it is
`workspace`. Singular: `ies` -> `y`, trailing `s` dropped (not `ss`). `{n}` is the 1-based order of
first appearance of that raw value among values of that kind, in document order. Ordinals restart
for every document and for every case of `mcp-calls.json` (each response is normalized on its own).
Inside `content[].text` the JSON is decoded, normalized with the same rules and re-encoded with
`JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE`.

The mail fixtures (`mail-*.json`) have their own rules, applied as plain text to every string of
the mail (subject, addresses, text and HTML bodies). `tests/support/mail.rs` applies the same rules
to the Rust mail:

| Value | Placeholder |
|---|---|
| the reset token in `/reset-password/{token}` (64 hex characters) | `/reset-password/<token>` |
| the invitation token in `/invite/{token}` (64 letters and digits) | `/invite/<token>` |
| user_a's id in `/email/verify/{id}/` | `/email/verify/<id:user:1>/` |
| `expires=` and `signature=` of the signed verification link | `expires=<expires>`, `signature=<signature>` |
| the current year in the footer (`© {year}`, PHP's `date('Y')`, which the frozen clock does not cover) | `© <year>` |
| the PHP app's `APP_NAME` (header, salutation, footer, sender name) | `<app_name>` |
| host of absolute URLs | `<host>` |

`two-factor-json.json` has its own rules too, applied to every string of the request and response
bodies; `tests/two_factor.rs` (`json_shapes_match_the_php_reference`) applies them to the Rust
answers:

| Value | Placeholder |
|---|---|
| the two-factor secret (base32), wherever it appears (`secretKey`, the otpauth URL) | `<secret>` |
| each recovery code | `<recovery_code>` |
| the QR code SVG (`svg`; its markup is not part of the contract) | `<svg>` |
| the TOTP code of the successful `confirm` request (valid for 30 s only) | `<code>` |
| the PHP app's `APP_NAME`, URL-encoded as in the otpauth URL | `<app_name>` |

The refused code is `000000` (another fixed-looking value only in the one-in-a-million case that
`000000` is valid at dump time).

The `{hash}` of the verification link (`sha1` of `ada@example.test`) is kept: it is deterministic.
The HTML body is kept whole, but the Rust tests compare only what a reader sees (visible text after
removing tags, decoding entities and collapsing whitespace) and the list of links: the framework's
mail layout is not Laravel's Blade one.

Not normalized on purpose: slugs, keys, identifiers (`ENG-1`), names, emails, the Inertia `name`
shared prop (the PHP app's `APP_NAME`, `Dermolinear`), colours.

## Parity caveats

- The dump runs with `APP_ENV=testing` (and `APP_DEBUG=false`); behaviour that depends on the environment may differ in production.
- The Inertia `name` shared prop is whatever `APP_NAME` the PHP app's local config has (`Dermolinear` here), not necessarily production's.
- The script refuses to run unless `DB_DATABASE` is `aims_reference` (or `aims_reference_<suffix>`, so parallel runs on one server don't share a database) and the resolved DB host is `127.0.0.1` or `localhost`.

## Notes

- Passport needs an RSA pair to build its guard; the script generates a throwaway pair in memory
  (or honours `PASSPORT_PRIVATE_KEY` / `PASSPORT_PUBLIC_KEY`). Nothing is written to the PHP repo.
- Mail is `array`, queues `sync`, cache and sessions `array`, logs `null`.
