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

## Fixtures

| File | Content |
|---|---|
| `mcp-initialize.json` | `result` of `initialize` (request used protocolVersion `2025-11-25`) |
| `mcp-tools-list.json`, `mcp-resources-list.json`, `mcp-prompts-list.json` | `result` of each list call, unpaginated (no `nextCursor`) |
| `mcp-calls.json` | array of `{name, tool, as, arguments, response}`; `as` is `user_a` or `user_b`; `response` is the `tools/call` result (`{content, isError}`), or `{"error": {...}}` if the server answered with a JSON-RPC error. Cases run in file order on one dataset (the valid `issues-create` mutates it before `issues_list_after_create`) |
| `mcp-transport.json` | array of `{name, request:{method, headers, body}, response:{status, headers, body}}` for the HTTP behaviour of `/mcp`: `post_without_authorization`, `post_invalid_bearer_token` (both through the real `auth:api` middleware, no shortcut: 401 `{"message":"Unauthenticated."}`, no WWW-Authenticate header), `get` and `delete` (405, `Allow: POST`), `initialize`, `notification_initialized` (202, empty body), `malformed_json_body` (200, JSON-RPC -32700), `unknown_method` (-32601), `tools_call_unknown_tool` (-32602). Bodies are decoded JSON when valid, else the raw string (empty body = `""`). Only content-type, www-authenticate, mcp-session-id and allow response headers are kept. Authenticated cases use `Passport::actingAs(user_a, ["mcp"])` (token scope `mcp`; the `Authorization: Bearer <token>` header shown is cosmetic there, `auth:api` still runs). The session id returned by `initialize` is `<session_id>`; later requests send the literal `fixture-session` |
| `oauth-metadata.json` | `protected_resource`, `authorization_server`, `register_request`, `register_response` |
| `inertia-issues-index.json`, `inertia-login.json` | `{component, props, url}` from `GET /issues` (as user_a) and `GET /login` (guest) with `X-Inertia: true`; page and shared props together |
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

Not normalized on purpose: slugs, keys, identifiers (`ENG-1`), names, emails, the Inertia `name`
shared prop (the PHP app's `APP_NAME`, `Dermolinear`), colours.

## Parity caveats

- The dump runs with `APP_ENV=testing` (and `APP_DEBUG=false`); behaviour that depends on the environment may differ in production.
- The Inertia `name` shared prop is whatever `APP_NAME` the PHP app's local config has (`Dermolinear` here), not necessarily production's.
- The script refuses to run unless `DB_DATABASE=aims_reference` and the resolved DB host is `127.0.0.1` or `localhost`.

## Notes

- Passport needs an RSA pair to build its guard; the script generates a throwaway pair in memory
  (or honours `PASSPORT_PRIVATE_KEY` / `PASSPORT_PUBLIC_KEY`). Nothing is written to the PHP repo.
- Mail is `array`, queues `sync`, cache and sessions `array`, logs `null`.
