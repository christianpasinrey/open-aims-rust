# Laravel for Rust: framework notes

Everything here was run on this machine on 2026-12-10 against the scaffold in this repository. Code examples come from a throwaway module (`src/fw_notes.rs`, `tests/fw_notes.rs`, one migration). It compiled, its 5 tests passed against MySQL, and then it was removed. Anything I only read and did not run is marked **(docs only)**.

## Versions and environment

| Item | Value |
| --- | --- |
| Rust | `rustc 1.100.1 (20ddd0171 2026-11-25)`, host `x86_64-pc-windows-msvc`, via rustup 1.29.3 |
| MSVC | VS 2022 Build Tools, toolset 14.44.35207, Windows SDK 10.0.26100.0 (the MSVC host needs them to link; the GNU host failed with `dlltool.exe: program not found`) |
| Laravel CLI | `Laravel CLI 0.5.2` at `~/.laravel/bin/laravel` (installed with `LARAVEL_CLI_NO_MODIFY_PATH=1`, so Composer's `laravel` stays first on PATH; always call the full path, abbreviated `lr` below) |
| Framework crate | `laravel-rust 0.3.0` (`Cargo.toml`: `version = "0.3"`), `inertia-laravel-rust 0.1.2`, `laravel-vite-rust 0.1.1` |
| Frontend | Scaffold shipped Inertia + React; since Task 4 it is Inertia 3 + Vue 3 + TS + Tailwind 4 + Vite Plus (`vp`) |
| MySQL | Laragon MySQL 8.4.3, `root` with no password, port 3306 |

Rust's own `cargo` must be on PATH for `lr` (it compiles the app). `~/.cargo/bin` is on the user PATH; in Git Bash run `export PATH="$HOME/.cargo/bin:$PATH"` if a shell predates the install.

Start MySQL (not a service on this machine):

```sh
cd /c/laragon/bin/mysql/mysql-8.4.3-winx64 && ./bin/mysqld --defaults-file=C:/laragon/bin/mysql/mysql-8.4.3-winx64/my.ini --console
```

It takes about 45 s to print `ready for connections` (InnoDB recovery).

## Database setup (MySQL)

- `Cargo.toml`: `laravel-rust = { version = "0.3", features = ["database-mysql", "redis", "sqs"] }`. The driver is chosen from the URL scheme (`mysql://`).
- `src/config/database.rs` registers a connection named `mysql` (the scaffold had `postgres`). `DB_CONNECTION` selects it, and `.apply_env(env)` lets `DATABASE_URL` override the URL.
- `.env`: `DB_CONNECTION=mysql`, `DATABASE_URL=mysql://root@127.0.0.1:3306/open_aims_rust`. Sessions, cache and queue were already `database` in the scaffold, and `MAIL_MAILER=log`.
- Tests: `.env.testing` (gitignored) is a copy of `.env` with `DATABASE_URL=mysql://root@127.0.0.1:3306/open_aims_rust_test`. When `.env.testing` exists, `for_testing` reads it instead of `.env`. `refresh_database()` (in `src/testing.rs`) creates numbered copies `open_aims_rust_test_1`, `_2`, … per parallel test, and I saw them appear in MySQL. The DB user therefore needs `CREATE DATABASE` rights.
- **Without `.env.testing`** (checked in `laravel-rust-core-0.3.0/src/config/env.rs`, `Env::from_testing_dir`, and `laravel-rust-database-0.3.0/src/db/migrations/refresh.rs`): the harness silently reads `.env` instead (process variables still win over either file), so `DATABASE_URL` points at the dev database `open_aims_rust`. `refresh_database()` never rebuilds the configured database itself; it leases slots named `{database}_{n}` and runs `drop_all` on the slot. Without `.env.testing` that would be `open_aims_rust_1`, `open_aims_rust_2`… (an in-memory SQLite database is the only case with no slot, where it builds the configured database directly). To make this impossible to hit by accident, `src/testing.rs` registers a `with_config` callback (it runs after the config sections, before any provider registers services or the database is touched) that panics unless the default connection's database name starts with `open_aims_rust_test`. `.env.testing.example` is the committed template. Verified: with `.env.testing` moved away, `cargo test --test welcome` fails with `refusing to run tests against database "open_aims_rust"…` and no database is created.
- **Collation:** the copies are created with the server default `utf8mb4_0900_ai_ci`. Task 3 resolved this for the app tables: every app migration's `CREATE TABLE` names `DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci` and each text column's `COLLATE`, so the result does not depend on the database default (verified on a scratch database created with `utf8mb4_0900_ai_ci`: the 48 app tables came out `utf8mb4_unicode_ci`). The framework tables (sessions, cache, jobs…) still follow the database default. `schema.json` does not record collations, so neither diff checks them.
- **Time precision (Task 3, verified in source):** the schema builder **cannot** produce a MySQL `timestamp` column. `Blueprint::timestamp` is documented and compiled as `datetime` on MySQL (`laravel-rust-database-0.3.0/src/db/schema/compile.rs`: `Type::Timestamp { precision } => with_precision("datetime", ..)`), and there is no custom-type method on the blueprint; `.precision(0)` only gives `datetime`. Every one of the 48 PHP tables has a `timestamp` column, so all app migrations are raw SQL. `time_precision` on the connection controls the precision the framework *truncates values to before sending them* (docs `database.md#time-precision`) and the builder's default column precision; `src/config/database.rs` sets `.time_precision(0)` on the `mysql` connection so writes match whole-second PHP columns (`DB_TIME_PRECISION` still overrides it; `DATABASE_URL` only replaces the source, keeping the precision).
- **Raw DDL in a migration (verified):** `tx.query(r#"CREATE TABLE ..."#).statement().await?;` inside `pub async fn migrate(tx: &mut Transaction<'_>)`. `migrate` ran all 51 migrations on MySQL.
- **Rust-only framework tables:** `laravel::queue::tables!()` also creates `job_batch_jobs` (PHP has no such table), and each test slot holds a `refreshed_database` bookkeeping table. Both are excluded from the schema comparisons as framework plumbing.
- Not seen in `route:list`: `/up`. It is registered via `.health("/up")` in `src/app.rs`, but it still answered `200`.

## Commands I ran

| Command | Result |
| --- | --- |
| `lr new open-aims-rust --rust` | Downloads the starter, runs `npm install`, compiles; prints a JSON line `{"success":true,...}` when non-interactive |
| `lr migrate` | `Migrating 0001_01_01_000000_create_users_table`… `3 migrations ran.` Creates `users, sessions, cache, cache_locks, jobs, job_batches, job_batch_jobs, failed_jobs, migrations` |
| `lr migrate:status` | Table with `Migration  Batch  Status` |
| `lr route:list` | Method / URI / Handler table |
| `cargo test` | Scaffold tests `the_api_reports_laravels_version` and `the_welcome_page_renders` pass on MySQL |
| `lr dev` | Runs `npm run dev`: `concurrently` + `nodemon` running `cargo run` (server, port 8000), `cargo run -- queue:work`, and `vp dev` (Vite, port 5173). `GET /up` → `200`, `GET /` → `200` |
| `npm ci` | **Failed** on the lockfile the CLI generated (`Missing: @emnapi/wasi-threads@1.2.3 from lock file`). `npm install` fixed the lockfile (the fixed one is committed) |

Note: `lr dev` restarts on edits under `src/`. Stop it before you make scratch edits, or it keeps rebuilding.

## Build times (pregunta 6)

Measured on this machine, debug profile, MSVC host:

- Clean build (`cargo build`, empty `target/`, 369 crates): **92 s** (`Finished … in 1m 31s`).
- Incremental after `touch src/app.rs`: **6.1 s**. After editing a handler (`src/http/handlers/welcome.rs`): **6.2 s**.
- `lr new` end to end (download + npm install + first compile): 123 s.

## Soft deletes and global scopes (pregunta 5): no

- `models.md` only documents **local** scopes: associated functions returning `db::Condition` passed to `filter`, or `fn(Builder<Self>) -> Builder<Self>` passed to `.scope(...)`. There are no global scopes, no `with_trashed`, no `restore`.
- The crate source (`laravel-rust-database-0.3.0/src/db/schema/blueprint.rs`) has only the migration helper: "Add a nullable `deleted_at` timestamp column, for models that mark a row as deleted by setting the column instead of deleting the row." (`table.soft_deletes()`). Nothing filters `deleted_at` automatically. A grep of every `laravel-rust-*-0.3.0/src` for `global.?scope|with_trashed|SoftDelet` found nothing.
- Consequence: every query must filter `deleted_at` by hand (or go through our own wrapper, as `CurrentWorkspace` does since Task 6).

## CurrentWorkspace (Task 6, verified)

- **Generic queries need the macro's plumbing.** `Post::query()` is an inherent function the `#[model]` macro generates as `::laravel::model::__query()`; the `Model` trait has no `query`. `CurrentWorkspace::query::<M>()` therefore calls `laravel::model::__query::<M>()` (public, `#[doc(hidden)]`, the exact expansion of `query()`), and `create` uses `IntoCreate::__into_create` and `CreateBuilder::set`. All three are confined to `src/core/workspace.rs`, and the architecture test rejects them anywhere else. An upgrade must re-check them.
- **Filters only narrow.** `Builder::filter` adds each condition with `and` (`laravel-rust-database-0.3.0/src/db/builder.rs`), and no public method clears the filter; `truncate` refuses a filtered query.
- **`CreateBuilder::set` after the draft overwrites the draft's value** (also a `#[belongs_to]` setter for the same column), so `workspace_id` always comes from the door.
- **Middleware to extractor:** `request.extensions_mut().insert(..)` in a `#[middleware]`, read with `parts.extensions.get::<T>()` in a `FromRequestParts` impl. `request.route("workspace")` works in a `web`-group middleware, and `request.session()?.put(..)` writes the session there.
- **Test-only routes:** `with_routing` registrations accumulate, so `app::testing::configure().with_routing(|r, _| { r.web(probe); })` adds routes for one test binary without touching `src/routes`.
- **Errors with a status:** `laravel::Error` has a blanket `From<E: Error>`, so a hand-written `From` conflicts; `#[derive(laravel::errors::Status)]` with `#[status(403)]` gives `WorkspaceViolation` its status, and callers recover it with `error.downcast_ref::<WorkspaceViolation>()`.
- **The door in `share`:** `inertia::Middleware::share` gets `&Request` and no extractors, and `resolve_workspace`'s extension type is private. `share_workspace` (a `web` middleware between the two) takes `Result<CurrentWorkspace, laravel::Error>` as an extractor argument (axum's `Result<T, T::Rejection>` impl works in `#[middleware]`) and inserts the door under its own private type, which `share` reads with `request.extension`.
- **Reading a column generically:** `M::META.columns` holds each column's name and a `fn(&M) -> db::Value`; a `bigint unsigned` field reads as `Value::UnsignedInteger(Option<u64>)`. `Column::name` is a `const fn`, so `Reference::parent::<Team, _>(Issue::team_id)` is a constant.

### Workspace isolation: rules for new code

Rules. `tests/arch_workspace_scope.rs` parses every file under `src/` with `syn` and enforces the rules marked *.

The bar: an ordinary-looking construct, written in a hurry by a developer or an agent, must not reach workspace data outside the door, gain an operator capability or write across tenants with the build green. A deliberately malicious committer is out of scope: they can always write code a syntactic scan does not understand, and only review stops them.

1. **Read** a `WorkspaceOwned` model only through `ws.query::<M>()` / `ws.query_with_trashed::<M>()`.*
   - Rejected: any `Owned::<item>` path whose item is not one of the model's column constants (`Issue::query`, `Issue::find`, `Issue::search`, `Issue::META`, …).
   - Rejected: `Self::<item>` with such an item in the model's own impls.
   - Rejected: route model binding. A route registration is a call `get`/`post`/`put`/`patch`/`delete`/`options`/`any(uri, handler)`, `on(methods, uri, handler)` or `fallback(handler)`. It counts when made on a router, whatever the URI expression (a `const`, a `format!`), or on any receiver when the URI is a literal path (`"/x"`). A router is a parameter typed `Router` (or `&mut Router`), a closure parameter typed so, or any closure parameter, typed or not, of `group(..)`, `web(..)`, `api(..)` or `routes(..)` (method or `Router::web(..)` call). Every registration in `src/` has its handler resolved through the file's `use`s and the module tree, wherever the function lives (`src/modules/*/handlers.rs` included). Macro bodies are not parsed: a macro fails closed (flagged as unresolvable) when its tokens hold one of those calls with the right number of top-level arguments (a closure's `|a, b|` commas do not count) and either a handler that is a multi-segment path (`handlers::show`) or a closure, on any receiver, or any handler on a receiver named `route`/`router`/`routes`/`routing` or with a literal path URI. A bare identifier handler on another receiver inside a macro (`register!(r.get(PATH, show))`) passes, because it reads like `map.get(key, default)`. `the_binding_rule_sees_every_registration_in_the_routes_files` fails if the scanner collects fewer registrations from a `src/routes/` file than the file writes (`.get(`, `.on(`, … counted textually), or none from a file that names `Router`. A handler or route closure whose parameter type mentions an owned model at any generic depth (`Issue`, `Option<Issue>`, `Result<Issue, _>`) is flagged. So is a handler that cannot be resolved to a function, including any `resource!`. Unregistered helpers may take owned rows.
   - Rejected: renaming an owned model (`use .. as ..`, `type X = ..`), any `__`-prefixed name, and the doc-hidden write builders `CreateBuilder`, `UpdateBuilder`, `MassUpdateBuilder` and `Updates` (the framework's plumbing).
   - Rejected (`owned-reload`): `.fresh()`/`.refresh()` (or a path to them) unless the receiver is provably an unowned model. They reload by key without the workspace condition, so reload through `ws.query::<M>().find(..)`.
   - Rejected (`owned-literal`): a struct literal of an owned model or a tenant root (`Issue { .. }`, in code and in macro bodies) outside factory impls in model files, and assigning or compound-assigning `x.id` (`=`, `+=`, …) unless `x` is provably an unowned model or `self` of a concrete type that is neither owned nor a tenant root. `Self { .. }` inside an owned model's impl and `self.id = ..` in a trait's default method are rejected too. Owned rows come only from the door.
   - Tenant roots (`Workspace`) are classified separately (`tenant-root`). Outside the door, any `Workspace::<item>` that is not a column constant is rejected (`Workspace::find`, `query`, `first_where`, `all`, …), except `Workspace::factory()` in factory definitions. Writes to them are rejected like owned writes. The door's sanctioned lookups are `for_member(workspace, user_id)`, `for_member_by_slug(slug, user_id)` and `memberships_of(user_id)`. Loading the workspace through a relation of a row that is directly owned (`.with(ws.related(..))` on a model with a `workspace` relation) yields only the current workspace, so it is allowed.
   - Column constants may appear anywhere. The test does not check that they are used in a condition or an ordering.
2. **Insert** only through `ws.create(input)`.*
   - Rejected: `create!` and `row!` (matched by the last path segment), unless the target is a plain type path (bare or path-qualified, no generics, no expression) naming an unowned model from `classification` (`User`, `Workspace`, the OAuth models). A list form passes only if every element is such a target.
   - Even for an unowned target, the body is checked. A field whose value is `Path { .. }` or `[Path { .. }, ..]` (the macro creates a related row from it) must itself name an unowned model, and a body that names an owned model anywhere is refused. A many-to-many or morph field of the model is refused whatever its value, because it writes a join row.
   - Exempt: factory `definition` bodies in files that declare a `#[model]`.
   - Rejected: any `.create()` with no argument and any `.create_many(..)`, on any receiver.
   - Rejected: any path to `create`/`create_many` unless it is a crate-rooted function path, meaning rooted at `crate`/`self`/`super` (directly, through a `use`, or as a function the file defines) with no segment before it that starts with an uppercase letter (that would be a type). So `Builder::create`, `<Builder<_>>::create`, `crate::x::Builder::create` and `crate::models::User::create` are all rejected.
   - Not enforced: that the argument of `ws.create` is a Fill struct.
3. **Load relationships** only through `ws.related(M::relation)`.* What is enforced: a relation path to an owned model (`Owner::relation`) is accepted only as an argument of a method call named `related`, on any receiver. The receiver is not checked to be a door; only the door has a `related` that compiles with such an argument.
   - Rejected: `.with(M::relation)`, `model.relation()`, and a free function named `related`.
   - The relation rule covers all 11 framework relation kinds. `RELATION_KINDS` is checked against `laravel-rust-model-macros`' own list (the version in `Cargo.lock`) by `relation_kinds_match_the_framework`. Many-to-many and morph relations of every model are treated as relations to owned rows.
   - An unowned model (`User`, `Workspace`, the OAuth models) must not declare a relationship whose target is owned, any many-to-many kind (`belongs_to_many`, `morph_to_many`, `morphed_by_many`), or any morph kind (`morph_to`, `morph_one`, `morph_many`) (`unowned-relation`). It may with a reasoned allow-list entry, except in one case.
   - The exception is a many-to-many whose target or join row is an owned model, or whose join table is a workspace table. The join table is the join row's table, the `table` option, or the framework's default of both snake-case names sorted; a morph many-to-many without a join row counts as unknown. That case is `unowned-pivot`, and the allow-list refuses entries for it.
   - `memberships_of` in the door is the sanctioned way from a user to their workspaces.
   - Join-row writes are rejected on any receiver and with any argument (`pivot-write`): `attach`, `detach`, `sync`, `toggle` and `update_join_row` (the framework's many-to-many writes, `laravel-rust-database` 0.3.0 `model/many_to_many.rs`), plus `sync_without_detaching`. The one exception is the door's `attach`/`detach`/`sync` called on `ws.pivot(owner, id, related)` in the same expression (rule 15). A binding of the pivot (`let labels = ws.pivot(..); labels.sync(..)`) and any call inside a macro body are still rejected.
4. **Raw SQL.*** A database entry point is a violation when:
   - its string literal names a workspace table (any table with `workspace_id`, or with a foreign key into one, transitively, per `schema.json`), or
   - it gets an argument that is not a literal.

   The entry points are:
   - `db::query!` and `db::raw!` (and any `query!` or `raw!`);
   - `table(..)` and `query(..)` as functions or methods with an argument: `db::table`, `Connection::table`, `Connection::query`, `Transaction::query`;
   - the builder's source methods `join`, `left_join` and `right_join` with two or more arguments (the framework's take a table and a condition, so one-argument `Vec::join`/`Path::join` are not touched), and `cross_join` with any argument (every `impl Into<Source>` parameter in `laravel-rust-database` 0.3.0 besides `table`);
   - `Builder::new`;
   - any method ending in `_raw`;
   - any `AssertSqlSafe`, and anything under `sqlx`.

   A path to `table`/`query`/`raw` that is not called (`let f = db::table;`), or a rename of one, is also rejected.

   These rules are keyed by method name on any receiver, so they will flag unrelated code that shares a name. A two-argument `join`, `.table(var)` and `.query(var)` are flagged only with a non-literal argument. A `*_raw` method and the pivot writes (`.sync(..)`, `.attach(..)`, …) are flagged whatever their arguments. The row writes of rule 7 are flagged with the arities listed there (`.update()`/`.delete()` with no argument, `.increment(..)` whose first argument is not a reference, `.update_values(..)` with any). The remedy is a one-line allow-list entry with the reason.

   Joins on the door's own builder are rejected too (`ws.query::<Issue>().join("teams", ..)`), because a join pulls rows of another table without that table's workspace condition. Use `related` or a second door query instead. A join to a non-workspace table (`users`) is allowed.

   Closures passed to a `query(..)` method (constrained eager loads) are not SQL. Prose literals elsewhere are not checked. Column-name strings such as `col("issues.title")` or `select(["issues.x"])` are not checked on their own either: they can only reach that table through a `table` or join, which is checked.
5. **`workspace_id`** may be named only in `#[model]` struct fields, `impl WorkspaceOwned` blocks, and factory impls in files that declare a `#[model]`.*
   - Rejected everywhere else: struct-literal fields, `.workspace_id(..)`, `Owned::workspace_id`, a field declaration, a string literal, an attribute literal such as `#[fill(column = "workspace_id")]`, and `workspace_id:` inside macro bodies.
6. **No hidden sources.*** Rejected: `include!`, `include_str!`, `include_bytes!`, `#[path = ..]` and `#[cfg_attr(.., path = ..)]`. The seeders module is allow-listed. Token streams that `syn` keeps as `Verbatim` (expressions, items, impl, trait and foreign items, types, patterns) are walked with the macro-body rules. This has no synthetic test, because `syn` produces `Verbatim` only for syntax it does not model and no small input reliably yields one.
7. **Update** an existing owned row only through `ws.update(&row, input)`, soft-delete it only through `ws.trash(&row)`, and bump a counter only through `ws.increment(&row, Model::column)`.*
   - `ws.update` takes a fill struct (`#[laravel::input(fills = M)]`, or `#[derive(Fill)] #[fills(M)]` outside a request), never a builder.
   - PATCH semantics come from the framework's `Sometimes<T>`: an absent field is untouched, and `Sometimes<Option<T>>` with an explicit `null` clears the column.
   - In one transaction that joins the caller's, `ws.update`:
     1. reads the row through the door with `FOR UPDATE` (a row of another workspace or a soft-deleted row is `OutsideWorkspace`);
     2. writes the fill to that locked row with the model's own update (only changed columns; `updated_at` stamped only when something changed, as PHP's `save`; hooks and `Updated` events run);
     3. reads the row back through the door.
   - After the read-back:
     - a row that left the workspace is `OutsideWorkspace`;
     - a changed key, `workspace_id`, `deleted_at`, declared counter or `WorkspaceOwned::IMMUTABLE` column (`WorkspaceMember::user_id`) is `Immutable`;
     - a reference whose value changed must pass the `create` check (`ForeignParent`/`NotAMember`). Unchanged references are not re-checked, so a row with a stale assignee or a trashed parent stays editable, as in PHP.
     - An id that names no row is reported exactly like an id of another workspace, on create and update (the foreign-key failure is mapped).
   - Any refusal rolls back, even when the caller ignores the error and commits.
   - `ws.trash` (models with `DELETED_AT` only) reads the row through the door `FOR UPDATE` and sets `deleted_at` and `updated_at` to now, quietly. A row of another workspace (directly or through its parent) or one already trashed is `OutsideWorkspace`.
   - `ws.increment` refuses any column not declared in `WorkspaceOwned::COUNTERS`, and the key, `workspace_id` or any declared reference even if declared (`NotACounter`; `Team::issue_counter` is the only counter: PHP increments nothing else). The arch test's classification also asserts that no declared counter is one of those. It is one scoped `SET c = c + 1` (the row lock is held until the caller's transaction ends) read back in the same transaction, and it touches `updated_at`. Call it inside the transaction that uses the value.
   - `ws.lock(&row) -> M` reads `row` again through the door with `FOR UPDATE` and returns it as stored now; a row of another workspace (directly or through its parent) or a soft-deleted one is `OutsideWorkspace`. No events, no writes. The lock lasts until the caller's transaction ends, so call it inside the transaction that reads and then writes (outside one it is released at once). How to write "read, then insert" without a race:
     ```rust
     db::transaction(async |_| {
         ws.lock(&issue).await?;                                   // serialises writers of this issue
         let current = ws.query::<Plan>().filter(/* this issue's current plan */).first().await?;
         if let Some(plan) = current { ws.update(&plan, Demote { is_current: false }).await?; }
         ws.create(new_plan).await                                 // issues-update: demote, then insert
     }).await?;
     ```
     The same shape refuses a duplicate relation (`issues-link`: lock both issues, in id order, then look for the relation and insert) and ensures labels (`labels-ensure`: lock the team, look the names up, insert the missing ones).
   - Events follow PHP: `ws.update` dispatches `Updated` once (when something changed) and `ws.create` dispatches `Created` once. `ws.trash` dispatches nothing: a soft delete emits no `Updated`, because PHP fires `deleting`/`deleted`/`trashed` there, never `updated`. The framework's `.quietly()` still runs the model's `updating` hook. `ws.increment` dispatches nothing, like PHP's query `increment`. `the_door_emits_model_events_like_php` checks all four. Code PHP attaches to `deleted`/`trashed` observers, or to a counter, is called explicitly right after the door call:

     ```rust
     let number = ws.increment(&team, Team::issue_counter).await?;
     ws.trash(&issue).await?;
     issues::record_activity(&ws, &issue, "deleted").await?;   // what PHP's observer did
     ```
   - Rejected outside the door (`owned-update`, in code and macro bodies): `update!`, `.update()`, `.delete()` and `.fresh()`/`.refresh()` with no argument, `.update_values(..)`, `.delete_quietly()`, `.increment(..)`/`.decrement(..)` whose first argument is not a reference, and the path forms of all of these plus `save` (`Builder::update(&q)`, `<Builder<_>>::increment(..)`, `let f = Builder::delete`). These are all of the framework's writes to existing rows (the model macros' instance methods and `model/update.rs`).
   - Accepted: those writes when the receiver (or the `update!` target) is provably an unowned model. That means an expression rooted at an unowned model's path (`AuthCode::query().filter(..)`), or a binding declared with an unowned type (`mut user: User`, `Authenticated(mut user): Authenticated<User>`, `auth: Auth<User>` then `let Some(mut user) = auth.user().await? else { .. }`) or initialised from such an expression, in the same or an enclosing block of the function. The scanner follows a value through method chains (`.clone()`, `.await?`, `.unwrap()`; the receiver's model first, else a turbofish's: `request.user::<User>()`), through a field of a struct that holds a model (`check.user` where `check: ResetCheck` and `ResetCheck.user: User`), and through a crate free function whose return type names a model or such a struct (`find_user(id).await?`). A struct or function name declared twice with different answers resolves to nothing.
   - How to write an update of an unowned model: take it from a typed parameter or extractor, an annotated `let`, or one of the chains above. When the scanner cannot see the type (a `match` arm, a destructuring, a field of a value of unknown type), the write is flagged; annotate the binding (`let mut user: User = checked.user.clone();`) rather than allow-listing it. An annotation of an owned model is flagged like any other owned write, and an annotation that lies does not compile.
   - A write on a raw statement chain (`db::query!("DELETE FROM password_reset_tokens WHERE ..").delete()`, or `raw!`) is the SQL rule's business, not this one's: the statement's literal is checked for workspace tables (`DELETE FROM issues ..` is `raw-sql`), and a statement with no literal is flagged.
   - Bindings from for-loops, `if let`/`while let`, match arms, destructuring patterns and closure parameters are unknown, so they are never trusted. Each block has its own scope.
   - `ws.restore(&row)` (models with `DELETED_AT` only) reads the row through the door, trashed rows included, with `FOR UPDATE`, and sets `deleted_at` to `NULL`; a row of another workspace or one that is not trashed is `OutsideWorkspace`. It dispatches `Updated` and stamps `updated_at`, as PHP's `restore` saves the model. It returns the row as stored.
   - `ws.force_delete(&row)` deletes the row for good (PHP's `delete()` on a model without soft deletes, `forceDelete()` on one with them). It reads the row the same way, trashed included, so a row of another workspace is `OutsideWorkspace`; the `deleting` hook runs and `Deleted` is dispatched. The schema's `ON DELETE` actions ignore workspaces, so a corrupt cross-workspace reference (expected in rows copied from PHP) would let A's delete cascade into, or null a column of, B's rows. Before deleting, inside the same transaction, the door therefore walks the foreign keys into the row's table, read from the database's own catalogue (`information_schema`), and follows `CASCADE` into the rows it would delete, transitively:
     - a referencing row outside this workspace (judged by that table's model's `in_workspace`) refuses the delete with `OutsideWorkspace`, whatever the action (`CASCADE`, `SET NULL`, `RESTRICT`). "Outside" is counted, not negated: every referencing row that the ownership predicate does not prove inside counts, so a predicate that is `NULL` for some row fails closed. No owned table has a nullable ownership column today, so there is no test with one. The referencing rows are read `FOR SHARE`, so a cascaded row cannot change between the walk and the delete;
     - a referencing row in a table with no classified model is `WorkspaceViolation::Unjudged { column: "table.column" }` (403) since its workspace cannot be judged. Today: `cycle_resources`, `github_linked_pull_requests`, `initiative_projects` (waits for an `Initiative` model), `issue_views`, `project_activities`, `project_members`, `project_resources`. The issues module's children are all declared (Phase 2, decision D16), the three dead ones (`IssueSubscription`, `Attachment`, `Reaction`: no PHP reader or writer) only for this walk, so deleting an issue follows `CASCADE` into its comments (and their replies and reactions), relations (either side), resources, subscriptions and attachments in the workspace, and an issue with a GitHub pull request link is still `Unjudged` until Phase 5 declares that model. `media` and `plans` have no foreign key, so no `ON DELETE` reaches them: the walk refuses with `PolymorphicDependants` while a row it would delete still owns media or plans (rule 11). A table with no row pointing at the key does not refuse: nothing would cascade. The parent row's `FOR UPDATE` lock blocks a concurrent insert of a new child (its foreign-key check needs a shared lock on the parent) until the delete commits.
     - Referencing rows inside this workspace then follow the schema's actions, as in PHP. Children PHP deletes by hand before `delete()` are still the caller's (through the door, first, in the same transaction).
     - The registry the walk uses (`OWNED_TABLES` in the door) must list every owned model; `the_doors_owned_tables_are_the_classified_owned_models` checks it against the classification.
   - `ws.trash` needs no such walk: a soft delete is an `UPDATE` of `deleted_at`, which fires no `ON DELETE` action.

   ```rust
   #[laravel::input(fills = Issue)] #[validate(authenticated)]
   pub struct EditIssue { pub title: Sometimes<String>, pub assignee_user_id: Sometimes<Option<u64>> }
   let issue = ws.update(&issue, input).await?;               // input: EditIssue
   ws.trash(&issue).await?;
   let issue = db::transaction(async |_| {
       let number = ws.increment(&team, Team::issue_counter).await?;
       ws.create(NewIssue { number, ..input }).await
   }).await?;
   ```
8. **Authenticated id only:** pass `for_member` and `memberships_of` only the authenticated user's id (the session user or the MCP token user), never an id from input.
9. **Jobs and listeners** carry the workspace id and the acting user id, and re-enter through `for_member` and the door.
   - Never reload an owned model by key alone.
   - Never put an owned model in a job payload: the framework reloads it by key, unscoped.
10. **Listeners on owned models stay after-commit,** which is the default. Never use `#[listener(at_dispatch)]`: `Created` and `Updated` are dispatched before the door's post-checks (references, frozen columns), and only an after-commit listener is skipped when a check rolls the write back.
11. **New models.** A new `#[model]` is listed in `classification` (in the test) as owned, unowned or a tenant root, with a reason.* A counter the code increments is declared in `COUNTERS`, and a column PHP never changes may be declared in `IMMUTABLE`. When unsure, do not declare it.
    - If its table has `workspace_id`, or a foreign key to an owned model's table, it implements `WorkspaceOwned`* and declares each foreign key to a workspace table in `REFERENCES`.*
    - A model whose table is not in `schema.json` is a violation,* unless the table is both excluded by the schema tooling (`is_excluded` in `tests/schema.rs`, read by the test) and listed in the test's `KNOWN_NON_WORKSPACE_TABLES` (the four `oauth_*` tables).
    - A model on such a table is still a violation if it has a `workspace_id` field, a `<owned model>_id` field, or a relationship to an owned model.*
    - The user columns that must be members are declared by hand (not enforced).
    - A model whose parent is polymorphic (`plans`: `planable_type`/`planable_id`, no `workspace_id`, no typed foreign key) is still owned. Its `in_workspace` lists each planable type with that type's ids in the workspace, and a row of any other type matches nothing. **Plan visibility lists the planable types explicitly; a new planable model must be added there** (`src/modules/plans/models.rs`; today `Issue` and `Project`, stored by PHP as their class names because there is no morph map). The parent cannot be declared in `REFERENCES`, so code that attaches a plan reads the planable through the door first (`plan_of_another_workspace_is_not_readable`, `plan_with_unknown_planable_type_is_invisible`).
    - `Media` (spatie/laravel-medialibrary's `media`) is owned the same way: `in_workspace` lists each mediable type with that type's ids in the workspace, and a row of any other `model_type` matches nothing (invisible, and `ws.create` of it is `OutsideWorkspace`). **A new mediable model must be added there** (`src/modules/media/models.rs`; today only `IssueResource`, stored by PHP as `App\Modules\Issues\Models\IssueResource`, its class name; Phase 3 adds `ProjectResource` and `CycleResource`). Code that attaches a file reads the resource through the door first. `media::url(&media) -> Result<String>` is PHP's `getFullUrl()` on the `public` disk (`{APP_URL}/storage/{id}/{file_name}`, each segment `rawurlencode`d, no `MEDIA_PREFIX`) and an error for any other disk. A media row never moves: `model_type` and `model_id` are `IMMUTABLE`.
    - Comments' authors, relations' and resources' creators are member references: checked when the row is written, never re-checked on read. They are `IMMUTABLE`, with the parent issue (comments' `issue_id`/`user_id`, relations' `source_issue_id`/`target_issue_id`/`created_by_user_id`, resources' `issue_id`/`created_by_user_id`), as PHP never changes them. A comment whose author later left the workspace stays readable and editable (its body).
    - Notes for the handlers of Phase 2:
      - A relation is in the workspace only when both issues are: a corrupt row whose other end is elsewhere is invisible from either side (and still refuses `force_delete` of its issue as a row outside). Load relations with one `ws.query::<IssueRelation>()` and the issues with another; a relation whose other issue is not found is not the workspace's (or points at a trashed issue: skip it, decision D5).
      - A reply's `parent_comment_id` is only checked to be a comment of the workspace, not of the same issue: the reply writer checks `parent.issue_id == issue.id` itself.
      - `force_delete` refuses (`WorkspaceViolation::PolymorphicDependants { table }`, 403) when the row, or a row its `CASCADE` reaches, still owns `media` rows (an `IssueResource`) or `plans` (an `Issue` or a `Project`): those tables have no foreign key, so the delete would orphan them. Delete the media rows (and their files) and the plans through the door first. PHP's medialibrary deletes a resource's media with the model; PHP never hard-deletes an issue (it soft-deletes, keeping plans and media), so a hard delete of an issue with plans is refused rather than guessed.
      - `ws.lock` outside a transaction locks nothing (the framework's transaction handle is not something the door can require cheaply); always call it inside `db::transaction`.
    - `Issue::IMMUTABLE` is `team_id`, `number` and `creator_user_id`: PHP has no path that changes them, so `ws.update` refuses them (`Immutable`) for every Phase 2 write.
12. **Relationship leak tests.** When a model gains a `HasMany` or an optional `BelongsTo<Option<T>>` to an owned model, add a corrupted-row test for it to `tests/leaks.rs`:
    - through `related`, the `HasMany` must return only same-workspace children;
    - the optional `BelongsTo` must return `None`.

    The models built so far only have required `BelongsTo`, which fails the query instead.
13. **Keep `src/core/workspace.rs` minimal:** nothing in it is scanned.
14. **Allow-list entries** match exactly one construct each: `path :: rule :: substring :: reason`. `unowned-pivot` cannot be allow-listed.
15. **Join rows** (a join model: `impl JoinRow`, such as `IssueLabel`) are written only through `ws.pivot(owner_column, owner_id, related_column)`, with the call in the same expression:*
    - `pivot` takes only a `P: JoinRow`, so it cannot `sync(&[])` away an ordinary model's rows (`ws.pivot(Issue::team_id, ..)` does not compile). `join_rows_are_pure_join_tables` checks every `impl JoinRow` against `schema.json`: the table has a unique key over exactly two columns, both foreign keys (at least one to a workspace table), and every other column is the auto-increment key, `created_at`/`updated_at`, nullable or defaulted (`team_members.role` defaults to `member`, `initiative_projects.sort_order` to `0`, so both qualify). Each `impl JoinRow` declares `JOINED`, its two joined columns, which the test pins to the table's unique pair; `owner` and `related` must be that pair, in either order, and must differ.
    - `.attach(&ids)` adds the missing rows and returns the ids it added (PHP's `syncWithoutDetaching`, and `firstOrCreate` for a join model such as `TeamMember`); `.detach(&ids)` removes rows and returns the ids that were joined; `.sync(&ids)` makes `ids` exactly the joined set and returns `Synced { attached, detached }`.
    - Both columns must be declared references, else a programming error. Before any write the owner is checked like a reference (`ForeignParent`/`NotAMember`), so a row of another workspace, a trashed parent or a non-member user refuses `attach`, `detach` and `sync` alike. Each inserted row then passes the `create` checks: every reference (the other end too) and the row's ownership. One refusal rolls the whole call back.
    - One transaction that joins the caller's; the owner row (or, for a user owner, their membership) is locked `FOR UPDATE` before the join rows are read `FOR UPDATE`, so writers of one owner's join rows run one after the other. Should an insert still meet the unique key, the pair is re-read with a locking read and, when joined, counted as already joined. That fallback is not exercised by a test: the test harness runs all of a test's queries on one connection, so two transactions cannot interleave. No model events, as PHP's `attach`/`detach`/`sync` write the join table directly. The framework still stamps `created_at`/`updated_at` on the new rows (PHP's `issue_labels` relation has no `withTimestamps`, so PHP leaves them `NULL`; nothing reads them).
    - A join row with its own data (`team_members.role`, `initiative_projects.sort_order`) is created with `ws.create(..)` (both references are checked there too) and removed with `.detach(..)`; its data is changed with `ws.update`.

    ```rust
    let synced = ws.pivot(IssueLabel::issue_id, issue.id, IssueLabel::label_id).sync(&label_ids).await?;
    ws.pivot(TeamMember::team_id, team.id, TeamMember::user_id).detach(&[user_id]).await?;
    ```
16. **The tenant root** (`Workspace`) is written only through the door:*
    - Create: `CurrentWorkspace::create_workspace(owner_user_id, name, join_policy)`. In one transaction that joins the caller's, it inserts the workspace with PHP's slug (`Str::slug(name)`, `workspace` when empty, plus `-` and six random lowercase letters or digits) and the creator's `owner` membership. Each slug is tried as an insert in its own savepoint; one the unique index refuses (taken earlier or by a concurrent insert) moves to a new suffix, five times, then `-YmdHis`. An owner id that names no user is `ForeignParent { column: "owner_user_id", model: "User" }`. It returns the door into the new workspace. Provision the first team (PHP's `TeamProvisioner`) through that door in the same transaction. `owner_user_id` is the authenticated principal (rule 8); normalising the name and the policy (`JOIN_POLICIES`) is the caller's, and an unknown policy is an error.
    - Edit: `ws.update_workspace(fill)` edits the door's own workspace only (there is no parameter naming another). The row is locked, filled, read back, and any changed column outside `WORKSPACE_EDITABLE` (`name`, `settings`; `updated_at` follows) is `Immutable` and rolls back: the slug, the owner, `join_policy`, `logo_url` never change here, as in PHP's settings form. Who may edit (PHP: `owner` or `admin`) is the handler's check on `ws.role()`.
    - `settings` is JSON replaced whole. To change some keys (PHP merges `color` and `telegram` into it), use `ws.update_workspace_with(|locked| fill)`: the closure gets the row as locked in the transaction, so the handler merges its validated keys into `locked.settings` without losing a concurrent edit. Never fill `settings` from raw input. After an edit the returned row is authoritative; `ws.workspace()` still holds the row the door was opened with.
    - Delete: PHP has no workspace deletion (no route, action or MCP tool), so the door has none.

    ```rust
    let ws = db::transaction(async |_| {
        let ws = CurrentWorkspace::create_workspace(user.id, name, policy).await?;
        teams::provision(&ws, team_name, team_key).await?;   // ws.create(Team ..), ws.create(WorkflowState ..)
        Ok(ws)
    }).await?;
    let workspace = ws.update_workspace(WorkspaceSettings { name, settings }).await?;
    ```
17. **Console operators.*** `list_workspaces_for_operator(&Operator)` (every workspace as `(id, name)`, by name) and `add_member_as_operator(&Operator, workspace_id, user_id, OperatorRole)` (`admin`/`member`/`guest`, never `owner`; both must exist; an existing membership is left untouched; joins the caller's transaction) are deliberate exceptions to rules 1 to 3 for a command with no HTTP principal. `user:create` is their only caller.
    - The type is the guard: both take an `&Operator<'c>`, whose field is private and whose only constructor is `Operator::of(&'c Console)`. It borrows the console and is neither `Clone` nor `Copy`, so it cannot outlive the command or sit in a `static` or in application state. A `Console` exists only where the framework runs a command: the application cannot build one, because `laravel::console` keeps its constructors internal (`ConsoleInternals` is not re-exported). `the_application_cannot_construct_a_console` fails if the normal dependencies (`[dependencies]`, `[dependencies.<name>]` with or without `package = ..`, and their `[target.*.]` forms) name a framework crate other than `laravel-rust`; tests get a console through a dev-dependency.
    - Running a command is the other way to reach one, and the framework offers two in running code. `laravel::testing` (not feature-gated) runs any command in-process through `MakesConsoleRequests::command`/`command_args` and returns its output: the arch rule `testing-facade` rejects `laravel::testing` anywhere in `src/` in any form (a path, a `use`, a grouped `use`, `use laravel::*`, a rename of the `laravel` crate, `extern crate laravel as ..`, macro bodies) and the identifiers `MakesConsoleRequests`, `TestCommand`, `TestCommandResult` and `command_args`. The scheduler (`laravel::schedule`, `Schedule::command("name")`) runs commands by name, non-interactively (so `user:create` refuses): the rule `command-runner` keeps it in `src/console/**`. `Application::run` reads the process's own arguments and refuses to start inside a runtime, so a handler cannot use it to run a command. Spawning the binary as a child process (`std::process::Command`) is not detected; it needs a terminal for `user:create`'s prompts.
    - `operator-only` rejects the functions' names outside `src/console/**` (a call, a path, a `use`, a rename, a macro body). `console-module` rejects any `use` or path into the console module outside it (`crate::console`, `crate::console as c`, `use crate::{console, ..}`, `super::console::..`, `self::console::..`, in macro bodies too), and in the crate roots (`src/lib.rs`, `src/main.rs`) any unrooted `console::..` path and any declaration other than a private `mod console;`, so whatever a command module re-exports or wraps stays reachable from commands only. Commands register themselves (`#[command]`), so nothing else needs the module.
18. **Invitations, join requests and discovery** cross workspaces only through the door's named functions, each ported from the PHP site that bypassed the scope. `WorkspaceInvitation` and `WorkspaceJoinRequest` are owned rows, so any hand-written query of them, of `workspace_members` or of the tenant root is flagged (`the_cross_workspace_invitation_reads_cannot_be_imitated`).* Every `user_id` passed is the authenticated principal (rule 8), or the user the caller has just created, in the same transaction, with the invitation's email.
    - Memberships (`WorkspaceMember`) are written only by the door's named paths: `create_workspace`, the console operators, `accept_invitation`, `join_workspace` and `decide_join_request`. `ws.create` of one is `WorkspaceViolation::NamedPathsOnly` (`WorkspaceOwned::CREATABLE = false`), `ws.trash`/`ws.force_delete` of one likewise (`REMOVABLE = false`; PHP has no path that removes a member, and a future one gets a named function that refuses to leave the workspace without an owner), and `role` is `IMMUTABLE`, so `ws.update` cannot promote anyone.
    - Tokens are stored as PHP stores them, in plain text (`Str::random(64)`, unique column), in the framework's redacted `RememberToken` type, so neither `Debug` nor serialization ever shows one; a token shorter than 32 characters is refused before any lookup. The invitation's email is lowercased on every write by the model's hooks (PHP's mutator, `strtolower`), and every comparison uses `same_email` (ASCII-lowercase, like `strtolower`): the database's collation calls `josé@` and `jose@` equal, the door does not. An invitation is usable when not accepted, not declined and not expired (`WorkspaceInvitation::is_acceptable`, PHP's `isAcceptable`).
    - Guest page `invite/{token}`: `invitation_preview(token) -> Option<InvitationPreview { email, workspace_name, account_exists }>` (what PHP's page shows); `None` for an unknown, short or unusable token alike.
    - Accept: `accept_invitation(InvitationRef::Token(t) | InvitationRef::Id(id), user_id) -> CurrentWorkspace`. One transaction (joins the caller's): the invitation locked; unusable is `InvitationError::Unavailable` (404, PHP's "Invitation not available."); by token, a user whose email is not the invited one is `NotAddressedToYou` (403); by id (the inbox), the user's email must be verified and every refusal is `Unavailable`, so pending ids cannot be enumerated; an invitation whose role is `owner` is refused whatever the column allows; the membership gets the invitation's role or is left as it is, also when a concurrent accept inserted it first; the invitation is marked accepted and `Updated` is dispatched, as PHP's `save`. The guest "create the account" branch: in one transaction, create the user with the preview's email and `email_verified_at = now` (as PHP's `forceFill`), then call this with the new id. Put the returned door's workspace in the session, as PHP.
    - Decline (inbox): `decline_invitation(InvitationRef, user_id)`: the same checks, then `declined_at`.
    - Inbox `invitations/pending`: `pending_invitations(user_id) -> Vec<PendingInvitation { id, role, expires_at, workspace: PublicWorkspace { name, slug }, invited_by: Option<name> }>`, usable invitations to the user's email, newest first; empty for an unverified email. Two batched queries fetch the workspaces and inviters.
    - Discovery `workspaces/search`: `discover_workspaces(user_id, q) -> Vec<DiscoveredWorkspace { name, slug, relationship }>`: up to ten workspaces with `join_policy` `open` or `request` whose name or slug contains the trimmed query (wildcards not escaped, as PHP), by name; `relationship` is `member`, `pending`, `open` or `request`.
    - Join `workspaces/{slug}/join`: `join_workspace(slug, user_id) -> JoinOutcome`: unknown slug `JoinError::NotFound` (404), already a member or `open` → `JoinOutcome::Member(door)` (role `member` when joining), `private` → `JoinError::Private` (403; this tells a private slug exists, as PHP), `request` → the user's join request created or reset to `pending` and `JoinOutcome::Requested { workspace, notify }`, where `notify` are the owners and admins PHP mails.
    - Inviting: `ws.invite(email, InviteRole::{Admin, Member, Guest}) -> Invited { invitation, token, workspace_name, inviter_name }`, PHP's `InvitationWriteController::store`. Only an owner or admin (else 403 "Only owners or admins can invite.", checked inside; an admin may invite admins, as PHP). The email is trimmed and lowercased; an empty or over-long one is refused (422). As PHP's `updateOrCreate` on (workspace, email), an existing invitation to that address is re-issued whatever its state (new role, new token, the door's user as inviter, three days' expiry, `accepted_at`/`declined_at` cleared), else one is created; an address that is already a member's is invited all the same, as PHP. The token (64 characters from the CSPRNG, PHP's `Str::random(64)`) is returned once in `Invited::token` for the mail's link and is never serialized from the row. PHP has no revoke and no separate resend: re-inviting is the resend.
    - What the handler still owns: the input validation and its messages (`email` required, an email, at most 255 characters; `role` in `admin`/`member`/`guest`, parsed with `InviteRole::parse`), sending PHP's mail (`WorkspaceInvitationNotification`: the link `/invite/{token}`, the workspace's name, the inviter's name, the email and `expires_at`), and the HTTP answer (PHP: back). For the guest "create the account" branch of accepting: in one transaction, create the user with the preview's email and `email_verified_at = now` (PHP's `forceFill`), then `accept_invitation`.
    - Generic writes are refused for invitations and join requests alike: `ws.create`, `ws.update`, `ws.restore`, `ws.trash` and `ws.force_delete` are `NamedPathsOnly` (`CREATABLE`/`UPDATABLE`/`REMOVABLE = false`); they are written only by `invite`, accepting or declining, `join_workspace` and `decide_join_request`. Reading them with `ws.query` is fine. PHP's pages list no invitations; a page that does may show the email, role, inviter, `expires_at` and `accepted_at`/`declined_at` (the token cannot leave: it is redacted in `Debug` and skipped by serialization).
    - Join requests and the instance-wide user search, inside the workspace: list the requests with `ws.query::<WorkspaceJoinRequest>()`; `ws.decide_join_request(&request, approve) -> Option<JoinDecision { requester, approved }>` for an owner or admin only (else 403, checked inside), `None` when no longer pending, approving makes the requester a `member`; `ws.users_to_invite(q) -> Vec<InviteCandidate { id, name, email, invited }>` for an owner or admin only (else 403, checked inside): non-members whose name or email contains the query (two characters at least), ten by name, `invited` when a usable invitation to that email exists in this workspace.
    - Deviation: PHP's `decide` finds a join request by id in any workspace and then checks the actor administers that workspace; here the request comes from the current door (`ws.query`), so an admin of several workspaces decides in the one the session points at.

Phase 1, first:

- Done in Phase 1 (`feat/phase-1-door`): join rows (rule 15), the tenant root (rule 16), restore and hard delete (rule 7), console operators (rule 17).
- Done in `feat/phase-1-door-2`: invitations, join requests and discovery (rule 18), and the join models `ProjectLabel` and `ProjectTeam` (rule 15). `initiative_projects` waits for an `Initiative` model.
- Changing a member's role or removing a member has no PHP counterpart (no route, action or tool touches an existing `workspace_members` row besides `firstOrCreate`), so the door has neither. When one is ported, the door must refuse leaving a workspace without an `owner`.
- `/oauth/authorize` is in the `web` group and so runs workspace resolution. A session pointing at a workspace the user has left gets `403` there too, as on every web route (PHP parity). Revisit this together with the left-workspace deviation.

- `user:create` uses the operator functions (rule 17): it lists the workspaces (or prints PHP's `No hay workspaces todavía: el usuario se creará sin pertenencia.`), asks `Workspace` (with `Ninguno`) and `Rol` (default `member`), shows `name (role)` in the summary, and creates the user and the membership in one transaction.
- Password strength of `user:create` is the app's default `password` rule, the same one the HTTP forms use; production strictness comes from `password_defaults` in `src/app.rs` (`password_defaults(production: bool) -> PasswordRule`). `tests/user_create_password_rule.rs` installs `app::password_defaults(true)` and pins that the command picks it up with no command-side code.

Holes the tests cannot catch:

- The invitation token is plain text in the database, as in PHP: whoever reads `workspace_invitations` can use a pending invitation.

- Writes and reloads: the rules judge the receiver syntactically. A binding whose model the scanner cannot prove is treated as owned and flagged, which is the safe side. The remaining trust gap is an unowned binding reassigned with `=` (not `let`) to a value the scanner cannot see. `.fill(..)` is not flagged on its own: it only exists on create and update builders, which are reached through a flagged `.update()` or `.create()`, and `[T]::fill` makes a name rule impractical.
- A forged row assembled without a struct literal or an `id` assignment (`serde_json::from_value::<Issue>(..)`, `Clone` of a row obtained elsewhere) is not flagged. It can only reach the database through the door (scoped) or through flagged writes and reloads.
- Jobs and listeners that break rules 9 or 10.
- A `for_member` or `memberships_of` call with a user id taken from input (rule 8).
- Anything in `src/core/workspace.rs`. It now holds the update, trash, increment, restore, hard-delete, join-row, tenant-root and operator paths.
- The pivot sanction is by shape: `attach`/`detach`/`sync` on any `x.pivot(a, b, c)` call. Only the door has a three-argument `pivot`, and the framework's many-to-many writes are reached through `model.relation()`, which the relation rule rejects.
- `impl JoinRow` blocks generated by a macro are not seen by `join_rows_are_pure_join_tables` (as for `WorkspaceOwned`). A `JoinRow` names its two joined columns in `JOINED`, which the test pins to the schema's unique pair and `pivot` checks at run time, so `pivot` cannot be pointed at other columns of a join model.
- `force_delete`'s walk trusts the database catalogue and the models' `in_workspace`. A trigger that writes other tables, or a relation kept without a foreign key, is not seen.
- `database/seeders/` and every directory outside `src/`.
- SQL reaching the database through an API the rule does not list. The listed entry points are `query!`, `raw!`, `query(..)`, `table(..)`, `join`/`left_join`/`right_join` (two or more arguments), `cross_join`, `Builder::new`, `*_raw` methods, `AssertSqlSafe` and `sqlx`. They flag a non-literal argument, so SQL assembled at runtime is caught only where it enters through them.
- Inside macro bodies, only the token-level rules run: create macros, `.create()`, paths to `create`, owned associated paths, relations, plumbing, SQL entry points, `workspace_id`, and the macro form of route registration (rule 1: flagged as unresolvable, never resolved). Handler resolution, aliases, `Self::` paths, `Self { .. }` literals and the uncalled-path check of `table`/`query`/`raw` run only outside macros.
- Route registrations the binding rule does not collect: a router parameter whose type is an alias (`type R = Router; fn routes(route: &mut R)`) or any other name than `Router`; a helper that receives something other than a router (`fn add(r: &mut Builder)`) and registers on it with a non-literal URI; and, inside a macro, a bare identifier handler on a receiver not named like a router with a non-literal URI.
- A custom extractor struct that holds an owned model (`struct Loaded(Issue)` with its own `FromRequestParts`) is not seen through: the handler parameter's type is `Loaded`. Building the `Issue` inside that extractor still needs a flagged entry point or the door.
- `.id` writes that are not an assignment to the field: `std::mem::replace(&mut issue.id, ..)`, `std::mem::swap`, or `*self = Issue { .. }`/`*row = other` (the struct literal is flagged; a whole-row assignment from another value is not).
- The arity rule: `ws.create(input)` is told from the builder's `create()` by its single argument. `builder_create_takes_no_argument` stops compiling if the framework's `Builder::create` ever takes one.
- Code the parser never sees: `build.rs` output and code generated by macros. A generated `impl WorkspaceOwned` fails the classification test (the compiler list names it, the scan does not find it). A generated `#[model]` that is in neither list goes unnoticed.
- Two `#[model]` structs with the same name in different modules collapse into one entry of the classification; join rows and pivot fields are keyed by struct name too.
- Path-form pivot writes (`BelongsToMany::attach(&relation, ids)`) are not matched by the method rule. Getting `relation` at all needs `model.relation()`, which the relation rule flags.
- `User` is unowned and allowed anywhere; reading a user is not a workspace read. `Workspace` is a tenant root and is rejected outside the door.
- `create!` of an unowned model whose struct shares its name with a type in another module. The check is by name, not by resolved path.
- User foreign keys are not checked against the schema; only parents are.
- A model on an excluded table (`oauth_*`) is checked for links to workspace data only by name: a `workspace_id` field, a `<owned model>_id` field, or a relation. A foreign key under another name (`ticket_id` pointing at `issues`) is not seen, because those tables are not in `schema.json`.
- A required `BelongsTo` loaded through `related` from a row whose parent is in another workspace makes the query fail with a `500` instead of leaking. Copied PHP data with such rows would break pages until it is cleaned.
- Read-without-lock on parent checks: `create` checks a parent with a plain read, so a concurrent write could change the parent between the check and the commit. The door's update reads and locks the row first (`FOR UPDATE`), and refuses a changed `workspace_id`. A parent row can still change between the check and the commit only if it is updated outside the door, which the rules reject. The worst case is a reference to a parent soft-deleted in the same instant, never a cross-workspace one.

- **Soft deletes follow PHP's `SoftDeletes`, not the column:** `deleted_at` exists on `comments, github_branches, issues, project_milestones, projects, teams, workspaces`, but PHP filters only `Issue`, `Project`, `ProjectMilestone` and `GithubBranch`. `WorkspaceOwned::DELETED_AT` is set for those only.

## Verified examples

### Migration

Migrations are Rust files in `database/migrations/` with one `pub async fn migrate`, compiled into the binary (`laravel::db::migrations!(fn migrations = "database/migrations")` in `src/app.rs`, `build.rs` reruns on changes). They are forward-only: no `down`, no rollback. On MySQL each DDL statement commits implicitly, so the docs advise one table change per migration file.

```rust
// database/migrations/2026_12_10_000000_create_fw_notes_table.rs
use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("fw_notes", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("title");
            table.timestamp("archived_at").nullable();
            table.timestamps();
        })
        .await
}
```

This produced on MySQL: `id bigint unsigned AUTO_INCREMENT`, `user_id bigint unsigned NOT NULL` + `fw_notes_user_id_foreign` FK `ON DELETE CASCADE`, `title varchar(255)`, `archived_at/created_at/updated_at datetime(6) NULL`. The scaffold migrations use `Transaction<'_>`; the skill text mentions `AnyTransaction<'_>`. I verified `Transaction`.

### Model and query with a filter

`#[model]` derives `Clone, Debug, Serialize`. The table name is the struct name in snake case, pluralized (`FwNote` → `fw_notes`); override it with `#[model(table = "...")]` **(docs only)**. Every field gets a typed column constant (`FwNote::user_id`). Nullable columns are `Option<T>`.

```rust
use laravel::model::{create, model};
use laravel::time::Timestamp;

#[model]
pub struct FwNote {
    pub id: u64,
    pub user_id: u64,
    pub title: String,
    pub archived_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl FwNote {
    pub fn is_active() -> laravel::db::Condition {   // local scope
        FwNote::archived_at.is_null()
    }
}

let notes = FwNote::query()
    .filter(FwNote::user_id.eq(user.id) & FwNote::is_active())
    .order_by(FwNote::id.asc())
    .get()
    .await?;

let note = create!(FwNote { user_id: user.id, title: "queued" }).await?;  // omitted Option fields → NULL
let mut note = FwNote::find_or_fail(id).await?;
laravel::model::update!(note { archived_at: laravel::now() }).await?;    // update! needs a `mut` binding
```

### Middleware

```rust
use laravel::http::{Next, middleware};
use laravel::prelude::*;

#[middleware]
pub async fn require_header(request: Request, next: Next) -> laravel::Result<Response> {
    if request.header("x-fw") != Some("yes") {
        laravel::abort!(403);
    }
    Ok(next.run(request).await)
}

// on a route:
route.get("/fw-guarded", async || "ok").middleware(require_header);
```

Middleware may also take extractors before `request` (for example `auth: Auth<User>`) **(docs only)**. The scaffold appends web middleware in `src/app.rs` with `middleware.web(|web| web.append(...))`.

### Custom extractor

There is no Laravel-specific extractor trait. Handlers accept any Axum extractor, and the framework re-exports Axum as `laravel::axum`. Implement `FromRequestParts` with `Rejection = laravel::Error`, and build on the framework extractors with `?`. `laravel::abort(status)` returns a `laravel::Error` that renders as that status.

```rust
use laravel::auth::Authenticated;
use laravel::axum::extract::FromRequestParts;
use laravel::axum::http::request::Parts;

pub struct CurrentOwner(pub User);

impl<S: Send + Sync> FromRequestParts<S> for CurrentOwner {
    type Rejection = laravel::Error;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> laravel::Result<Self> {
        let Authenticated(user) = Authenticated::<User>::from_request_parts(parts, state).await?;
        if user.email.ends_with("@blocked.test") {
            return Err(laravel::abort(403));
        }
        Ok(CurrentOwner(user))
    }
}

pub async fn index(CurrentOwner(user): CurrentOwner) -> laravel::Result<Page> { /* ... */ }
```

Verified behaviour: a guest gets **401** (not a redirect). `Authenticated` redirects to the login page only when the app defines one, and the scaffold had none. A blocked user gets 403. Since Task 5, `auth::create` is marked `#[laravel::auth::page(login)]`, so browser guests on `Authenticate` routes are redirected to `/login` (verified by `guest_is_sent_to_login`).

### Inertia render

```rust
use laravel::inertia::{self, Page, props};

Ok(inertia::render("Welcome", props! { notes => notes }))   // models serialize via #[model]'s Serialize
```

Shared props come from `HandleInertiaRequests::share` in `src/http/middleware/handle_inertia_requests.rs` (`name`, `auth`, `workspace`, `user_workspaces`, `sidebarOpen`; `errors` is added by the framework). `status` is not shared, as in PHP: the pages that show it (`auth/Login`, `auth/ForgotPassword`, `auth/VerifyEmail`) pass it as a page prop read from the session (`auth::flashed_status`), as PHP's Fortify views do (Task 1.1). `auth/ConfirmPassword` and `auth/TwoFactorChallenge` take no page props (Task 1.2).

### HTTP test with a user

```rust
use app::models::User;
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;

#[laravel::test]
async fn owner_sees_only_their_active_notes(app: Application) -> laravel::Result<()> {
    let me = User::factory().create().await?;
    create!(FwNote { user_id: me.id, title: "mine" }).await?;
    create!(FwNote { user_id: me.id, title: "archived", archived_at: laravel::now() }).await?;

    app.get("/fw-notes")
        .acting_as(&me)
        .await
        .assert_inertia()
        .component("Welcome")          // also checks resources/js/pages/Welcome.tsx exists
        .equals("notes.0.title", "mine")
        .missing("notes.1");
    Ok(())
}

#[laravel::test]
async fn guests_get_401_and_blocked_users_get_403(app: Application) -> laravel::Result<()> {
    app.get("/fw-notes").await.assert_status(401);
    let blocked = create!(User::factory() { email: "x@blocked.test" }).await?;
    app.get("/fw-notes").acting_as(&blocked).await.assert_status(403);
    Ok(())
}

#[laravel::test]
async fn middleware_rejects_without_header(app: Application) {
    app.get("/fw-guarded").await.assert_status(403);
    app.get("/fw-guarded").header("x-fw", "yes").await.assert_ok();
}
```

- The library crate is always `app` (`use app::...` in tests).
- `queue` is **not** in `laravel::testing::prelude`. Import it with `use laravel::queue;`.
- `assert_redirect`, `assert_status(n)`, `assert_ok`, `assert_json(json!(..))` and `.header(k, v)` all exist on the request builder or response; I used each of them.

### Job

```rust
use laravel::queue::{Queueable, job};

#[derive(Queueable)]
pub struct ArchiveNote {
    pub note_id: u64,
}

#[job]
impl ArchiveNote {
    async fn handle(self) -> laravel::Result<()> {
        let mut note = FwNote::find_or_fail(self.note_id).await?;
        laravel::model::update!(note { archived_at: laravel::now() }).await?;
        Ok(())
    }
}

// dispatch (handler or test):
ArchiveNote { note_id: note.id }.dispatch().await?;
```

Jobs are discovered automatically, with no registration. In tests `QUEUE_CONNECTION=sync` (set in `src/testing.rs`), so `dispatch().await` runs the job inline, and I verified that the row was archived. With `let queue = queue::fake();` the job is recorded instead and `queue.assert_pushed::<ArchiveNote>()` passes (verified).

## Read, not run (docs only)

- **Relationships:** `#[belongs_to]`, `#[has_many]`, `#[has_one]`, `#[belongs_to_many]`, through and filtered relationships; never lazy-loaded (eager load with `.with(...)`, count with `with_count`). Route model binding by parameter name, and `scope_bindings()` for nested routes.
- **Authorization:** `#[policy]` structs kept in the model's file; checks via `Auth`/`Request`; abilities can be shared with Inertia.
- **Stateless auth:** implement `laravel::auth::RequestGuard` on a service for bearer tokens; `acting_as` bypasses the guard in tests.
- **Packages:** crates with a service provider that can add config, services, routes, middleware, views, assets, migrations and commands.

## MCP transport: rmcp vs own protocol core (pregunta 3)

Answer: **own protocol core** (`src/mcp/`). `rmcp` was not added as a dependency.

What I checked (2026-12-10, `laravel-rust-http-0.3.0`):

- `routing/router.rs`: the public `Router` registers routes only through `get/post/put/patch/delete/options/any/on(methods, uri, handler)` with `H: Handler<T>` (an async function of extractors), plus `resource`, `redirect`, `fallback` and groups. There is no `nest`, `nest_service`, `route_service` or `merge`, and nothing that accepts an `axum::Router` or a `tower::Service`. `docs/routing.md` documents none either.
- `docs/middleware.md` ("Tower layers") accepts any Tower *layer* as middleware, which wraps requests but cannot serve a path.
- The only way to put rmcp's `StreamableHttpService` behind `/mcp` would be a handler that takes the raw `axum::extract::Request` and forwards it with `oneshot`: undocumented plumbing, not a supported nesting API.
- Even mounted, rmcp builds its own envelopes, error messages and session/SSE behaviour, while the contract here is `laravel/mcp`'s exact wording (`The method [x] was not found.`, `Tool [x] not found.`, `-32002` for resources, `202` with `Content-Type: application/json`, `isError: false` on every result, slash-escaped JSON). Reproducing those would mean fighting the library.

Related findings while building the core:

- **Raw body:** a handler may take `laravel::axum::body::Bytes` as its last argument. The framework does not parse or reject a malformed JSON body before the handler runs, so `/mcp` answers JSON-RPC `-32700` with `200`.
- **`Authenticate` needs a session or a request guard.** On a route registered with `routing.routes(...)` (no `web` group), plain `Authenticate` makes every guest request a `500` ("this route has no request guard and no session"). `Authenticate::via::<G>()` with a `RequestGuard` gives the `401 {"message":"Unauthenticated."}` with `Content-Type: application/json`, and `acting_as` bypasses the guard in tests (verified).
- **The framework's own `405` is JSON** (`{"message":"Method Not Allowed"}`, with a correct `Allow` header). PHP answers an empty `text/html; charset=utf-8` body, so `/mcp` registers its own `405` handler for `GET`, `PUT`, `PATCH` and `DELETE`.
- **JSON key order:** `serde_json`'s `preserve_order` was already on transitively (via `minijinja`); `Cargo.toml` now asks for it explicitly, since `json!` key order is part of the MCP contract.

## MCP tools (Task 10)

Task 10 ported three tools: `current`, `issues-list` and `issues-create`. (`issues-get` is Phase 2/6 work; the merge commit `bd29ba2` and one early AIMS comment name it by mistake, and no other document does.)

A tool is one file under `src/modules/<module>/mcp/`, a unit struct implementing `Tool`, listed in its module's `tools()` (re-exported as `modules::<module>::tools`), which `mcp_registry` in `src/app.rs` chains in PHP's listing order. The recipe:

1. **Contract.** Generate it: `php tools/reference/mcp-tool-stub.php <tool-name>` prints the `DESCRIPTION` constant and the `json!` body of `input_schema` from `mcp-tools-list.json`, in PHP's key order (paste, then `cargo fmt`; "Issues (Phase 2)" below). The shape, by hand: `input_schema` as `json!` in PHP's key order (`description`, `items`, `type` per property; `properties`, `type`, `required` at the top). `tests/mcp_contract.rs` compares both with `mcp-tools-list.json`. No derived schema: `laravel/mcp` emits a shape (key order, `description` first) that no derive reproduces, and the contract test already pins the hand-written one.
2. **Rules.** Copy PHP's `Validator::make` rules into `const RULES: Rules`, as the literal rule strings in PHP's order, and return them from `Tool::rules`. List in `Tool::unvalidated_properties` the properties PHP reads without a rule (`workspace_slug`).
   - `Registry::new` refuses (and the app does not boot) when a rule is not ported, or when the rule fields plus the unvalidated properties are not exactly the schema's properties.
   - Port a missing rule in `src/mcp/validation.rs` (`PORTED`, its check and its Laravel message) before using it.
3. **Call.** `call` is `ToolError::output(tool_fn(ctx, &arguments).await)`, and `tool_fn` returns `Result<Value, ToolError>`.
   - `ToolError::message(..)` is PHP's `Response::error(..)`.
   - `?` on a `laravel::Error` (or `ToolError::failed(..)` where PHP would throw) is the JSON-RPC failure `-32603`, with nothing of the cause.
4. **Resolve first,** as PHP does: `resolve_workspace(ctx, workspace_slug(arguments)?)` from `modules::workspaces::mcp::resolve`.
5. **Validate:** `let args = validate(arguments, RULES)?;`. Read every argument through `args`: `get` (`$data[x] ?? null`), `filled` (`! empty(..)`), `present` (`$data[x]`) and `items`. Each panics on a name the rules do not declare, so a misspelled read fails its first test. Then cast as PHP does (`php_int`, `php_string`, `php_bool`, ...).
6. **Data.** Read only through `ws.query::<M>()`, with one door query per related model for a list (no joins, no `with`). Write through `ws.create(<Fill struct>)`, and counters through `ws.increment`, inside one `db::transaction`.
7. **Present** with `json!` in PHP's key order. Dates use `php_date::iso8601`, and a plan uses `plans::mcp::plan_summary`.
8. **Tests:**
   - Phase 2 tools put their cases in their own `mcp-calls-<group>.json`, written by a dump section (`tools/reference/sections/README.md`); the loader reads every `mcp-calls*.json`. Add the tool's case names to `fixture_cases!` in `tests/mcp_tools.rs` (`every_case_of_the_ported_tools_has_a_test` fails until you do). Add PHP cases for the tool to `tools/reference/dump-contract.php` (append only, so existing cases stay byte-identical), including multi-error validation and the inputs where PHP throws.
   - `fixture_arguments_fit_the_input_schema` then checks those arguments against the schema with no further code.
   - Add a `leak_mcp_<tool>` to `tests/leaks.rs` on `php_dataset`: B's values must answer like values that name nothing.

### PHP quirks carried over

- `issues-list` answers every workspace-resolution failure (foreign slug, no membership) with `No active workspace.`: its `handle()` returns that literal instead of `$this->workspaceError()`, as `current` and `issues-create` do. Each tool keeps its own text, as the fixtures show.
- `issues-create`:
  - An unknown `project_slug` or `cycle_number` is silently ignored (the issue is created without a project or cycle). Only an unknown `team_key`, state, assignee, parent or milestone is an error.
  - Unknown labels are reported in `labels_unknown`.
- Filters and fields use PHP's `empty()`: `team: "0"`, `milestone: "0"` and `cycle_number: 0` count as absent.
- In `issues-list`, `priority` uses `isset`, so `priority: ""` filters on priority 0 (`(int) ""`).
- In `issues-create`, a blank `priority` or `estimate` passes validation (blank values skip their rules) and then throws in PHP (`IssuePriority::from("")`; strict MySQL refusing `""` for a `double`). Both answer the JSON-RPC failure `-32603` (fixture `issues_create_blank_priority`).
- A non-string `workspace_slug` is a type error in PHP (`?string` under strict types): `-32603` (fixture `issues_create_non_string_workspace_slug`).
- Validation messages come plain fields first, then each wildcard's elements (Laravel's `explodeRules` appends the expanded `labels.0`, `labels.1`, …). An object key with a dot is an ordinary element, reported as `labels.a.b` (Laravel escapes dots in data keys). Fixtures `issues_create_validation_errors*`.
- `issues-list` adds one subquery per requested label, as PHP adds one `whereHas` per label. PHP sets no limit on the list; the request body limit (2 MB) bounds it.
- `teams-create` and `teams-list` (Task 1.7b) run no `Validator`; every property is read with `$request->get(..)` (`unvalidated_properties`):
  - `name` is `trim((string) ..)`: a missing or blank name answers `name is required.`, a number or boolean becomes its string, and a list or object is PHP's "Array to string conversion", JSON-RPC `-32603` (`teams_create_array_name`).
  - A `key` that is not a string is ignored and the key is generated from the name (`teams_create_numeric_key`). An empty key is generated too. That case and a missing `name` (`teams_create_missing_name`, answered by the tool's own check) are the arguments PHP's tool logic accepts outside the schema: `LENIENT` in `tests/mcp_contract.rs` lists them by name.
  - A `name` longer than the `varchar(255)` column fails at the insert in PHP (JSON-RPC `-32603`) and here alike (`teams_create_long_name`). PHP has no message of its own for it, so unlike the key collision below it is not turned into a tool error.
  - The role check comes first: a member or guest gets `Only owners or admins can create teams.` (unlike `PATCH /teams/{key}` and the label routes, this tool does check). Neither tool takes a colour or an icon: the team gets `#6366f1` and no icon.
  - `teams-list` orders by `name` only and counts issues without soft-deleted ones (archived ones count), as `withCount('issues')` with `Issue`'s scopes (`teams_list_counts_archived_issues_but_not_trashed_ones`). Model queries select no aggregate column, so it is one `COUNT(*)` per team through the door, as `GET /workspace/teams` does.
  - The role check accepts `owner` and `admin` (`teams_create_as_admin`) and refuses `member` and `guest`.

## Typed routes for the frontend (pregunta 2)

**What the framework offers on the JS side: nothing.** Verified by searching `docs/` and the sources of `laravel-rust-*` 0.3.0, `inertia-laravel-rust` 0.1.2 and `laravel-vite-rust` 0.1.1 for `wayfinder`, `ziggy`, `typescript`, `ts-rs`, `specta` and `.d.ts`: nothing about route generation. The Vite integration is the `laravel-vite-plugin` npm package (manifest and hot file) plus `{{ vite(...) }}` on the Rust side; `@inertiajs/vite` only resolves pages. Server-side URL helpers (`route!`, `{{ route("posts::show", post) }}`, `url::route`) exist, but only for Rust and templates; no route table is exposed to Inertia props.

What does exist, and a generator can build on: `laravel route:list --json` prints `[{methods, uri, domain, handler, middleware}]` (verified; there is no route-name field, a route is identified by its handler path such as `auth::login`), with `{param}` placeholders in URIs.

How the copied frontend uses routes: the PHP app's Laravel Wayfinder output (`resources/js/routes/`, `resources/js/actions/`, `resources/js/wayfinder/index.ts`) is committed here as static files, and the 19 files that import from `@/routes...` / `@/actions...` are unchanged. Nothing at build time needs Wayfinder (the Vite plugin was dropped and `npm run build` passes). The cost is that these files describe the PHP routes (including `@see \App\Modules\...` comments), not the Rust ones.

**Proposal for Phase 1: a small generator, not hand-maintained files.**

- A Node script (for example `tools/frontend/gen-routes.mjs`, no extra dependency) runs `laravel route:list --json` and writes `resources/js/routes/**` in the same shape as the committed files (same exports, `.url()`, `.definition`, `.form()`), so no Vue file changes. A CI step re-runs it and fails on a dirty `git diff`, which keeps the files honest.
- Input gap: `route:list` has no route names and no controller grouping, while the PHP output groups by controller and names by action (`issues.index`). The generator would derive the group and name from the handler path (`issues::index` becomes `routes/issues/index`), so Rust handler modules must follow the PHP action names for the 19 call sites. That is a naming rule to keep during the port.
- Parity check: a test compares the `(method, uri)` pairs the generator emits with those in the committed PHP Wayfinder files for every ported route, so a missing or renamed Rust route fails fast.

| | Generator from `route:list --json` | Hand-maintained files |
| --- | --- | --- |
| Drift | Detected in CI (regenerate and diff) | Silent until a request 404s |
| Cost | About 150 lines of Node plus one naming convention | Nothing up front; grows with every route (473 files in `resources/js` today) |
| Fidelity | Methods, URIs and parameters exact; parameter types and form variants need conventions | Exact where someone remembered to edit |
| Dependency | Needs a compiled app (`route:list` builds first, about 6 s incremental) | None |

Recommendation: keep the committed static files untouched while routes are ported, and build the generator when the first Rust route needs a Wayfinder call that does not exist yet. If the naming rule proves too costly, fall back to hand-maintaining only the routes the Vue code actually calls (the 19 importing files), not the whole generated tree.

## Inherited frontend debt

Measured on 2026-12-10, in this repo and in the PHP project (`C:\laragon\www\dermolinear`, read-only commands only, nothing written there). The Vue code here is a verbatim copy; none of this was introduced by the move.

| Command | This repo | PHP project |
| --- | --- | --- |
| `npm run types:check` (`vue-tsc --noEmit`), count of `error TS` | 16 | 15 |
| `npm run lint:check` (`eslint .`) | 430 errors, 0 warnings | 430 errors, 0 warnings |
| `npm run format:check` (`prettier --check resources/`) | 46 files | 41 files |

`npm run check` (= `lint:check` + `format:check`) and `npm run types:check` are therefore red by inheritance. Gates that must stay green: `npm run build`, `cargo fmt --check`, `cargo clippy --all-targets`, `cargo test`. Do not fix this debt as a side effect of other work.

### The extra `types:check` error and the Profile.vue difference (cause established)

Both files fail identically in the 15 shared errors. The two differences:

- This repo only: `resources/js/components/AppShell.vue(21,30): error TS2322: Type 'unknown' is not assignable to type 'boolean | undefined'.` (line 14 is `const isOpen = usePage().props.sidebarOpen;`).
- `resources/js/pages/settings/Profile.vue`: here `(33,29): error TS18046: 'page.props.auth' is of type 'unknown'.`; in the PHP project `(91,22): error TS2322: Type '{}' is not assignable to type 'string | number | undefined'.`

Cause: two copies of `@inertiajs/core`. `resources/js/types/index.d.ts` augments `InertiaConfig.sharedPageProps` with `declare module '@inertiajs/core'`, which only applies to the top-level `@inertiajs/core`. Here `@inertiajs/vue3` resolves to 3.11.0 and pins its own nested `@inertiajs/core@3.11.0`, while `@inertiajs/vite@3.8.0` pins `@inertiajs/core@3.8.0` at the top level (`npm ls @inertiajs/core`). `usePage()` therefore uses a core without the augmentation and shared props come back `unknown`. Demonstrated: `npm install --no-save @inertiajs/vue3@3.8.0` (single `core@3.8.0`) gives exactly 15 errors, no AppShell.vue error, and the PHP project's Profile.vue message; restoring with `npm install` returned to 16 and the committed lockfile was unchanged. This is a version misalignment (the PHP project resolves all three at 3.0.3), not a copy defect. Aligning the versions is deferred.

### The 5 extra `format:check` files (cause established)

Flagged here and not in the PHP project: `resources/js/components/repo/StatusIcon.vue`, `resources/js/components/repo/issues/IssueActivityRow.vue`, `resources/js/components/repo/projects/ProjectMilestonesTab.vue`, `resources/js/composables/useFavourites.ts`, `resources/js/pages/projects/milestones/Show.vue`. In every one, `prettier` here wants a union type collapsed onto one line (for example `'triage' | 'backlog' | ...` instead of the leading-`|` multi-line form), while the PHP project's prettier accepts the same bytes (`npx prettier --check` on StatusIcon.vue and useFavourites.ts there: all use Prettier code style). Installed versions: prettier 3.10.2 here, 3.8.3 there; `prettier-plugin-tailwindcss` is 0.6.14 in both, so this is the prettier upgrade changing union layout, not class sorting.

### Installed versions that differ (`node_modules/<pkg>/package.json`)

| Package | This repo | PHP project |
| --- | --- | --- |
| vue-tsc | 3.3.14 | 2.2.12 |
| @inertiajs/vue3 | 3.11.0 | 3.0.3 |
| @inertiajs/core | 3.8.0 top level, 3.11.0 nested under vue3 | 3.0.3 |
| @inertiajs/vite | 3.8.0 | 3.0.3 |
| vue | 3.5.47 | 3.5.33 |
| prettier | 3.10.2 | 3.8.3 |
| tailwindcss | 4.3.3 | 4.2.4 |

Same in both: typescript 5.9.3, prettier-plugin-tailwindcss 0.6.14.

### Why vue-tsc is ^3.3 here

The build tool package `vite` is `@voidzero-dev/vite-plus-core@8.3.8001` (the scaffold's override). Its `peerDependencies` (from `node_modules/vite/package.json`) include `"vue-tsc": "~3.2.0 || ~3.3.0"` and `"@vue/language-core": "~3.2.0 || ~3.3.0"` (peer-optional). With the PHP project's `vue-tsc ^2.2.4`, `npm install` failed with `ERESOLVE ... peerOptional vue-tsc@"~3.2.0 || ~3.3.0" from vite@8.3.8001`.

## Deliberate deviations from the PHP app

- Invitations by id and the invitation inbox want a verified email, and by id every refusal reads `Invitation not available.` (404). In PHP a signed-in user can change their profile email to anyone's (only `email_verified_at` is cleared, and `verified` blocks nothing), then sees that address's invitations in the inbox and accepts them by id, joining another tenant with the invitation's role; PHP's inbox also answers 403 "not addressed to you" for a pending id that exists. The link's token proves the mailbox and stays as PHP. `src/core/workspace.rs`
- **Two PHP 500s of the team routes are validation errors here** (owner's ruling, Task 1.6; `a_null_color_is_a_validation_error_not_a_500`, `a_key_that_normalises_onto_an_existing_one_is_a_validation_error`, `create_team_answers_a_duplicate_key_with_a_validation_error`). (1) `PATCH /teams/{key}` with `color: null` passes PHP's `nullable` rule and then fails on the NOT NULL column (500, nothing saved); here it is a `422` on `color` ("The color field is required.") and nothing is saved. (2) `POST /teams` checks uniqueness on the typed key but stores the normalised one, so `my-key!` could pass the form and hit the unique index (500); here the normalised key is checked and answers `422` "The key has already been taken." on `key`, and `create_team` maps the unique index's refusal to the same error. The PHP cases stay in `teams-write.json`; the replay overrides `update_null_color_fails` with a comment.

- Workspace slugs transliterate with `deunicode` where Laravel's `Str::slug` uses `voku/portable-ascii`. Latin text agrees (`Café Ñandú` gives `cafe-nandu`); symbols differ: `deunicode` spells many emoji and signs as ASCII words, where Laravel drops them. Only the slug's readable part changes; uniqueness does not depend on it.

- **`resources/js/pages/auth/TwoFactorChallenge.vue` is the first copied frontend file that is not byte-identical to PHP** (controller's ruling, Task 1.2 fix round, flagged to the owner). One line moved: `const showRecoveryInput = ref<boolean>(false);` now comes before the `authConfigContent` computed. In the original, `watchEffect` (which runs at once) reads that computed, which reads `showRecoveryInput` before its `const` line: the page threw `ReferenceError: Cannot access 'F' before initialization` (then `Cannot read properties of undefined (reading 'buttonText')`), the form never rendered, and no two-factor user could sign in through the browser. The PHP app has the same bug (its source is identical and its own build, `public/build/assets/TwoFactorChallenge-CEciUT0E.js`, has the same order). No other Vue file was changed; no test or script checks frontend byte-identity, so there is no exception list to update.
- Appearance cookie values: PHP's `HandleAppearance` shares whatever the `appearance` cookie holds (Blade escapes it), so an unknown value renders no `dark` class and skips the media query. Here anything other than `light`/`dark`/`system` becomes `system`, so the value only ever selects a fixed string. `src/http/middleware/appearance.rs`
- `user:create` failed rules print the framework's messages (`The email field must ...`). `src/console/user_create.rs`
- `nonce`: `<script nonce="{{ csp_nonce() }}">` renders `nonce=""` while no CSP is configured. `resources/views/app.html`
- `lang`: hard-coded `<html lang="en">` instead of PHP's `str_replace('_', '-', app()->getLocale())`. `resources/views/app.html`
- Fonts: plain `<link>` tags in the root template instead of `laravel-vite-plugin`'s `fonts` option (the Rust `vite()` helper emits entry tags only). `resources/views/app.html`
- Shared props (Task 7): `workspace` and `user_workspaces` follow PHP's `workspacePayload`/`userWorkspacesPayload` and are `inertia::lazy`, like PHP's closures (a partial reload that does not ask for them leaves them out). PHP runs two cycle queries per team; here two queries cover all teams (same rows, same first-by-`starts_at` pick). `sidebarOpen` reads the `sidebar_state` cookie, which is excluded from encryption together with `appearance`, as PHP's `encryptCookies(except: ..)`. `status` moved from the shared props to the login page's own props, where Fortify puts it (the issues page has no `status` in PHP). `src/http/middleware/handle_inertia_requests.rs`, `src/app.rs`
- `issues/Index` (Task 7): PHP's `whereHas`/`orderByRaw` become door subqueries (`is_in(ws.query::<..>().select_column(..))`) and `in_order_of(priority, [1, 2, 3, 4, 0])`, which compiles to `CASE … THEN 0..4 ELSE 5 END`. For priorities 0–4 (the only ones `IssuePriority` can cast; PHP throws on any other) the order is exactly PHP's `CASE WHEN priority = 0 THEN 5 ELSE priority END`, and out-of-range values sort last in both. The only divergence is among out-of-range rows: PHP orders them by their value (and ties 5 with 0), the port ties them all after 0, then `updated_at desc`. The eager loads become one door query each, matched in memory: `workflowState`, `project` (from the page's own project list), `labels` (`issue_labels` rows, then labels, in `label_id` order within an issue: PHP's `belongsToMany` load has no `ORDER BY`), plus `assignee` from `users`.
- Cross-workspace references in copied rows on `issues/Index` (Task 7, the leak exception): an issue whose project, label (through `issue_labels`) or workflow state is in another workspace is rendered with `project: null`, without that label, and with `state: null` (the page types `state` as nullable and groups by `state_id`, so in the status grouping such an issue sits in no group, exactly as PHP's own grouping would treat a state outside the team). PHP would show the other workspace's project, label and state names. `state_id` stays the row's own column value, as PHP outputs it. An issue whose `team_id` points at another workspace is not in the selected team, so it never appears. `cycle_id` and `parent_issue_id` are not output by this page. Assignees are not workspace data (`users` is unowned): any assignee is shown, as in PHP, even a non-member. The page never fails the list over one such row (it used to `500` through the required `BelongsTo` loaded with `related`). `leak_issues_index_corrupted_references`. `src/modules/issues/handlers.rs`
- Query string on `issues/Index` (Task 7): the framework's `TrimStrings` trims query values (Unicode whitespace and NUL; Laravel's `TrimStrings` uses `Str::trim`, which also strips `Str::INVISIBLE_CHARACTERS` such as U+200B, U+200D, U+FEFF and U+3164: a value padded only with one of those invisible characters is trimmed by PHP and kept here), and a repeated key keeps the last value, as PHP does (`issues_index_honours_each_filter`). Each `labels` piece is then trimmed with PHP's `trim()` set (`" \t\n\r\0\x0B"`, not NBSP).
- `verified` middleware: PHP puts `/dashboard` (and the rest of its `auth` group) behind `['auth', 'verified']`; here only `Authenticate`. Not a behaviour difference: PHP's `User` is not `MustVerifyEmail`, so `verified` never blocks there. `User` derives the framework's `MustVerifyEmail` (it gives the methods PHP's model inherits from Laravel's base class), and no route uses `RequireVerifiedEmail` (`unverified_users_are_not_blocked`). `src/routes/web.rs`
- Password confirmation and two-factor (Task 1.2), in `src/actions/two_factor.rs`, `src/http/middleware/password_confirmation.rs`, `src/http/handlers/{confirmable_password,confirmed_password_status,two_factor_*,confirmed_two_factor_authentication,recovery_codes}.rs` and `auth::sign_in`:
  - **Encryption format:** `two_factor_secret` and `two_factor_recovery_codes` are encrypted with the framework's encrypter (`crypt::encrypt_string`; the codes as a JSON list). Fortify uses Laravel's encrypter with PHP serialization. Neither app reads the other's values; `tools/copy-data.sh` nulls the three columns, so 2FA users re-enrol. A value this app cannot decrypt (a PHP row copied without nulling) makes the account "two-factor enabled but unusable": the login **fails closed** with "Two-factor authentication for this account must be set up again. Please contact an administrator." on `email` and no pending login (a wrong password still gets `auth.failed`, so this cannot probe which accounts use 2FA); the challenge refuses it too (JSON: 422 on the field used; a browser is sent straight to `/login` with the message on `email`, since the challenge page would only redirect there and lose the flash: `undecryptable_secret_at_the_challenge_reaches_the_login_page`). PHP would answer `500` (`DecryptException`) in both places. The management endpoints answer `500` on such a value, as PHP. `undecryptable_two_factor_secret_fails_closed`
  - **Replay protection:** Fortify caches the last accepted timestamp under `fortify.2fa_codes.{md5(code)}` for 60 s, a key shared by every user (one user's accepted digits block the same digits for everyone for a minute) and read-then-written (two concurrent requests with one code can both pass). Here an accepted step is claimed with `cache::add("two-factor:used:{sha256(secret)}:{step}")` for 90 s (the whole window): per secret, atomic, and the key holds no secret. Like Fortify, a code of an *older* step that was never used is still accepted inside the window. `totp_code_cannot_be_replayed`
  - **Recovery codes:** a code is used by an `UPDATE … WHERE two_factor_recovery_codes = <the ciphertext read>` whose affected-row count decides, so two concurrent requests with one code cannot both sign in; Fortify reads, replaces and saves without a check. Matching is constant-time, as Fortify's `hash_equals`. `recovery_code_is_single_use_and_replaced`
  - **Rate limit on `POST /user/confirm-password`:** PHP has none. Added: 5 a minute per user, whatever the address (a user + IP key could be reset by rotating addresses), every attempt counted (as the login), so a signed-in session is not an oracle for unlimited password guesses. The `two-factor` limiter (5 a minute per `login.id`) is PHP's key and count, as a token bucket like the login's; a new session and a repeated password step keep the same key. `password_confirmation_is_rate_limited`, `challenge_is_rate_limited`, `challenge_limit_survives_a_new_session_and_password_step`
  - **Stricter than Fortify (fix round 1, each with a test seen failing first):**
    - The password step regenerates the session id before storing `login.id` (Fortify keeps the id until the code is accepted), so a session id planted before the login never holds the victim's pending login. `password_step_regenerates_the_session`
    - Confirming two-factor, and a forced re-enable of an existing secret, rotate `remember_token` in the same `update!` that sets `two_factor_confirmed_at` (or the new secret), so no failure can leave two-factor enforced with old cookies still valid: the framework's recall compares the cookie's token with the stored one, so a "remember me" cookie issued before the second factor was required no longer signs the user in without the challenge (Fortify leaves remember cookies valid). **This includes the device that confirms:** it stays signed in for its current session, but is no longer remembered until its next sign-in (with the challenge). `confirming_two_factor_retires_old_remember_cookies`
    - Two-factor turned off between the two steps: the challenge drops the pending login and redirects to `/login` with no message (Fortify answers `500`, decrypting a null secret). The "must be set up again" message is kept for values this app cannot decrypt. `disabling_two_factor_between_the_steps_drops_the_pending_login`
    - Recovery codes this app cannot decrypt, with a `recovery_code` submitted: the same clear `422` (a browser: `/login` with the message on `email`) as an undecryptable secret, pending login dropped, instead of a `500`. `undecryptable_recovery_codes_fail_closed`
    - Every sign-in that is not challenged forgets `login.id` and `login.remember` (Fortify leaves a stale pending login in the session). `ordinary_sign_in_forgets_a_pending_login`
  - **Codes are trimmed:** the framework's default `TrimStrings` (as Laravel's) trims `code` and `recovery_code`, so a pasted code with surrounding whitespace is accepted, as in PHP. `whitespace_around_a_code_is_ignored`; neither is flashed as old input (`challenge_never_flashes_the_codes`).
  - **Forced re-enable keeps `two_factor_confirmed_at`**, as Fortify: `POST /user/two-factor-authentication` with `force` replaces the secret of a confirmed user and the new, not yet scanned, secret is enforced at the next sign-in. Kept for parity; the copied Security page never sends `force`, so only a direct request uses it.
  - **Atomicity, as tested:** two whole HTTP challenges joined in one test do not line up on the TOTP claim (the harness pins one connection and their awaits are offset), so `concurrent_challenges_with_one_totp_code_end_to_end` checks the outcome only and the claim's atomicity is pinned on `verify` with the `database` cache store (`concurrent_verifications_of_one_code_pass_once`, fails with a get-then-put claim); the recovery-code swap is pinned both end to end (`concurrent_challenges_with_one_recovery_code_sign_in_once`) and on a stale read (`recovery_code_swap_refuses_a_stale_read`), both failing with an unconditional update.
  - **QR code:** the SVG comes from the `qrcode` crate (192 px, no quiet zone, `#2d3748` on white, error correction L, XML declaration trimmed), not BaconQrCode, so its markup differs; the encoded otpauth URL is google2fa's, byte for byte (`json_shapes_match_the_php_reference`, `the_otpauth_url_follows_google2fa`).
  - **JSON escaping:** PHP's `JsonResponse` escapes `/` (`otpauth:\/\/…`, `<\/svg>`); here slashes are not escaped. Decoded values are equal.
  - **Two-factor codes are never flashed as old input:** `code` and `recovery_code` are `Password` fields of the challenge and confirmation forms, which the framework never flashes (scoped to these forms, as Task 1.1 did for the reset token). Fortify's failed-challenge response flashes no input either; this also covers validation failures. `confirming_two_factor_needs_a_valid_code`
- Logout over JSON: Fortify answers `204` to a JSON `POST /logout` (seen while capturing `two-factor-json.json`); `auth::destroy` always redirects. Not part of Task 1.2; noted for the `/logout` row.
- Login redirect: a successful login goes to `/dashboard` (Fortify's `home`), which redirects to `/issues`. This is PHP parity; the plan's brief said `/issues` directly. `src/http/handlers/auth.rs`, `src/http/handlers/dashboard.rs`
- Labels (Task 1.7, `src/modules/teams/labels/`):
  - **`GET /labels/{id}/preview` works.** PHP answers `500` (it counts from the table `issue_label`; the table is `issue_labels`). The port answers the shape the controller builds and `useEntityPreview.ts` types (`id, name, color, description, team {id, name, key}, issues {total}`). `total` is the label's issues of the workspace that are not soft-deleted, the same number as the labels page's `issues_count` (PHP's raw count of join rows would include trashed issues; flip to `ws.query::<IssueLabel>()` alone if the owner prefers it). No PHP fixture can exist: `tests/fixtures/handwritten/label-preview.json` is written by hand and says so; PHP's `500` is recorded as `preview_is_a_server_error_in_php` in `labels-calls.json`.
  - **Renaming a label onto a name another label of its team has is a validation error on `name`** ("The name has already been taken.": `422` for JSON, redirect back with `errors.name` otherwise), scoped to the team, excluding the label itself, case-insensitive like the column. PHP does not validate it: the unique index fails and the answer is a `500`. The index stays the backstop for two racing renames, mapped to the same error (not exercised by a test: the harness runs a test's queries on one connection). The two recorded PHP `500` cases stay in `labels-calls.json`; the replay overrides them explicitly (`RENAMED_ONTO_A_TAKEN_NAME`). Creating still dedupes (`firstOrCreate`), it never errors. `renaming_onto_a_taken_name_is_a_validation_error`.
  - The team or label is resolved before the body is validated, as PHP does: a missing or foreign id with an invalid body is a `404` (`a_missing_team_or_label_is_a_404_before_the_body_is_validated`). The handlers take `Request` and call `request.validate::<T>()` after the lookup (the `Valid<T>` extractor would validate first).
  - Validation messages are PHP's (`labels-calls.json`): an explicit `null` colour reads "The color field must be a string." (the framework would say "required", so the rule's message is overridden).
  - `POST /teams/{key}/labels` is `firstOrCreate` as in PHP (find, then insert): two concurrent first requests for one name can still collide on the unique index and answer `500`, as PHP.
- Password reset and email verification (Task 1.1), in `src/actions/password_broker.rs`, `src/http/handlers/{password_reset_link,new_password,email_verification}.rs`, `src/mail.rs`:
  - A reset ends the user's other sessions and "remember me" cookies. PHP keeps them (no `AuthenticateSession`; only the rotated `remember_token` stops old remember cookies). The framework's session guard binds every session to a fingerprint of the password hash, whoever writes the hash (`laravel-rust-http` 0.3.0 `auth/guard.rs`, `fingerprint`). `reset_ends_the_users_other_sessions`
  - `password_defaults` keys on `is_production()`: only `APP_ENV=production` gets the strict rule (min 12, mixed case, letters, numbers, symbols); `APP_ENV=staging` (or any other name) gets the lax rule of 8 characters. Use `production` on every environment that holds real accounts. PHP's `Password::defaults` keys on `app()->isProduction()` too.
  - The PHP fixtures in `tests/fixtures/php` carry the source deployment's `APP_NAME` string (in mail subjects, `name` props and the like); tests substitute the running app's name where it matters, but the raw fixture files are not neutral.
  - `Password::defaults` in production omits PHP's `uncompromised()` (the haveibeenpwned range API): the framework's `PasswordRule` has no such rule and this task adds no HTTP call. The other production rules (min 12, mixed case, letters, numbers, symbols) and their messages are PHP's. `src/app.rs`
  - Two concurrent resets with the same token: PHP lets both through (it deletes the token after saving the password); here the transaction that saves the password first deletes the row the token was checked against (`DELETE … WHERE email = ? AND token = <the checked hash>`), and only the request whose delete hit a row saves. A token replaced in between (a new link) is not consumed by the old one (`a_replaced_token_cannot_be_claimed`). As with the OAuth concurrency tests, the harness runs every query of a test on one connection, so the test shows the claim itself, not two live requests.
  - Creating a token is one upsert on the `email` primary key (`INSERT … AS new ON DUPLICATE KEY UPDATE`, MySQL 8.0.19+), where PHP deletes then inserts: two first requests at once can neither deadlock nor collide on the key; the later token wins, as in PHP.
  - The token never goes back to the session as old input of a failed form: the form declares it as a `Password` field, which the framework never flashes (scoped to this form; the earlier global `dont_flash(["token"])` is gone, so a future form field named `token`, such as an invitation's, flashes normally). PHP flashes only `email` when the broker refuses, but all input except passwords when the first validation fails, so the token could reach the session store there.
  - Reset links are built from `APP_URL`, not from the request: PHP's `url(route(...))` uses the request's host, as `route!` does here. With the host check of `TrustHosts` off (see below), a forged `Host` or `X-Forwarded-Host` on `POST /forgot-password` would otherwise mail the victim a valid token on another site. `reset_link_ignores_the_request_host`, `src/http/handlers/password_reset_link.rs`
  - Host checking is stricter than PHP: the framework's global `TrustHosts` answers `400` to any host other than `APP_URL`'s (and its subdomains) when `APP_ENV` is neither `local` nor `testing`; PHP never calls `trustHosts()`, so it answers every host.
  - The verification link is still signed for the request's origin (`EmailVerification::url`; the framework has no public way to sign an absolute URL we choose). Outside `local`/`testing` `TrustHosts` rejects a forged host first. In `local`/`testing` a forged `Host` yields a link to that host (`verification_link_is_built_for_a_trusted_host_only`); only the logged-in user can trigger it, the mail goes to their own address, and the link verifies only their own address, so the residual risk is a user sending themself a link to another site.
  - The reset page answers with `Referrer-Policy: same-origin`, so the token in its path never reaches another origin in a `Referer`. PHP sends no such header.
  - `throttle:6,1` on the verification routes is the framework's token bucket, not PHP's fixed window (as the login throttle). One counter per user for both routes in both.
  - The verification link is the framework's signed URL (`EmailVerification::url`: `/email/verify/{id}/{sha1(email)}?expires=…&signature=…`, 60 minutes, as PHP's). The signing scheme is Laravel's (HMAC-SHA256 of the URL with `APP_KEY`), so a link signed by one app verifies in the other only if both share `APP_KEY` and the host the link names.
  - Reset tokens are compared after `created_at` is read from `password_reset_tokens`: both apps must store true UTC there. This database does (the driver's session zone is `+00:00`), and the PHP app's rows become UTC through `tools/copy-data.sh` (see "Timestamps and the MySQL session time zone"); the PHP app must never write into this database (see "Before production": cut over by copy, never share it). `a_php_issued_token_row_is_honoured` only proves that a row with a true-UTC `created_at`, however it got there, is honoured.
  - Error bodies: a tampered, expired or foreign verification link is a `403` in both, rendered as the `Error` page here (see "Error pages"). PHP's `403` for an id/hash mismatch says "This action is unauthorized."; here "This verification link is invalid.".
  - Mail HTML: the framework's mail layout (`laravel::mail.message`), not Laravel's Blade markdown theme. Subject, sender, recipient, text body, visible text and links equal the PHP mail (`reset_mail_matches_php_fixture`, `verification_mail_matches_php_fixture`); markup and styles differ.
- Registration: not ported (PHP's Fortify `registration` feature is disabled too, and `canRegister` is `false` in both).
- GitHub sign-in (Task 1.3), in `src/http/handlers/github_oauth.rs`, `src/actions/github_oauth.rs`, `src/config/services.rs` (`GithubOAuthController` + Socialite's `GithubProvider`; `tests/github_oauth.rs`):
  - **Same as PHP:** URLs and verbs (`GET /gh/redirect`, `GET /gh/callback` for anyone, `DELETE /gh/disconnect` behind `Authenticate`), scopes (`user:email,read:user,read:org`, Socialite's order), the `gh_intent` session key (anything but `connect` is `login`), `errors.github` on `/login` (login intent) or `/settings/profile` (connect), `status` `github-linked`/`github-unlinked`, `/issues` after sign-in (`intended` first), `remember: true`, no rate limit, no stored access token (PHP stores none either; the token only lives inside one callback), no user is ever created, the "No account in this workspace matches GitHub user @login..." message. PHP already takes only the primary email that GitHub has verified (Socialite's `getEmailByToken`), so verified-email adoption is not a deviation. Socialite uses `state` (no PKCE) and so does this.
  - **Deviation, 2FA:** a user with confirmed two-factor who signs in through GitHub goes through `auth::sign_in` like a password login: no session until `/two-factor-challenge` passes (PHP's `Auth::login` skips the challenge, `GithubOAuthController.php:128`). A secret this app cannot decrypt fails closed on `errors.github` at `/login` (not on `email`: the callback has no form). `github_sign_in_of_a_two_factor_account_waits_for_the_challenge`, `an_undecryptable_two_factor_secret_fails_closed`.
  - **Deviation, `state`:** Socialite's state is also single use there (`pull`), but PHP answers a callback `error=` before looking at it. Here the state is checked first (constant time, pulled whatever happens) and GitHub's `error_description` is shown only for this attempt's state; without it the visitor sees the generic failure, so a crafted `/gh/callback?error_description=...` link cannot put its own text on the login page. A bad state is PHP's "GitHub authentication failed..." message with `(Detail: invalid state)`; `Detail` is a fixed phrase, never the exception text.
  - **Fix round 1:**
    - An adoption of an account that must pass the challenge is not written at the callback: the link is held in the session (`login.github`, bound to the pending user id) and `two_factor_challenge::store` applies it once the code is accepted (`github_link::apply_held`). An abandoned or failed challenge, or an unusable secret, links nothing. `sign_in` and the challenge's `forget_pending` drop whatever is held, so a held link never reaches another user's login.
    - Every link write is in `src/actions/github_link.rs`: one transaction that locks the rows holding the GitHub id (and, for connect, the user's own row), writes (adoption with `WHERE github_id IS NULL`, 0 rows = refused), then checks that exactly one row holds the id, else rolls back and refuses. `users.github_id` has no unique index, so this is the only guard against duplicates; two simultaneous first links of one id are serialised by the row locks only when a holder row exists, so a residual window remains when no row holds the id yet (the post-write check then refuses both or one).
    - Connect replaces an existing different link of the same user, as PHP, behind the password confirmation.
    - Empty or relative `APP_URL` (or one that is not http/https): the redirect answers "GitHub OAuth is not configured" and the callback exchange fails closed; GitHub is never sent a relative callback.
    - `Login.vue` never renders `errors.github` (copied verbatim from PHP): every failure above is silent to the user in the browser, as it is in PHP. Frontend is not edited.
    - Credential-change hook: wired, see the next item.
  - **Deviation, adoption:** by email only an account with no GitHub link yet (PHP overwrites the link of an account already linked to another GitHub id: a takeover for whoever owns a verified email GitHub account with that address), and only if the email equals GitHub's ignoring ASCII case (MySQL's collation also folds accents). Unlinked-to-another-account rule on connect is PHP's. Two users holding one `github_id` (`users.github_id` has a plain index, no unique one; two racing connects could produce it) sign nobody in.
  - **Deviation, connect needs a recent password confirmation:** linking adds a way to sign in, and PHP links with the session alone (the connect branch of `callback`, no `password.confirm`). Here `GET /gh/redirect?intent=connect` redirects to `/user/confirm-password` (same gate as `require_password`, back to the connect URL afterwards) and the callback re-checks the confirmation before calling GitHub or linking; a lapsed one is refused on `errors.github` at `/settings/profile`, nothing linked. The login intent is not affected. `starting_a_connect_asks_for_the_password_first_and_comes_back`, `a_connect_callback_without_a_recent_confirmation_links_nothing`.
  - **Disconnect is PHP's** (no confirmation: it removes a credential). PHP cannot leave an account without a way in either: `users.password` is NOT NULL and disconnect never touches it, so there is no "last credential" check to mirror (an invited user whose password nobody knows is the same in PHP).
  - **Deviation, OAuth grants end when the way in changes:** connect, adoption by email (including the one applied after the challenge) and disconnect each call `oauth::tokens::revoke_all_for_user` inside the same transaction as the write (`src/actions/github_link.rs`), so a bearer token never outlives a changed credential (PHP leaves Passport tokens alive). Only a write that happens ends them: a refused link, an abandoned challenge or a plain GitHub sign-in of a linked account leave them. `connecting_github_ends_the_users_oauth_grants`, `disconnecting_github_ends_the_users_oauth_grants`, `adopting_an_account_by_email_ends_its_oauth_grants`, `the_adoption_applied_after_the_challenge_ends_the_grants_then` (access token 401 on `/mcp`, refresh refused, another user's grant untouched). The per-address limiter of the guest POSTs does not touch `GET /gh/redirect` and `GET /gh/callback` (`the_github_routes_are_not_behind_the_per_address_limit`).
  - **Redirect URL** is `APP_URL/gh/callback`, never the request's host (as the reset link); `GITHUB_REDIRECT` is not read. HTTP calls use `laravel::http::client` (10 s timeout each), faked with `client::fake()` in tests; `with(..)` patterns match anywhere in the URL and in registration order, so `api.github.com/user/emails` is registered before `api.github.com/user`. The `GITHUB_CLIENT_ID` check in the redirect alone is PHP's; a missing secret fails at the callback.
  - Not exercised against the real GitHub (no OAuth App here). `/settings/profile` (the connect/disconnect landing page) is Phase 6: until then those redirects end on the `Error` 404 page.
- Password rehash on login: PHP (`hashing.rehash_on_login`) silently rehashes a hash whose cost differs from `BCRYPT_ROUNDS`. Phase 0 never rewrites a hash, so the PHP app keeps working on its own copy of the data and the framework's `attempt`/`validate` (which rehash) are not used. `src/http/handlers/auth.rs`
- Login throttle algorithm: PHP's `throttle:login` is a fixed 60 s window (5 hits, then 429 until the window started by the first hit expires); the framework's limiter is a token bucket (5 at once, then one more every 12 s). The 6th request inside a minute is a 429 in both. `src/http/handlers/auth.rs`
- Login throttle counting: PHP's route middleware runs before `LoginRequest` validation, so a request with an empty field also counts; here the handler counts after validation, so such requests are not counted. The key also skips `Str::transliterate` (lower-casing only), which differs only for non-ASCII emails.
- No workspace: resolved in Task 1.4. `require_workspace` redirects an authenticated user with no membership to `/onboarding`, as PHP's `RequireWorkspace` (see "Workspaces (Task 1.4)"). A request that expects JSON still reaches the `CurrentWorkspace` extractor, which answers `403` where PHP's controllers answer an empty page or list; `GET /issues` with `Accept: application/json` is the visible case.
- Left workspace in the session: a session whose `current_workspace_id` names a workspace the user has left gets `403` on every web route (identical to PHP's `ResolveWorkspace`; Phase 1 should revisit it), **except `POST /logout`**. PHP appends `ResolveWorkspace` to the `web` group, so its `403` also traps logout; here logout is registered `.without_middleware::<resolve_workspace>()` in `src/routes/web.rs`, so nobody is locked into a workspace they no longer belong to. `a_user_whose_workspace_answers_403_can_still_log_out`. `src/core/workspace.rs`
- A sign-in forgets the previous identity's session keys (`current_workspace_id`, `auth.password_confirmed_at`), after the password and after the two-factor challenge (`forget_previous_identity` in `src/http/handlers/auth.rs`). Laravel's login regenerates the session id but keeps the data, so a second person on the same browser would inherit the first one's workspace and password confirmation. `signing_in_forgets_the_previous_identitys_session_keys`, `completing_the_challenge_forgets_the_previous_identitys_session_keys`
- **OAuth grants end when a credential changes** (stricter than PHP/Passport, which never revokes on a reset or a two-factor change): the password reset, confirming two-factor and a forced re-enable call `oauth::tokens::revoke_all_for_user` in the transaction that changes the credential. It marks the user's unused authorization codes used, then revokes their refresh tokens and their access tokens (lock order: code, refresh, access, as `exchange_code` and `refresh` take them), and repeats the two token updates once, because a conditional `UPDATE` that waited for a concurrent rotation may have scanned past the rows that rotation inserted. An exchange or a refresh that claims its row after the revocation finds it used or revoked and is refused, so nothing is issued after the revocation commits; one that claimed first has committed before the statement that waited for it resumes, and the second pass sees what it issued. `resetting_the_password_revokes_the_users_grants`, `confirming_two_factor_revokes_the_users_grants`, `a_forced_two_factor_re_enable_revokes_the_users_grants`, `an_unused_code_does_not_survive_a_password_reset`, `an_unused_code_does_not_survive_confirming_two_factor`. Paths not ported yet (settings/password, account deletion) must call it too (list in the doc comment of `revoke_all_for_user`). The residual window is the harness's: the concurrent interleaving is argued from the lock order above, not exercised (the test harness pins one connection per test).
- **Per-address limit on the unauthenticated costly endpoints** (stricter than PHP, whose limiters key on the email or the pending login, so a client that rotates them never meets one): `POST /login`, `/forgot-password`, `/reset-password` and `/two-factor-challenge` share one bucket of 30 a minute per client address (`Throttle::per_minute(30).bucket("guest-ip")`, the address behind the trusted proxies), on top of the existing per-identity limiters, whose behaviour and `429` shape are unchanged. `POST /oauth/revoke` is throttled like `/oauth/token` (600 a minute per address, bucket `oauth-revoke`). `rotating_emails_from_one_address_hit_the_ip_limit`, `the_per_identity_login_limit_still_answers_its_own_way`, `oauth_revoke_is_throttled_like_the_token_endpoint`
- `Cache-Control: no-store` (PHP sends none) on the OAuth consent page, on the authorize redirects (the code is in their URL) and on the three two-factor JSON answers that carry secrets (QR code, setup key, recovery codes). The token endpoint already sent it. `consent_page_and_authorize_redirects_are_not_cacheable`, `two_factor_secrets_are_not_cacheable`
- Scaffold leftovers removed: PHP has no `GET /api/version`, no `/api` group, no `example-channel` and no scheduled `inspire`, so none exists here (`POST /broadcasting/auth` stays: the framework registers it with the channel table).
- Explicit `workspace_id` on create: PHP's `BelongsToWorkspace` keeps a `workspace_id` the caller sets; `CurrentWorkspace::create` overwrites it with its own (the leak exception in the global constraints). `src/core/workspace.rs`
- Cross-workspace references on create: PHP's web controllers accept any existing user as `assignee_user_id`/`lead_user_id` (`exists:users,id`) and any parent id a controller happens to resolve; `CurrentWorkspace::create` refuses (`403`, `WorkspaceViolation`) parents outside the workspace or soft-deleted, and users who are not members (assignee, lead and creators), as PHP's MCP tools already do for assignee and lead. `src/core/workspace.rs`
- OAuth (Task 9), all in `src/oauth/`, `src/http/guards.rs`, `src/routes/mcp.rs` unless noted:
  - Tokens are opaque 32-byte random values stored as SHA-256; Passport issued RS256 JWT access tokens and encrypted refresh tokens. **No PHP-issued token or client works here: at cutover every MCP client registers and authorizes again.**
  - Lifetimes: access token 1 hour and refresh token 30 days, per the brief; PHP set neither, so Passport's defaults applied (1 year each). The authorization code lives 10 minutes in both. Each rotation issues a refresh token with a fresh 30 days, so a family lives as long as the client keeps using it (no absolute cap).
  - Registration rejects `http://` redirect URIs outside `localhost`, `127.0.0.1` and `[::1]`, any URI with a fragment (RFC 9700), and more than 10 redirect URIs (registration is unauthenticated; PHP has no cap). An empty list is `invalid_redirect_uri`, as in PHP (`required|array|min:1` on `redirect_uris`). It reads a JSON body only (PHP's `$request->all()` also took a form) and is limited to 10 per minute per IP (laravel/mcp has no limit).
  - `/oauth/token` and `/oauth/revoke` accept only `application/x-www-form-urlencoded` bodies (RFC 6749 section 3.2; the media type is compared case-insensitively); Passport (PSR-7) also parsed JSON bodies.
  - The pending consent expires after 10 minutes (then the approval is refused with the 400 page and the client must start again); Passport kept `authRequest` in the session without a lifetime of its own. The consent page is sent with `X-Frame-Options: DENY` and `Content-Security-Policy: frame-ancestors 'none'` instead of the global `SAMEORIGIN`.
  - The guard also rejects tokens of a revoked client (`oauth_clients.revoked_at`; nothing sets it until Phase 6).
  - Expired codes and tokens are never deleted yet; a scheduled prune belongs to a later phase (Passport offers `passport:purge`, which PHP never scheduled either).
  - `/oauth/authorize` requires `redirect_uri` (league/oauth2-server lets a client with one registered URI omit it) and an explicit `code_challenge_method=S256`. It ignores `prompt` (Passport honours `none`, `login` and `consent`), and always shows the consent page: Passport approves silently when the user already holds a live token for the same client and scopes.
  - **Authorization-request errors are shown, not redirected.** Passport (league) redirects a malformed authorization request (missing or invalid `code_challenge`, `response_type` other than `code`, unknown scope) back to the client's `redirect_uri` with `error=…`. Here every failure in `GET /oauth/authorize` renders the 400 `Error` page instead, naming the client, the OAuth error and the scheme + host it would have returned to, with no link onwards. Every client is self-registered and unverified, so an error redirect would make this origin an open redirector for phishing (RFC 9700 section 4.11): register `https://evil.example/landing`, send a victim a deliberately malformed AIMS authorize link, and they land on the attacker's site without seeing a page. Only Deny (`access_denied`) and Approve redirect, after the user has seen the consent page. Cost: clients lose machine-readable error reporting for malformed authorization requests (the user sees the error and retries from the application). `authorize_never_redirects_before_consent`
  - The consent page is the Inertia page `resources/js/pages/oauth/Authorize.vue`, not laravel/mcp's Blade view `mcp::authorize`; Deny is `POST /oauth/authorize` with `decision=deny` instead of `DELETE /oauth/authorize`. Like Passport, the pending request lives in the session behind a one-time `auth_token`.
  - Reusing an authorization code revokes the tokens issued from it, and presenting a rotated (or revoked) refresh token revokes its whole family; league only refuses the second use.
  - Additions with no PHP counterpart: `POST /oauth/revoke` (RFC 7009), the keys `revocation_endpoint` and `authorization_response_iss_parameter_supported` in the authorization server metadata, `iss` on every authorization response (RFC 9207), and `WWW-Authenticate: Bearer resource_metadata="<app>/.well-known/oauth-protected-resource/mcp"` (the path-inserted document, whose `resource` is `<app>/mcp`, the URL the client called; plus `error="invalid_token"` when a token was sent) on the `/mcp` `401`, which the MCP authorization spec requires and PHP never sent. A `POST /mcp` without a JSON `Accept` header also gets that `401`: PHP's `auth:api`, like the framework's guard, would redirect such a guest to `/login` (`mcp_challenge` sets `Accept: application/json` before the guard runs).
  - User-Agent and IP are columns of `oauth_access_tokens`, one pair per token, instead of PHP's `oauth_client_metadata` row per user and client; the platform/browser labels that table also held belong to the Settings → Developer screens (Phase 6).
  - After login, the intended URL is honoured only when it is a path on this origin (`Redirect::intended` would follow any stored URL). `src/http/handlers/auth.rs`
- MCP tools (Task 10):
  - **Side effects not ported (Phase 5):**
    - `App\Modules\Issues\Observers\IssueObserver::created` sends `IssueAssignedNotification` to an assignee other than the actor; `issues-create` sends nothing.
    - `App\Modules\Issues\Observers\IssueActivityTelegramObserver::created` queues the activity on `App\Support\Telegram\TelegramBatcher` for the workspace's Telegram chat; nothing is queued.
  - **One transaction:** `issues-create` writes the counter, issue, labels, `created` activity and plan in one transaction. PHP commits the counter and the issue together, then writes labels, activity and plan separately. A failure therefore leaves nothing here, where PHP could leave an issue without its plan. `issues_create_is_atomic`
  - **Numbering:** PHP refreshes the team without a lock, so two concurrent creates could read the same counter and the second hit the unique index (a `500`). `ws.increment` locks the team row until commit. `concurrent_issue_creates_get_distinct_numbers`
  - **A `WorkspaceViolation` during a write** (reachable only in a race, since every reference is first resolved through the door) is answered with the generic JSON-RPC failure `-32603`, as PHP answers any exception. It reveals nothing about the other workspace. `src/mcp/tool_error.rs`
  - **Workspace ordering:** the explicit slug is looked up in MySQL, as in PHP (`for_member_by_slug`). The "Available: …" list and `current`'s `available_workspaces` come from the caller's memberships, sorted by lower-cased name in Rust instead of MySQL's `utf8mb4_unicode_ci` order (accents and ties can order differently). `src/modules/workspaces/mcp/resolve.rs`
  - **Label order:** `issues-list` lists an issue's labels by label id. PHP's eager load has no `ORDER BY`, so it follows MySQL's plan, which on these indexes is also label id.
  - **Validation:** `src/mcp/validation.rs` ports only the rules the tools use, with Laravel's English messages and `laravel/mcp`'s joining. Floats in `in`/size messages use a simplified PHP float-to-string.
  - **`teams-create` key collision after normalising** (Task 1.7b, same as the deviation on `POST /teams`): PHP checks the key upper-cased and stripped but not cut to 8 characters, so `designsys2` when `DESIGNSY` exists passes its check and the insert hits the unique index (JSON-RPC `-32603`). The same goes for a key with nothing usable (`!!!` → `TEAM`) when `TEAM` exists. Here the check uses the key as it will be stored, and both answer the tool's own error with the stored key: `Team key 'DESIGNSY' already exists in this workspace.` and `Team key 'TEAM' ...` (fixtures `teams_create_duplicate_after_truncation` and `teams_create_key_without_letters`, both PHP `-32603`, compared to these texts through `DEVIATIONS` in `tests/mcp_tools.rs`).
- Error pages: PHP renders HTTP errors (404, 429, …) with Laravel's Blade/HTML error views; the framework renders them for web routes as the Inertia component named by `HandleInertiaRequests::error_page` (`Error`), with an `error` prop `{status, message}` plus the shared props. `resources/js/pages/Error.vue` is new, framework-required glue (the PHP frontend never needed it): status, message and a link home, with no app shell (a two-argument render-function `layout`, because Inertia 3 falls back to the default `AppLayout` for `layout: null`). Same statuses as PHP, different bodies. `resources/js/pages/Error.vue`

## Teams (Task 1.6)

`src/modules/teams/{provisioner.rs,handlers/,routes.rs}`; replayed against PHP in `tests/teams.rs` from `teams-write.json`, `teams-json.json` and `inertia-teams-*.json` / `inertia-workspace-teams*.json`.

- **Creating a team from other code** (workspace creation, the future `teams-create` tool): `teams::create_team(ws: &CurrentWorkspace, input: NewTeam) -> laravel::Result<Team>` with `NewTeam { name: String, key: Option<String>, color: Option<String>, icon: Option<String> }`. In one transaction (joining the caller's) it creates the team through the door and PHP's six default workflow states (`DEFAULT_STATES`: Triage/triage `#94a3b8`, Backlog/backlog `#64748b`, Todo/unstarted `#475569`, In Progress/started `#facc15`, Done/completed `#10b981`, Canceled/canceled `#ef4444`; `position` is the index), so a failure while provisioning leaves no team. No key (or an empty one) is generated from the name and made unique (`ENG`, `ENG2`, ..., PHP's `generateKey`/`uniqueKey`, including `"0"` becoming `TEAM`); an explicit key is normalised (upper case, letters and digits, 8 at most, `TEAM` if nothing is left) and not checked: a duplicate hits the unique index and fails (PHP: a 500). The caller authorises (PHP: owner/admin) and, for a friendly error, checks `provisioner::key_exists` first (the form does). `provision(ws, &team)` creates the states alone, `suggest_key(ws, name)` is PHP's `suggestKey`, `create_team_with(ws, input, states)` is the seam the rollback test uses.
- **Authorization, route by route** (PHP: `app/Modules/Teams/routes.php` puts every route behind `web, auth, verified` only; no policy or gate exists in the PHP app, and the controllers check the role by hand):

  | Route | PHP | This port |
  | --- | --- | --- |
  | `POST /teams` | owner/admin, `TeamWriteController.php:36` | same |
  | `PATCH /teams/{key}` | **any member, no check** (`TeamWriteController.php:59-96`) | same |
  | `GET /teams/{key}/settings` | any member (`TeamSettingsController.php`) | same |
  | `GET /teams/{key}/members` | any member (`TeamMemberListController.php`) | same |
  | `POST /teams/{key}/members` | owner/admin, `TeamMemberWriteController.php:73` | same |
  | `DELETE /teams/{key}/members/{userId}` | owner/admin, same line | same |
  | `GET /workspace/teams` | any member (page, or JSON) | same |

  `the_write_routes_by_role_follow_php` runs owner, admin, member and guest through every write route.
- `{key}` resolves inside the current workspace only (`team_by_key`): a key of another workspace answers `404 Team not found.`, like an unknown one (`leak_team_routes_answer_a_key_of_another_workspace_like_a_missing_one`). The route constraint `[A-Za-z0-9]+` is a handler check (`404`); the URL key is upper-cased.
- `team_members.role` is payload, which `attach` cannot set: a member is added with `ws.create(NewMember)` after PHP's `firstOrCreate` existence check (the door checks the team and that the user is a workspace member), and removed with `ws.pivot(..).detach`. If a concurrent request adds the same pair between the check and the insert, the unique-key failure is read as "already a member". That branch is not exercised by a test (the harness uses one connection).

### PHP quirks carried over (Task 1.6)

- **`PATCH /teams/{key}` has no role check**: any member of the workspace, a `guest` included, can rename a team, change its colour, icon and description, and **repoint `github_repo_full_name`** (the repository the GitHub integration maps the team to). The settings and members pages and `workspace/teams` are open to every member too. Kept as PHP; the owner may want an owner/admin gate.
- `color` is stored as typed on create (`abc`, no `#`) but gets a `#` on `PATCH`.
- Removing a team member has no guard: the last member (or lead), or yourself, can be removed. Removing a user who is not on the team does nothing.
- The members page lists rows in `user_id` order (PHP has no `ORDER BY`; MySQL reads the unique `(team_id, user_id)` index).
- `workspace/teams` counts a team's issues without soft-deleted ones (PHP's `withCount('issues')` carries `Issue`'s global scopes); archived issues count.

## PHP quirks carried over

Behaviour kept for parity that the owner may want to change:

- **Labels: guests can write them.** `LabelWriteController` checks no role, so any member, `guest` included, creates, edits and deletes team labels (`a_guest_member_can_write_labels_as_in_php`).

- **`POST /forgot-password` reveals whether an account exists.** Fortify answers an unknown address with a validation error on `email`, "We can't find a user with that email address." (Laravel's `passwords.user`), and a known one with the flashed status "We have emailed your password reset link."; `auth/ForgotPassword.vue` shows either. A second request within 60 seconds for a known address gets "Please wait before retrying." on `email`, which also reveals the account. `POST /reset-password` with an unknown address answers the same `passwords.user` error. Ported as is (`unknown_email_gets_the_php_validation_error`). The framework's own broker answers both cases identically; switching is a one-line change in `password_reset_link::store` plus the Vue copy staying as it is.
- **No route throttle on `/forgot-password` and `/reset-password`.** PHP limits only resends per account (one link a minute) and keeps a 200 ms minimum duration per broker call (`Timebox`); both are ported. Guessing tokens is bounded by bcrypt and the 64-hex-character token, not by a rate limit.
- **OAuth/MCP contract quirks of PHP (laravel/mcp + Passport), kept because Claude clients work against them today** (checked end to end in Task 11):
  - Dynamic client registration (`POST /oauth/register`) answers `200`; RFC 7591 says `201`. The response does not echo `client_name`.
  - The authorization server metadata has no `token_endpoint_auth_methods_supported`.
  - The token response carries `scope` `mcp` (the fixture token), while the metadata advertises `mcp:use`.
  - A `redirect_uri` that does not match the client, or an unknown client, answers a generic Bad Request page (here the `Error`/oauth error page with status 400, never a redirect).
  - A strict client may notice these; changing one is a contract change, so decide it with the cutover and a real client.

## Mail (Task 1.1)

- **Transports:** the framework's `Mail::from_env` (`laravel-rust-core` 0.3.0 `config/mail.rs`) already defines `log` (the default, `MAIL_MAILER=log`), `resend` (key from `RESEND_API_KEY`), `ses` and `failover`, and reads `MAIL_FROM_ADDRESS`/`MAIL_FROM_NAME` (name defaults to `APP_NAME`). Nothing in `src/config` was needed: `MAIL_MAILER=resend` plus `RESEND_API_KEY` selects Resend.
- **Verified by running:** the `log` mailer (the browser check of Task 1.1 read the reset link from the server log) and `mail::fake()` (every test in `tests/password_reset.rs` and `tests/email_verification.rs`). **Resend is configured but was not exercised**: no key was used and no mail left this machine.
- **Sync, as PHP:** Laravel's `ResetPassword` and `VerifyEmail` notifications are not `ShouldQueue`, so PHP sends them during the request. The handlers call `mail::to(..).send(..)`, not `queue`; a slow provider slows the request in both apps.
- **Recipient:** PHP's notifications address the bare email (`routeNotificationForMail`), so `to` has no name; the handlers pass `user.email`, not `&User`.
- **Content:** `src/mail.rs` writes the text body byte for byte as Laravel's markdown mail renders it (greeting, lines, `Action: url`, salutation, the "having trouble clicking" fine print, `© {year} {APP_NAME}`), and `resources/views/mail/notification.html` gives the HTML body the same visible text and links on the framework's layout. English, as PHP (`APP_LOCALE=en`, no `lang/` overrides, no `toMailUsing`). The Spanish `emails.notification` view is for the app's own module notifications (Phase 5), not for these.
- **The log mailer writes the whole mail, reset token included, to the log at `info`/`debug`.** So does PHP's `log` mailer. Use it only in development.

## Invitations, join requests, discovery and user search (Task 1.5)

`src/modules/workspaces/{handlers/,mails.rs,routes.rs}`; replayed against PHP in `tests/workspace_invitations.rs` (`invitations-calls.json`, `inertia-accept-invitation*.json`, `mail-workspace-*.json`; section 10b of `tools/reference/dump-contract.php`), with the checks PHP does not have in `tests/invitations_behaviour.rs` and the leak tests in `tests/leaks.rs`. All data access is the door's named functions (rule 18); the handlers hold validation, mail and the HTTP answers.

- **The only HTTP account creation:** `POST /invite/{token}` for an address that has no account makes it inside the same transaction that takes the invitation: name and password from the form (name required, at most 255; the app's default `password` rule, confirmed), the email is the invitation's (a posted `email` is never read), `email_verified_at` now (the link proved the mailbox), then `accept_invitation(Token)`. A failure of either rolls both back; a unique-key refusal (the account appeared between the check and the insert, or an address the collation equates with an existing one, such as `jose@` next to `josé@`) answers "Inicia sesión con ..." and creates nothing. The session is then established by `auth::sign_in` (a new account has no two-factor), and the session's workspace is the invitation's. For an address that has an account the page never reads a name or password: only the signed-in invited user takes the invitation, anyone else is sent to `/login` with PHP's message (`NotAddressedToYou` and "not signed in" are the same answer). `an_existing_account_cannot_be_hijacked_through_the_guest_branch`
- **Mails are queued**, as PHP's notifications (`ShouldQueue`): `mail::to(..).queue(..)`, so a queue worker must run in production (the framework encrypts the rendered mail in the job). Subject, recipients, visible text and links equal PHP's (`the_mails_match_the_php_fixtures`); the HTML is `resources/views/mail/workspace.html`, a port of PHP's `emails.notification` layout, with no plain-text part (PHP sends none). The URLs are built from `APP_URL` (`app_link` in `mails.rs`), never the request's host (`the_invitation_link_is_built_from_app_url_whatever_the_host`), and printed with `safe` after escaping `& < > " '` because the template engine would also escape their slashes. The invitation mail's `Caduca` row is `expires_at` in UTC, `d/m/Y H:i`.
- **Limiters.** `invite/{token}` GET and POST are `Throttle::per_minute(10)` (PHP `throttle:10,1`; unnamed, so one counter for both, per address for a guest; token bucket, not PHP's fixed window). The POST also takes the per-address `guest-ip` bucket of the other costly guest POSTs, because it can create an account (a hash) and probe tokens. The two PHP routes had no other limit.
- **No workspace needed:** `invitations/pending`, accepting or declining by id, `workspaces/search` and `workspaces/{slug}/join` take no `CurrentWorkspace`, so a user with no membership reaches them (`a_user_without_a_workspace_reaches_the_inbox_discovery_and_join`; the inbox is polled on every page). PHP's `RequireWorkspace` allow-list covers the prefixes `invite`, `invitations` and `workspaces` and so these routes; `workspace/requests`, `workspace/users/search` and `workspace/invitations` are not in it, so PHP sends a workspace-less browser to `/onboarding` from them (a JSON request passes and gets `{"data": []}` or a 404 "No active workspace."). Here the lists answer `{"data": []}` and the invitation POST `404` "No active workspace." for any request; the redirect belongs to the onboarding gate (Task 1.4), which is not in this branch.
- **Deviations from PHP** (besides the door's, listed under "Deliberate deviations from the PHP app"):
  - `GET /invite/{token}` sends `Referrer-Policy: same-origin` (the token is in its path), as the reset page does.
  - The framework's `email` rule refuses an address over 254 characters (RFC 5321), where PHP's accepts it and then fails `max:255`; the PHP message is among the errors, with "must be a valid email address" before it (`invite_email_too_long`).
  - Deciding a join request looks it up in the current workspace only (door deviation); the inbox and accepting by id want a verified email (door deviation). The replay overrides these four cases explicitly (`DEVIATIONS`), and `inbox_of_an_unverified_user_in_php` expects `[]`.
- **PHP quirks carried over:**
  - A signed-in user who opens the accept form for an address with no account is signed in as the new account (PHP's `Auth::login` replaces the identity); the accept page does not check who is signed in unless the account exists.
  - For an existing account, the "sign in first" answer redirects to `/login`, which a signed-in user is bounced away from by `RedirectIfAuthenticated`: the wrong signed-in user lands on the dashboard with no message.
  - Accepting by id does not switch the session's workspace (PHP only goes back); the token page and joining do.
  - Joining a private workspace is a `403` and an unknown slug a `404`, which tells that a private slug exists; `workspace/users/search` lists every user of the instance to any owner or admin; discovery lists every `open`/`request` workspace.
  - An owner or admin may invite an address that is already a member, and an admin may invite admins.
  - `workspace/requests` answers `[]` to a plain member instead of refusing.
  - Joining a `request` workspace again, as often as the user likes, resets the request to `pending` and mails every owner and admin each time; there is no throttle on `workspaces/{slug}/join` (PHP has none).
  - An invitation to `jose@x` while an account `josé@x` exists can never be completed: the database's collation treats the two as one address, so the account cannot be created, and `josé@x` is another address for the invitation check. The link answers "sign in first" for everyone. A safe dead end (nothing is granted).
  - The wrong signed-in user who follows the "sign in first" redirect is bounced from `/login` to the dashboard by `RedirectIfAuthenticated`, with the message lost (listed above; same as PHP).
- **Test harness notes:** every replayed case comes from its own client address (the dump flushed the limiter's cache between cases; the 10/min counter would otherwise stop a guest after ten); the Rust cast is built in `World::new` exactly as section 10b builds it, and each case compares status, location and flashed errors (redirects), the normalised JSON, the session's workspace, who is signed in, the mails queued (recipients and subject) and the rows the request changed.

## Password confirmation and two-factor (Task 1.2)

Verified while building it (tests in `tests/two_factor.rs`, `tests/password_confirmation.rs`):

- **Encrypter:** `laravel::crypt::{encrypt_string, decrypt_string}` (AES-256-CBC + MAC, `APP_KEY`, previous keys on decrypt). `Encrypted<T>` model fields were not used: loading a row whose value no key decrypts fails the whole query, so one copied PHP value would break every `User` load (the session guard included) instead of failing only the two-factor sign-in. The columns stay `Option<String>` and are decrypted where needed (`two_factor::secret`, `two_factor::recovery_codes`).
- **Cache:** `cache::add` is atomic ("stores only if the key does not exist") and is what makes the replay claim race-free. Tests use `CACHE_STORE=memory`.
- **TOTP primitives:** no framework support; `hmac` 0.13 + `sha1` 0.11 (both already in `Cargo.lock` through the framework, added as direct dependencies), base32 by hand (RFC 4648 alphabet, google2fa's 16-character secrets drawn uniformly with `getrandom`). RFC 6238 appendix B vectors pass (`codes_match_the_rfc_6238_vectors`). The one new package is `qrcode` 0.15 with `default-features = false, features = ["std", "svg"]` (no transitive dependency).
- **The step uses `laravel::now()`**, so `app.travel_to(..)` moves the TOTP clock in tests (`totp_code_outside_the_window_is_refused`).
- **Error bags:** `InvalidInput::new().with(..).for_form("confirmTwoFactorAuthentication")` flashes the errors under that name; Inertia's `errors` prop is then `{confirmTwoFactorAuthentication: {code}}`, which is what `TwoFactorSetupModal.vue`'s `error-bag` reads (`confirmation_errors_reach_the_page_in_their_error_bag`). JSON requests get the plain `{message, errors}` 422.
- **`Request::expects_json`** excludes Inertia visits (`X-Inertia`), which matches PHP's `expectsJson` for Inertia's `Accept: text/html`: Inertia form posts get the redirect, `useHttp` calls (`Accept: application/json`) get JSON.
- **Middleware with configuration:** a `#[middleware]` may take `Section<T>` before `request`. Naming the module after the function (`require_password::require_password`) does not compile (`E0255`): the macro defines a type of the same name, so the module is `password_confirmation`.
- **Test client:** `acting_as(&user)` signs in exactly the value passed, without reloading it, so a test must re-read the user after an endpoint changes it. `assert_session_has("a.b", ..)` reads dotted keys.
- **Logs in tests:** only `Application::run` installs the framework's logger, so a test binary may install its own process-wide `tracing` subscriber; `secrets_never_reach_inertia_props_or_logs` does that to capture every span and event field. A thread-local `set_default` captured nothing (requests run on other threads). Verified that the test fails when `verify` logs the secret.

## Workspaces (Task 1.4)

- **Gate.** `require_workspace` (`src/http/middleware/onboarding_gate.rs`) is appended right after `resolve_workspace`, as PHP's web group orders `ResolveWorkspace`, `RequireWorkspace`, `HandleInertiaRequests`. It cannot read `resolve_workspace`'s private resolution, so it takes `Result<CurrentWorkspace, laravel::Error>` like `share_workspace` and treats a `403` as "no workspace" (a guest, or a route that skips the resolver, gives a different error and passes). PHP's route-name allow-list becomes handler identity (`request.route_is(workspaces::onboarding)`, `store`, `switch`, `dashboard::show`) and its prefixes become `request.resembles(prefix)` plus `prefix/*`. The framework's fallback route runs the web middleware (PHP's unmatched URL is a 404 before any middleware), so the gate lets it through by its URI `{fallback}`. `request.expects_json()` is PHP's `expectsJson`.
- **A session pointing at a workspace the user left** is a `403` in PHP and here (same code path), so there is nothing to record against the Phase 0 behaviour. PHP does not fall back to another membership in that case; it only falls through when the stored id names no workspace at all.
- **Deliberate deviation: a null or empty `team_name`/`team_key` is "not sent".** PHP validates `'team_name' => 'sometimes|string|max:80'` (`WorkspaceWriteController.php:38`), so the onboarding form's own payload (`team_name: ''`, `team_key: ''`, which the middleware turns into `null`) is a 422 "The team name field must be a string." and no workspace can be created unless a team name is typed (fixture cases `store_ui_payload_empty_optionals` and `store_null_team_name`). Here both fields are `Sometimes<Option<String>>`: null or blank behaves as absent, so PHP's own defaults apply (team name = workspace name, generated key). The two cases stay in `workspaces-http.json` and are skipped in the replay (`every_workspace_case_of_the_php_dump_answers_alike`); `the_onboarding_forms_own_payload_creates_a_workspace` covers the new behaviour.
- **Slug of another tenant.** PHP answers `PATCH /workspace/{slug}` and `POST /workspace/switch` with `404` for an unknown slug and `403` for a workspace the user is not in, which tells any user that a slug exists (including a `private` workspace). Here both are `404` (`for_member_by_slug` cannot tell them apart, and the door has no existence check). The PHP tests that expect `403` for a foreign slug are ported as `404`.
- **Edit order.** The `EditWorkspace` input implements `ValidatesRequest::authorize`, which runs before validation: unknown or foreign slug `404`, member who is not owner/admin `403`, then the rules (PHP: a plain member with an invalid body also gets `403`). The handler opens the door again for the write (one extra query).
- **`settings` merge.** `update_workspace_with` gets the locked row; `name` and the keys `color`, `telegram.enabled`, `telegram.chat_id` are merged into a copy of `locked.settings` and nothing else is read from the input. Emptying `settings` stores `[]`, as PHP does. MySQL's JSON column reorders object keys, so stored order differs from insertion order in both apps.
- **Owned-workspace limit.** PHP counts `workspaces.owner_user_id = user`; the tenant root can only be read through the door, so the count is the user's memberships whose workspace has `owner_user_id` equal to the user. The two differ only for a workspace whose owner has no membership row, which nothing in PHP creates.
- **PHP quirks carried over.** `join_policy: null` is "The selected join policy is invalid."; `telegram_enabled` accepts `true`, `false`, `1`, `0`, `"1"`, `"0"` (a custom `PhpBoolean` rule, the framework's `bool` also takes `"yes"`); a number or array where PHP wants a string is "The <field> field must be a string." (fixture cases `store_name_number`, `store_team_name_array`, `update_chat_id_array`, `update_color_number`, ...). The onboarding form's empty `team_name` is not a carried quirk: see the deviation below.
- **Creation provisions a team, as PHP.** `create_with_first_team` (`src/modules/workspaces/handlers.rs`) runs `CurrentWorkspace::create_workspace` and `teams::provisioner::create_team_with` in one `db::transaction`, so a failure creating the team (or its states) leaves no workspace and no membership (`a_failure_creating_the_team_leaves_no_workspace_and_no_membership`). The team name defaults to the workspace name, a null or empty key is generated, and an explicit key is normalised, never rejected: PHP's `TeamProvisioner::normalizeKey` turns `c-o re!` into `CORE` and `!!!` into `TEAM`, and a key cannot be taken in a brand-new workspace, so there is no key validation error on this route.

## PHP password hashes (pregunta 1): yes, `$2y$` verifies

Answer: **the framework's hasher verifies PHP `$2y$` bcrypt hashes as they are.** No plug-in or extra crate is needed.

- Source (`laravel-rust-core-0.3.0/src/hash/mod.rs`): `hash::check` accepts any hash starting with `$2y$`, `$2b$` or `$2a$` and calls `bcrypt::verify` (crate `bcrypt` 0.19.3), and `hash::make` itself emits `$2y$`. The crate's own tests use a hash from PHP 8.2's `password_hash`.
- Run here: `php_bcrypt_hash_authenticates` (tests/auth.rs) stores the `$2y$12$` hash from `tests/fixtures/php/password-hash.json` (made by the PHP app's `Hash::make`) and logs in with `password` through `POST /login`: redirect to `/dashboard`, authenticated as that user. Browser check: same hash inserted for a throwaway user in `open_aims_rust`, login through the real page worked.
- **Rehash:** `Auth::attempt` and `Auth::validate` (`laravel-rust-http-0.3.0/src/auth/guard.rs`) store a new hash whenever `hash::needs_rehash` is true, which is the case for any hash whose cost differs from `BCRYPT_ROUNDS` (tests run with 4, PHP's hashes are 12; any `$2a$`/`$2b$` hash too). Phase 0 must not rewrite hashes, so the login handler does what `validate` does without the rehash: `User::first_where(email)`, `hash::check`, then `auth.login(&user)`. A missing account spends one `hash::make` so it fails as slowly as a wrong password. Verified: swapping in `auth.attempt` makes the test fail with the stored hash rewritten to `$2y$04$...`.

## Timestamps and the MySQL session time zone (Task 5)

- **PHP:** the app's timezone is UTC (`config/app.php`), and `config/database.php` sets no MySQL `timezone`, so its connections run under the server default (`@@session.time_zone` = `SYSTEM`; checked read-only with `php artisan tinker`; this machine is Windows "Romance Standard Time", UTC+1/UTC+2). Laravel sends UTC wall-clock text, and MySQL reads it as local time. **The instants stored in PHP's `timestamp` columns are therefore shifted by the server's UTC offset.** PHP reads them back the same way, so the app itself never notices.
- **Rust:** the MySQL driver runs `SET time_zone = '+00:00'` on every connection (`laravel-rust-database-0.3.0/src/db/driver/mysql.rs:69`) and binds a `Timestamp` as UTC text. `src/config/database.rs` relies on that framework default and does not set it again. **Instants are stored as true UTC.** `timestamps_round_trip_in_utc` proves the session zone it runs under is `+00:00`, and that `UNIX_TIMESTAMP(col)` equals the Unix time of the instant written through the model.
- **The conversion happens once, in `tools/copy-data.sh`:** it runs `mysqldump --skip-tz-utc`, which renders each `timestamp` in the dump session's zone. That is the server default, the same zone the PHP app's connections use, so the dump holds the UTC text PHP wrote. It then imports under `SET time_zone = '+00:00'`. The dump carries no `TIME_ZONE` statement of its own (checked). `datetime` columns are copied unchanged. Proved on scratch databases: a row inserted as `'2026-01-15 09:01:00'` under `SYSTEM` had a source `UNIX_TIMESTAMP` 3600 s off (7200 s for a July date) and a target `UNIX_TIMESTAMP` equal to the UTC text's Unix time.
- Cross-check on the real copy: for one issue, the PHP app's `toArray()['created_at']` and the Rust connection's reading of the copied row give the same `…Z` string.
- **For the cutover phase: the production copy must use the same `--skip-tz-utc` + `+00:00` import, run against a source server whose session zone equals the one the PHP app runs under.**
- PHP's own storage cannot represent a UTC time that falls in the server's spring-forward gap (MySQL shifts it on write), and it is ambiguous in the fall-back hour. Rows written by PHP in those windows carry that error into the copy.

## CSRF with the copied Inertia frontend (Task 5)

- `PreventRequestForgery` is in the `web` group (`laravel-rust-http-0.3.0/src/session/forgery.rs`). A non-`GET` request passes when `Sec-Fetch-Site: same-origin`; otherwise it must carry the session token as `_token`, `X-CSRF-TOKEN`, or `X-XSRF-TOKEN` (the encrypted `XSRF-TOKEN` cookie value, decrypted by the middleware). Failure: `403` with `X-CSRF-Error: token-mismatch`.
- The middleware sets the non-HttpOnly, encrypted `XSRF-TOKEN` cookie on every web response, which is the same contract as PHP's `VerifyCsrfToken`. Inertia's client echoes it in `X-XSRF-TOKEN`, so the copied Vue code needs no change.
- Verified against `laravel dev`: with curl (no `Sec-Fetch-Site`), `POST /login` without a token gave `403 token-mismatch`, and with `X-XSRF-TOKEN` taken from the `GET /login` cookie it gave `302`. In Chromium (Playwright) the real form logged in, and `POST /logout` with `X-XSRF-TOKEN` from `document.cookie` logged out.
- The test client marks its requests `Sec-Fetch-Site: same-origin` (`laravel-rust-0.3.0/src/testing/request.rs`), so feature tests never send tokens.
- `auth.login` regenerates the session ID and `auth.logout` clears the session and regenerates the CSRF token, matching Fortify's `PrepareAuthenticatedSession` and `destroy`.

## OAuth server: crate vs own implementation (pregunta 4)

Answer: **own narrow implementation** (`src/oauth/`, about 970 lines including its unit tests; `tests/oauth.rs` adds 1000). No OAuth server crate was added; the primitives come from crates the framework already compiles (`sha2` 0.11, `subtle` 2.6, `base64` 0.23, `getrandom` 0.4, `hex`, `url`, `serde_urlencoded`), so `Cargo.lock` gained no package.

Criteria: maintained in 2026; PKCE-required public clients, dynamic registration and refresh rotation; our tables with hashed tokens; our consent page; usable from a handler without owning the router. Evidence from crates.io on 2026-12-10 (`cargo search`, the crates.io API, and for `oauth-as` its published source):

| Crate | Version, last release | Fits | Does not fit |
| --- | --- | --- | --- |
| `oxide-auth` (+ `oxide-auth-axum`) | 0.6.1, 2024-06-02 (axum adapter 0.6.0, 2025-01-09) | Pluggable registrar/authorizer/issuer, PKCE | No release of the core in 2025-2026; no dynamic registration; no refresh reuse detection; the axum adapter wants its own extractors and endpoint types |
| `oauth-as` | 1.2.0, 2026-12-01 (first release 2026-08-08, one maintainer) | Everything on the list: S256-only PKCE, exact redirect matching, rotation with family revocation, RFC 7591, RFC 7009, RFC 9207, host-owned storage and consent | 39 k lines of source; its `Storage` trait has some 25 methods with compare-and-swap contracts (device grants, PAR, consents, replay ids, revocation barriers) that we would implement for MySQL ourselves, and that is where single-use and race safety live; it emits RFC wire shapes, while the contract here is laravel/mcp's (`200` and its exact key set on registration, `invalid_redirect_uri`, the metadata keys), so its output would be rewritten anyway |
| `oauth-provider` (+ `-axum`) | 0.1.4, 2026-12-03 (first release 2026-12-01) | Built for MCP: PKCE, DCR, rotation, reuse revokes the connection, WWW-Authenticate | Two weeks old, 0.1; storage only for PostgreSQL and SQLite; its axum crate mounts its own routes |
| `oauth21-server` | 0.1.2, 2022-01-19 | | Abandoned |
| `axum-oauth`, `rustbasic-passport` | 0.2.0 (2026-11-15), 0.1.1 (2026-08-11) | | Tens of downloads, no track record |

`oauth-as` meets every functional criterion, but it does not reduce the security-critical code we own: the atomic consumption of codes and refresh tokens would still be ours, inside a storage adapter bound to a much larger contract, plus an adapter to reshape its responses. The hand-written server is small enough to review whole: each single-use step is one conditional `UPDATE … WHERE used_at IS NULL` (or `revoked_at IS NULL`) whose affected-row count decides, inside a transaction. Revisit if the scope grows (device flow, DPoP, JWT access tokens).

## OAuth endpoints (Task 9)

- **CSRF exemption:** `/oauth/register`, `/oauth/token`, `/oauth/revoke` and the two `.well-known` documents are registered in `src/routes/mcp.rs`, which `src/app.rs` mounts with `routing.routes(...)`: no `web` group, so no session, cookies or `PreventRequestForgery` (the framework's documented home for session-less callers is outside the `web` group; `PreventRequestForgery::new().except([...])` would also work but would keep a session no client uses). `/oauth/authorize` (GET and POST) is in the `web` group behind `Authenticate`, with CSRF. `oauth_endpoints_are_csrf_exempt_but_authorize_is_not` sends `Sec-Fetch-Site: cross-site` to prove both sides.
- **Form bodies without a session:** a handler's last argument `request: Request` has its body read already; `request.content()` returns the raw bytes, parsed with `url::form_urlencoded` so a repeated parameter is refused (RFC 6749 section 3.1).
- **`WWW-Authenticate` on the guard's `401`:** `Authenticate::via::<McpTokens>()` answers a guest with its own `401 {"message":"Unauthenticated."}` and offers no hook for headers. A `#[middleware]` (`mcp_challenge`, in `src/http/guards.rs`) listed before it in the same tuple wraps it and adds the header on the way out (tuple middleware run in the order listed, so the first is outermost).
- **Test clock:** `app.travel(11.minutes())` moves `laravel::now()`; every expiry is computed and compared with `laravel::now()` in Rust (never SQL `NOW()`), so `expired_code_is_rejected` and `expired_access_token_gets_401_with_www_authenticate` see it.
- **Intended URL:** `Authenticate` stores `request.full_url()` (absolute, built from the `Host` header) under `url.intended`, and `Redirect::intended` follows whatever is there. The login handler now pulls it itself and keeps only a path on the current origin.
- **No redirect before consent:** `GET /oauth/authorize` never sends the browser to a client. A guest is sent to `/login` and back to the same URL; every validation failure, before or after the client and redirect URI are known, renders the framework's `Error` component with status 400 (`inertia::render("Error", …).with_status(400)`, with an extra `oauth_error` prop `{error, error_description, client, redirect_origin}`); only `POST /oauth/authorize` (Deny or Approve, from the consent page) redirects. The consent page shows the redirect's scheme + host in full (the parser's ASCII form, so an internationalised look-alike host appears as `xn--…`) above the full URI, which may be truncated.
- **External redirects from Inertia:** approving or denying redirects to the client's URI (another origin, or `cursor://…`). `inertia::location` answers an Inertia visit with `409` + `X-Inertia-Location` and a plain request with a redirect.
- **Clickjacking:** the global `SecurityHeaders` middleware sends `X-Frame-Options: SAMEORIGIN` on every response and keeps a value the response already has, so the consent handler sets `X-Frame-Options: DENY` and `Content-Security-Policy: frame-ancestors 'none'` itself (asserted in `denying_consent_redirects_with_access_denied`).
- **Rate limits:** `Throttle::per_minute(10).bucket("oauth-register")` on registration (the brief), per IP. The token endpoint limits each client per address in the handler with `rate_limit::attempt("oauth-token:{client_id}|{ip}", 60 a minute)`, after the client is identified, so one noisy client can't exhaust another's exchanges; the route keeps a coarse `Throttle::per_minute(600)` per IP against floods of unknown clients. The `429` bodies are the framework's `{"message":"Too Many Attempts."}`, not RFC 6749 errors.
- **Path-inserted metadata (RFC 9728 section 3.1 / RFC 8414 section 3):** laravel/mcp also registers `/.well-known/oauth-protected-resource/{path}` (`resource` = `<app>/<path>`) and `/.well-known/oauth-authorization-server/{path}` (the root document), with `path` matching slashes. Ported with `{*path}` wildcard routes. Clients that build the metadata URL from the resource URL found PHP at `/.well-known/oauth-protected-resource/mcp`, so the `/mcp` challenge points there too.
- **Redirect URI matching:** exact string comparison, except that a loopback **IP literal** (`http://127.0.0.1`, `http://[::1]`) may arrive on any port (RFC 8252 section 7.3); `http://localhost` must match exactly, port included. This is what PHP does (league/oauth2-server's `RedirectUriValidator`), and RFC 8252 recommends the IP literals. A presented loopback URI must also be canonical (unchanged by URL parsing), so `/x/../cb`, `0x7f.0.0.1`, backslashes and upper-case schemes never get the port exception; an authority-only URI (`http://127.0.0.1:5000`, which the parser completes with `/`) still counts as canonical.
- **Lock order:** every write path takes the refresh-token row before access-token rows (rotation updates the refresh token, then its access token; `revoke_family` updates refresh tokens, then access tokens), and both grant transactions run under `db::transaction_with_attempts(3, …)`, which retries a deadlock or lock-wait timeout instead of surfacing a `500`.
- **Concurrency tests and the harness:** `refresh_database` pins every query of a test to one connection inside the test's transaction, so two requests joined in one test interleave on that connection but can't hold row locks against each other. `concurrent_code_exchange_issues_at_most_one_live_pair` and `concurrent_refresh_leaves_at_most_one_live_pair` pin the invariants that hold in any interleaving (at most one `200`, no live token left in the family); disabling the reuse revocation makes the first one fail with "2 exchanges of one code succeeded" (checked).
- **Growth and trust limits of the registration flow (known, not fixed):**
  - **Clients are never pruned.** `POST /oauth/register` is unauthenticated, each registration is size-bounded (at most 10 redirect URIs, and the field lengths the validation checks) and rate limited (10 a minute per address), but a registered client is never deleted or expired, so the table only grows. A cleanup command (for example, remove clients with no unrevoked token and no activity for N days) is future work, together with the pruning of expired codes and tokens.
  - **The client name on the consent screen is chosen by the client.** Anyone can register a client called anything. That is why the consent page also shows the redirect origin (`redirect_origin`) next to the name: the origin, not the name, is what identifies where the code is sent.
  - **One pending consent per session.** The pending authorization is one session value (`oauth_authorization`); opening a second `/oauth/authorize` in the same session replaces the first, and the first page's `auth_token` stops working (the approval is refused with the 400 page).
- **Logging:** the framework's request span records method, path and route only (`laravel-rust-0.3.0/src/foundation/kernel.rs`, `request_span`): no query string, header or body, so codes, tokens and verifiers in POST bodies are not logged. Nothing in `src/oauth/` logs.

## Connecting a real MCP client (Claude Code)

Verified end-to-end on 2026-12-10 against the real binary over real HTTP (curl with a cookie jar for the whole protocol, and Chromium via Playwright for login, consent and the pages), on a scratch database. Not verified: Claude Code itself (the owner connects it with the steps below).

### Start the server

1. MySQL up (see "Database setup"), `.env` pointing `DATABASE_URL` at the database with your user and workspace, and a user who is a member of a workspace (`~/.laravel/bin/laravel user:create` asks its questions interactively).
2. Assets built: `npm run build`. `public/build` is gitignored. A stale build breaks the consent page: after login the browser logged `Page not found: oauth/Authorize` and stayed on `/login`, because the old bundle predated `resources/js/pages/oauth/Authorize.vue`. Rebuild after pulling.
3. Start on the exact origin the client will use:

   ```sh
   export PATH="$HOME/.cargo/bin:$PATH"
   APP_URL=http://127.0.0.1:8000 ~/.laravel/bin/laravel serve --host 127.0.0.1 --port 8000
   ```

   **`APP_URL` must equal the origin in the `claude mcp add` URL.** Every URL in the metadata documents and in the `WWW-Authenticate` challenge is built from `APP_URL`, not from the `Host` header (checked: a request with `Host: localhost:8011` still got `127.0.0.1:8011` URLs). `.env.example` has `http://localhost:8000`; with that value and a `127.0.0.1` client URL the client would be sent to a different origin than the one it configured. Do not use `laravel dev` for this: it also starts Vite and can leave a `public/hot` file, which makes the app load assets from the dev server. (The check used `target/debug/open-aims-rust.exe serve --host 127.0.0.1 --port 8011`, which is what `laravel serve` runs.)

### Connect

```sh
claude mcp add --transport http aims-rust http://127.0.0.1:8000/mcp
```

Then, in Claude Code, run `/mcp`, pick `aims-rust` and choose Authenticate. A browser tab opens:

1. If you are not logged in you land on `/login` (the AIMS sign-in page). Log in; you come back to the authorization URL by itself.
2. The consent page "Authorize application" shows the client name ("Claude Code"), where it will send you back to (`http://localhost:<port>` or `http://127.0.0.1:<port>` and the full callback URI) and the permission `mcp`. Press Approve.
3. The browser goes to the client's loopback callback, which Claude Code is listening on; it shows its own "authenticated" message and the tab can be closed. (In the check nothing listened there and the navigation failed with `ERR_CONNECTION_REFUSED`; the URL was `…/callback?code=…&state=…&iss=http%3A%2F%2F127.0.0.1%3A8011`.)

What works today: `initialize`, `tools/list` (3 tools: `current`, `issues-list`, `issues-create`; the PHP fixture has 40, the other 37 are not ported yet), `resources/list` and `prompts/list` (both empty), `ping`. `issues-create` needs `skip_plan: true` and `skip_scrum: true` (or a plan and acceptance criteria), as in PHP.

Access tokens last 1 hour; the client refreshes them with the refresh token, which rotates on every use. Replaying an old refresh token or an already used authorization code revokes the whole token family, and the client must authorize again.

### Remove it afterwards

```sh
claude mcp remove aims-rust
```

This only removes the client's entry. To revoke the server-side grant as well, call `POST /oauth/revoke` with the token (the developer settings page, `/settings/developer`, is not ported yet and answers `404`).

### What was verified, step by step

| Step | Result |
| --- | --- |
| `POST /mcp` without a token | `401`, `WWW-Authenticate: Bearer resource_metadata="<APP_URL>/.well-known/oauth-protected-resource/mcp"` |
| Metadata | Both documents `200`; `code_challenge_methods_supported: ["S256"]`, `registration_endpoint` present |
| `POST /oauth/register` (`Claude Code`, `http://localhost:53682/callback` and `http://127.0.0.1:53682/callback`, `token_endpoint_auth_method: none`) | `200` with a `client_id` for each |
| Authorization in the browser | guest → `/login` → back to the consent page → Approve → callback with `code`, `state` and `iss` |
| Port flexibility | the `127.0.0.1` client authorized and exchanged on port 61111 though registered on 53682; the `localhost` client on another port is refused (`400` Error page), as documented |
| Token exchange, `initialize`, `notifications/initialized` (`202`), `tools/list`, `issues-list`, `issues-create` (new issue `ENG-4`, a second list shows 4) | pass |
| Refresh | new pair; the old access token stops working at once; the old refresh token is refused (`invalid_grant`); replaying it revokes the family (the new access token gets `401`, the new refresh token is refused) |
| Negative | wrong PKCE verifier `invalid_grant` (the code stays usable for the right verifier); code reuse `invalid_grant` and the tokens it issued are revoked; missing or `plain` PKCE refused; membership removed: `issues-list` and `issues-create` answer an `isError` result ("No active workspace." / "You do not belong to any workspace."), nothing is created, and the browser pages answer `403` |
| Pages | `/`, `/login`, `/issues` load; the only console error is `GET /invitations/pending` → `404` (route not ported yet) |

## Before production

One ordered checklist for everything Phases 0 and 1 added; each item says why. Do it top to bottom on the cutover day. (Phases 2 to 6 will add rows: attachments disk, Telegram, GitHub App, OAuth prune job.)

**A. Environment (the app refuses or misbehaves without these)**

1. **`APP_ENV=production`** (any value except `local` and `testing` works, `production` is the one the boot guard keys on). The framework's `TrustHosts` is off in `local` and `testing`; elsewhere it answers `400` to a request for any host other than `APP_URL`'s. `.env.example` ships `APP_ENV=local`.
2. **`APP_DEBUG=false`.** With debug on, errors come back as debug pages and JSON `500`s with the file, the line and the whole cause chain, SQL included. The app panics at boot on `APP_ENV=production` with `APP_DEBUG=true` (`refuse_debug_in_production`, `src/app.rs`, `tests/boot_guard.rs`); `APP_ENV=staging` with debug on still boots.
3. **`APP_URL` = the exact public origin** (scheme, host, port). Reset links, invitation links and every mail's header link are built from it, and it is the one host `TrustHosts` accepts. Never configure `trust_hosts(["*"])` (it turns the host check off); if more hosts are served, list them (the list replaces the `APP_URL` default).
4. **`APP_KEY`** set and kept (it encrypts sessions' cookies, the two-factor secrets, signed verification links and the queued mails in `jobs`). Losing or rotating it without `previous keys` locks every two-factor user out and breaks pending verification links.
5. **`TRUSTED_PROXIES`** (see `.env.example`) lists the reverse proxy's addresses or networks, or every rate limit is global: without it `request.ip()` is the proxy's address, so the login throttle, the registration limit, the guest per-address limit and the token limits count all users as one client and each access token stores the proxy's IP. `X-Forwarded-For`, `X-Forwarded-Host` and `X-Forwarded-Proto` are honoured only from a listed proxy (the kernel strips them from any other peer); with the value empty none is trusted anywhere except on Laravel Cloud, where the platform proxy is trusted like `*`. **Use `*` only if the app port accepts connections from the proxy alone**: otherwise a client reaching the port sends its own `X-Forwarded-For`, becomes a new address on every request and forges the stored IP. A malformed entry stops the boot. A plain `Host` header is never stripped, so keep items 1 and 3 right: the email-verification link is built from the request origin. `src/config/proxies.rs`, `src/app.rs`.
6. **Session and cookies.** `SESSION_SECURE_COOKIE=true` behind HTTPS (the installed config leaves it unset, `laravel-rust-core` `config/session.rs`: cookies would travel over HTTP too); `HttpOnly` is on and `SameSite=Lax` is the default. `SESSION_DRIVER=database` needs the `sessions` table (migrated). `SESSION_LIFETIME` is 120 minutes by default; `AUTH_PASSWORD_TIMEOUT` (default 10800 s, as PHP) is how long a password confirmation lasts.
7. **Shared cache: `CACHE_STORE=database` or `redis`, never `memory`.** The TOTP replay claim and every rate limit live in the cache; with a per-process store a code accepted by one process can be replayed against another and each process counts its own limits.

**B. Database and cutover**

8. **MySQL 8.0.19 or later.** The password-reset token upsert (`INSERT ... AS new ON DUPLICATE KEY UPDATE`) is not valid on older servers; development and CI run 8.4.
9. **Never point the PHP app and this app at the same database; cut over by copy (`tools/copy-data.sh`).** Four things break if both write to one database: (a) the two-factor columns are unreadable across the apps (different encrypters); (b) PHP stores UTC wall-clock text in `timestamp` columns under MySQL's `SYSTEM` zone, shifted by the server's offset, where this app reads true UTC (the copy converts once, with `--skip-tz-utc` and a `+00:00` import against a source whose session zone equals PHP's); (c) the `oauth_*` tables have a different schema (opaque hashed tokens here, JWTs there); (d) the reset-token expiry is judged against the wrong instant. Keep PHP on its own database until the cutover, then stop it and run the copy once.
10. **Two-factor columns:** the copy MUST null `two_factor_secret`, `two_factor_recovery_codes` and `two_factor_confirmed_at` together (as `tools/copy-data.sh` does), or re-key them with the framework's encrypter. A PHP-encrypted secret left in place locks its user out (fail closed); a nulled secret with `two_factor_confirmed_at` kept signs the user in with the password alone (Fortify's rule: no secret, no challenge). Tell two-factor users they must enrol again.
11. **Re-verify emails after the copy.** The invitation inbox and accepting an invitation by id require `email_verified_at` (deviation: in PHP a user could change the profile email and accept someone else's invitation). Count `users` with `email_verified_at IS NULL` on the copy; those users get an empty inbox until they verify through the verification mail (`/email/verify`). Users PHP created through invitations and `user:create` are verified already.
12. **Re-run the cross-workspace audit on the cutover copy:** `mysql -uroot <database> < tools/reference/audit-cross-workspace.sql` (read-only, counts; 21 foreign-key relations and 7 membership relations). Any non-zero `cross_workspace_rows` is corrupted data: the door fails closed (`500`) or, on `issues/Index`, renders with the relation nulled. The dev copy had none (small, 2 workspaces); the production copy has not been audited.
13. **Decide the user search before cutover: restrict it or accept it.** `GET /workspace/users/search` lists names and emails of every user of the instance to any owner or admin, and any signed-in user can become one by creating a workspace ("For the owner", item 9); the port keeps this for parity (`src/core/workspace.rs:1690`). Either scope the search to users who share a workspace with the caller (or to an exact email), and re-record the affected fixtures, or accept the exposure knowingly. Do not cut over without choosing.

14. **OAuth tables:** no PHP-issued token works after cutover (opaque, hashed tokens here), so every MCP client registers again. Expired codes and tokens, and clients created by dynamic registration (`POST /oauth/register`, 10 per minute per address, no authentication), accumulate until a prune job exists (Phase 6). Watch the table sizes.
15. **Expired rows of `password_reset_tokens`** accumulate (PHP's `auth:clear-resets` was never scheduled either).

**C. Build and processes**

16. **`npm run build` before serving** (no Vite dev server in production): the OAuth consent page and every Inertia page need `public/build`; a fresh checkout cannot complete an MCP connection without it. Build in the deploy step; make sure no stale `public/hot` file exists (it makes the framework emit dev-server tags).
17. **A queue worker MUST run** (`QUEUE_CONNECTION=database` or `redis`; `laravel queue:work`, or the compiled binary's `app queue:work`, e.g. `ExecStart=/srv/app/app queue:work --concurrency=4` in a systemd unit, per the installed `queues.md`; `lr dev` starts one for development). The three workspace mails (invitation, join request, join decision) are queued as PHP's notifications are: without a worker no invitation link is ever delivered, and the request that wrote the invitation still answers success. With the `database` queue the `jobs` table holds each queued mail encrypted with `APP_KEY` and the payload contains the live invitation token: whoever has the key and can read `jobs` (or `failed_jobs`, which keeps the payloads of failed mails) can accept a pending invitation. Protect those tables like `workspace_invitations` (whose `token` is plain text, as in PHP) and keep `APP_KEY` away from anyone who can read the database.

**D. Mail and sign-in providers**

18. **Mail:** `MAIL_MAILER=resend`, `RESEND_API_KEY` (never commit it) and a `MAIL_FROM_ADDRESS` on a domain verified in Resend, plus `MAIL_FROM_NAME`. With the default `log` mailer the reset and verification links (tokens included) only reach the log. Resend is configured but was never exercised from this repo: send one real reset mail before announcing the cutover.
19. **GitHub sign-in:** create a GitHub OAuth App whose callback URL is exactly `<APP_URL>/gh/callback` and set `GITHUB_CLIENT_ID` and `GITHUB_CLIENT_SECRET` (never commit them). Without the client id the login page's link answers "GitHub OAuth is not configured". Scopes include `read:org` as PHP's; nothing uses it, so drop it when the app is registered anew. Not tested against real GitHub: do one real sign-in and one connect after deploy.

## Phase 0 close-out

Run on 2026-12-11 in a fresh worktree of `feat/phase-0-vertical-slice` (branch `feat/phase-0-task-13`, base `2217623`): empty `target/`, `npm ci`, MySQL 8.4.3, databases created for the run (`open_aims_rust_t13`, `open_aims_rust_test_t13*`).

### Results from clean

| Command | Result |
| --- | --- |
| `cargo test` (first build of all test binaries from an empty `target/`: 1 m 52 s) | **357 passed, 0 failed**, over 19 binaries (below) |
| `cargo fmt --check` | clean |
| `cargo clippy --all-targets` | 0 warnings (CI adds `-D warnings`) |
| `npm run build` | passes (built in 2.4 s; Vite warns that `3d-force-graph` is over 500 kB, inherited) |
| `~/.laravel/bin/laravel migrate` on an empty database, then `php tools/reference/schema-diff.php open_aims_rust_t13` | 55 migrations ran; "schema matches schema.json (48 tables)" |
| Incremental build after `touch src/app.rs` / `src/http/handlers/welcome.rs` | 4.7 s / 4.7 s |

`cargo test` per binary: unit tests of the library 17; `api` 1; `appearance` 7; `arch_workspace_scope` 74; `auth` 12; `email_verification` 18; `issues_index` 6; `leaks` 12; `mcp_contract` 6; `mcp_protocol` 21; `mcp_tools` 49; `oauth` 43; `password_reset` 29; `schema` 1; `user_create` 11; `user_create_password_rule` 1; `welcome` 1; `workspace_scope` 48; the binary and doc-tests run 0. Total 357, equal to `tools/reference/parity-check.sh` (attributes plus the 31 extra tests `fixture_cases!` generates).

`tests/schema.rs` finishes in 0.08 s because it reads `information_schema` of the already migrated test database slot and compares it with `schema.json` (a missing column, index or foreign key fails it); it does not migrate by itself.

### The six questions of Phase 0

| # | Question | Answer | Evidence |
| --- | --- | --- | --- |
| 1 | Do PHP password hashes validate? | **Yes**, `$2y$` as they are. The login handler avoids `attempt()` so a hash is never rewritten. | "PHP password hashes (pregunta 1)"; `php_bcrypt_hash_authenticates` in `tests/auth.rs` (hash made by PHP's `Hash::make`, `tests/fixtures/php/password-hash.json`) |
| 2 | How are typed routes generated for the frontend without Wayfinder? | The framework offers nothing on the JS side. The PHP Wayfinder output is committed unchanged and `npm run build` passes. Proposal: a Node generator over `route:list --json`, **not built in Phase 0**; build it when the first Rust route needs a Wayfinder call that does not exist. | "Typed routes for the frontend (pregunta 2)" |
| 3 | rmcp or own protocol? | **Own protocol core** (`src/mcp/`): the router cannot nest a foreign service, so rmcp's HTTP service cannot be mounted. | "MCP transport (pregunta 3)"; `tests/mcp_protocol.rs` (21 cases against PHP fixtures), `tests/mcp_contract.rs`, `tests/mcp_tools.rs` (49) |
| 4 | OAuth server crate or the narrow flow? | **Own narrow implementation** (`src/oauth/`, no new dependency in `Cargo.lock`): `oauth-as` would still need our ~25-method storage layer, `oxide-auth` is stale and has no dynamic registration. Verified end to end against the running binary by an agent acting as MCP client (T11: 401, metadata, registration, PKCE authorize in a browser, token, `initialize`/tools, refresh rotation, negatives). **Not yet done: a connection from the real Claude Code**, which edits the owner's configuration: the steps are in "Connecting a real MCP client (Claude Code)". | "OAuth server (pregunta 4)", "OAuth endpoints (Task 9)"; `tests/oauth.rs` (43) |
| 5 | Soft deletes or global scopes in the framework? | **No**: only the `deleted_at` migration helper. Every query filters by hand, which `CurrentWorkspace` (`src/core/workspace.rs`) does for the whole app; the architecture test rejects any other query path to a workspace-owned model. | "Soft deletes and global scopes (pregunta 5)", "Workspace isolation: rules for new code"; `tests/arch_workspace_scope.rs` (74), `tests/workspace_scope.rs` (48), `tests/leaks.rs` (12) |
| 6 | How long does the incremental build take? | Clean `cargo build` 92 s (Task 1; 1 m 52 s for all test binaries), **incremental about 5 s** (4.7 s measured at close-out). | "Build times (pregunta 6)" |

Result: no answer is a blocker. Questions 2 and 4 leave work for later phases (the route generator; the real-client connection).

### Leaks found and fixed during the phase

Per the design's rule, a leak found in the PHP behaviour is fixed in Rust and noted for PHP.

- **Existing in PHP, fixed here (for the owner to fix in PHP too):**
  - `GithubAppService` reads installations and maps a team key to `github_repo_full_name` across all workspaces (`docs/parity.md` 7.6, sites 14 and 15; Phase 5 ports it through the door).
  - Web controllers accept any existing user as assignee or lead (`exists:users,id`): the door requires membership (deviation "Cross-workspace references on create").
  - `BelongsToWorkspace` keeps a `workspace_id` the caller sets: the door overwrites it.
  - `GET /gh/callback` signs a user in without the two-factor challenge (Phase 1 ruling: GitHub sign-in must pass it).
- **Introduced and caught in Phase 0 reviews, fixed before merge:**
  - `Builder::create()/create_many()` on the door's builder inserted without the workspace (Task 6): replaced by a `syn`-based scanner that denies by default every insert form outside the door.
  - `CurrentWorkspace::create` did not validate parent foreign keys (automated scan on Task 6): `REFERENCES` are checked on create and, for changed columns, on update.
  - `ws.increment` accepted any column and `ws.update` executed any builder (door-update review): counters are declared per model (`COUNTERS`), updates take a `Fill`, immutable columns are frozen.
  - Login failed open for users with two-factor enabled (Task 5 review): such accounts are refused until the challenge is ported.
  - `/oauth/authorize` redirected validation errors to an unverified registered `redirect_uri`, an open redirector (RFC 9700 4.11): errors are shown on an AIMS page, never redirected.
  - Password-reset links took their host from the request (Phase 1.1): built from `APP_URL`.
- **Corrupted data, not a leak:** a copied row whose required relation points at another workspace makes the door fail closed (`500`) or, on `issues/Index`, renders with the relation nulled (deviation "Cross-workspace references in copied rows"). The audit below counts such rows in the copied data: none.

### Decision audit (step 6 of the patterns skill)

| Check | Result | Why the direct version would still be worse |
| --- | --- | --- |
| `Tool` has at least three implementations | **Yes, exactly three**: `Current`, `IssuesList`, `IssuesCreate` (`src/modules/**/mcp/`), listed per module in `tools()`; 37 more follow in Phases 2 to 6 | A `match` on the tool name in the protocol core would make `src/mcp` import every module (the architecture test forbids it) and `Registry::new` could not check each tool's rules against its schema. |
| No generic type with a single consumer in `src/mcp`, `src/oauth`, `src/core` | **No generic type has one consumer.** `Reference<M>` and `WorkspaceOwned` have 12 consumers (every owned model), `owned_through<M, P>` one per model owned through a parent, `Validated`/`Rules` are not generic. **Candidates to watch, not changed:** (1) `Resource` and `Prompt` have no implementation in `src/` (only test doubles in `tests/mcp_protocol.rs`) until Phase 6 ports PHP's 4 resources and 3 prompts; (2) `IdColumn` (2 impls, used by two `Reference` constructors) could be two plain constructors, but it is the compile-time check that a reference column holds an id. | Resources and prompts are part of the MCP contract the fixtures pin (`resources/list`, `prompts/get` answers), and the traits are the shape the 7 PHP items need; the protocol tests need them now. Inlining the 7 items into the handler would put content in the protocol core. |
| The isolation allow-list (`tests/arch/unscoped-allowlist.txt`) is short and justified | **3 entries**, each with its reason in the file: `src/app.rs` and `src/testing.rs` (`configure().create()` is the application builder, not a model), `src/lib.rs` (`#[path = "../database/seeders/mod.rs"]`: seeders are outside the scan by framework convention, a listed hole). An entry must match exactly one violation or the test fails (no stale entries). | Without an allow-list the two builder calls would need the rule to understand types the syntax does not give; an allow-list that fails on stale entries costs three lines. Skipping the rule for whole files would hide the next violation. |
| The direct version (a query anywhere, a `workspace_id` filter by hand) is still worse | **Yes.** Phase 0 reviews found 3 Critical findings and automated scans 2 more, all in the door, its scanner or the OAuth redirect; each was a class (insert forms, update builders, relations), closed once for the whole app. | A filter written per handler has to be right at every call site forever; the PHP app has 2 unfiltered cross-workspace reads (7.6) after relying on a global scope. |

### SQL audit of the copied data

`tools/reference/audit-cross-workspace.sql` (read-only, counts only; run `mysql -uroot <database> < tools/reference/audit-cross-workspace.sql`, re-run it on the cutover copy). Part 1 joins every foreign key between two workspace-owned tables through each table's workspace path (21 relations); part 2 counts the door's `Reference::member` columns whose user is not a member of the row's workspace (7 relations). The query was validated on a scratch database with one deliberately crossed `issues.workflow_state_id` (reported as 1).

Run on the dev copy `open_aims_rust` (`rows_checked` / `cross_workspace_rows`): `issues.team_id -> teams` 279 / 0, `issues.workflow_state_id -> workflow_states` 279 / 0, `issues.project_id -> projects` 149 / 0, `issues.cycle_id -> cycles` 113 / 0, `issues.parent_issue_id -> issues` 7 / 0, `issue_labels.label_id -> labels` 411 / 0, `issue_relations.target_issue_id -> issues` 309 / 0, `project_teams.team_id -> teams` 16 / 0; the other 13 relations have no rows in the copy. Members: `issues.assignee_user_id` 194 / 0, `issues.creator_user_id` 279 / 0, `projects.lead_user_id` 13 / 0, `issue_activities.actor_user_id` 275 / 0, the rest 0 rows. **No relation has a cross-workspace row.** The copy is small (2 workspaces, 279 issues, graph and initiative tables empty), so the cutover copy must be audited again.

### PHP bugs and quirks found and carried over as is

Detailed lists, not repeated here: "PHP quirks carried over" (account enumeration on forgot-password, no throttle on reset routes, the OAuth/MCP contract quirks) and "PHP quirks carried over" under "MCP tools (Task 10)" (per-tool "No active workspace" texts, `empty()`/`isset()` filters, silently ignored unknown project/cycle, blank priority throwing `-32603`). Also kept: the left-workspace session answers 403 on every route like PHP's `ResolveWorkspace`; guest-role members may write (flagged for the owner).

PHP defects **not** carried over (recorded as deviations): `LabelPreviewController` queries the non-existent table `issue_label` (500; the port works); wrong-type JSON-RPC ids answer HTTP 500 (here `-32600`); two-factor challenge page `TwoFactorChallenge.vue` throws a temporal-dead-zone error in the browser (one-line fix here; **the upstream file has the same bug**); PHP stores instants shifted by the server's UTC offset because MySQL's session time zone is `SYSTEM` (here true UTC, and `tools/copy-data.sh` converts once).

### Deliberate deviations

The full list is "Deliberate deviations from the PHP app". The ones a reader should know: Inertia `Error` page instead of Blade error views; registration, GitHub sign-in and `verified` not ported yet (two-factor is ported, Task 1.2: a login with confirmed two-factor goes through the challenge, and an account whose PHP-encrypted secret this app cannot read fails closed until it is set up again); login throttle is a token bucket; stricter host checking outside `local`/`testing`; no workspace answers 403 until Phase 1 ports onboarding; OAuth tokens are opaque and hashed (no PHP-issued token works after cutover: every MCP client registers again), lifetimes 1 h / 30 days, authorization errors shown instead of redirected, consent as an Inertia page, extra `WWW-Authenticate` on the `/mcp` 401; issue-creation notifications (mail, Telegram, GitHub) are not sent until Phase 5.

## Issues (Phase 2)

### Task 2.10

**Route drift check** (`tests/route_drift.rs`, part of `cargo test`, about 0.2 s, no database or network). The frontend (copied from PHP, untouched) calls routes through the generated Wayfinder files, so a Rust route with another method, URI or parameter name than they declare would only show up as a 404 in the browser. The test reads the in-process route table (`Application::routes()`, the same data as `laravel route:list --json`; `ANY` is expanded to the seven verbs and `{*name}` is written `{name}`) and every `.definition = { methods: [...], url: '...' }` under `resources/js/routes/**` and `resources/js/actions/**` (a regex over the machine-generated files; a `.definition` it cannot read fails the test). It reports:

- **Mismatched**: same method and URI shape, different parameter name. Always an error (the frontend passes arguments by those names). It found `DELETE /teams/{key}/members/{user_id}` (Wayfinder: `{userId}`), renamed in the route; the handler reads parameters by position.
- **Never served**: declared by the frontend, PHP-only by design (parity `n/a`: Passport device flow, `/oauth/token/refresh`, `DELETE /oauth/authorize`, `/storage/{path}`). Listed in `tests/fixtures/route-drift/never-served.txt`, one `METHOD /uri  # reason` per line, sorted; a line there that is served now, or that no Wayfinder file declares, fails the test.
- **Not served yet**: declared by the frontend, absent from the port. Listed, sorted by method then URI, in `tests/fixtures/route-drift/not-served.txt` (one `METHOD /uri` per line, `HEAD` included). The list can only shrink: the test fails when a route that was served disappears (it is declared, not served and not listed) and when the baseline still lists a route that is served.
- **Extra**: served by the port, declared by no Wayfinder file. Must be in the `RUST_ONLY` table of the test, each with its reason (parity 1.15: `/broadcasting/auth`, `/_workflow/resume`, `/oauth/revoke`, the `/mcp` methods, `{fallback}`); a stale entry fails too. `/up` is not in the route table.

**How a task that ports a route updates the baseline.** Register the route with PHP's method and URI (parameter names as in the Wayfinder file, for example `{userId}`, `{identifier}`, `{slug}`), run `cargo test --test route_drift`; the failure names the lines to delete. Delete exactly those lines from `not-served.txt` in the same commit as the route. Never add lines to make the test pass: a line to add means a route that was served stopped being served, or a Wayfinder file changed. A route the port serves that PHP does not have goes to `RUST_ONLY`, with the reason, not to the baseline.

A route that is PHP-only by design goes to `never-served.txt` with its reason (check that the parity row is `n/a`), never to the baseline, so `not-served.txt` can reach zero.

**`/dashboard`** is registered with `route.any(...)` (GET, HEAD, POST, PUT, PATCH, DELETE, OPTIONS), as PHP's `Route::redirect`: 302 to `/issues` for a signed-in user, to `/login` for a guest (`tests/dashboard.rs`). `route:list` shows it as `ANY`. CSRF runs before the redirect for the state-changing verbs: PHP answers 419, the framework 403 with `X-CSRF-Error: token-mismatch` (the existing difference above; `state_changing_verbs_are_csrf_protected`).

### Core shared by web and MCP (Task 2.1)

Flat functions in `src/modules/issues/`, called explicitly inside the caller's transaction (decision D17: web and MCP write paths run write, labels and activity in one `db::transaction`; the functions join it). Every read goes through the door.

- `identifier`: `parse(&str) -> Option<(String, u64)>` (PHP's `^([A-Za-z]+)-(\d+)$`; like PCRE without `D`, `$` also accepts one trailing newline; the key comes back upper-cased; a number beyond `u64` saturates, as PHP's `(int)` does, and names no issue) and `resolve(ws, identifier) -> laravel::Result<Result<(Team, Issue), IssueNotFound>>`. `IssueNotFound` is `Invalid`/`Team`/`Issue`, whose `Display` is PHP's 404 text ("Invalid issue identifier.", "Team not found.", "Issue not found.") and which carries `#[status(404)]`, so a handler writes `identifier::resolve(&ws, &id).await??`. A trashed issue is `Issue`; another workspace's key is `Team`, identical to an unknown key. The MCP flavour with its own messages is `refs::find_issue_by_identifier` (PHP's `ResolvesIssueRefs`), which is unchanged.
- `activity`: PHP's `IssueActivityRecorder`. `created`, `archived`, `snapshot`, `record(ws, &issue_after, &Snapshot, actor)`, `resource_added`, `resource_removed`. Same `kind` strings, payload keys and order, one `occurred_at` per `record` call, comparisons as PHP (`(int)` for state and milestone, strict for assignee/project/cycle, `(float)` for the estimate, `array_diff` order for labels). `record` takes the row read back after the write (what `ws.update` returns) and reads the labels it has now from `issue_labels`, so sync them first.
  - Deviation (ruling D2, a leak fixed): names are read through the door. A state, project, cycle or milestone outside the workspace, or an assignee who is not a member, writes `null` for its name (PHP's lookups are unscoped); a label the door cannot read is skipped, as PHP skips a label it cannot load. `tests/leaks.rs::leak_issue_activity_never_copies_names_of_another_workspace`.
- `transitions::stamps(state_type, &issue) -> StateStamps`: `started` sets `started_at` only when null, `completed`/`canceled` always stamp theirs, nothing is ever cleared. The web path uses separate `if`s and the MCP paths `elseif`; one state has one type, so the effect is the same.
- `milestone::effective(ws, previous: Option<&Issue>, project_id, milestone_id) -> Option<u64>`: PHP's `Issue::saving` hook. Every write path calls it with the values it is about to write, before `ws.create`/`ws.update`. A model hook cannot do it: the hooks have no door (and the door's update has no dirty tracking to rely on), so "changed" is decided by comparing with `previous`. An unchanged pair is left alone, even a stale one, as PHP's `isDirty` gate.
- `refs`: PHP's `ResolvesIssueRefs` and `resolveWorkspaceMember`, moved out of `mcp/issues_create.rs` unchanged (Move Function, own commit): `find_issue_by_identifier`, `team_labels`, `project_milestone`, `workspace_member`.

### Notification seam for Phase 5 (read, not built)

Read in `models.md#events`, `events.md` and the door (`src/core/workspace.rs`). The door dispatches `Created<M>` on `ws.create` and `Updated<M>` on `ws.update` (once, only when a column changed; also `ws.restore`), `Deleted<M>` on `ws.force_delete`, and nothing on `ws.trash`, `ws.increment` or join-row writes. This holds for `Issue`, `IssueActivity` and `Comment` alike (`Comment` joins with Task 2.0). The events carry the row (`event.model`) and, for `Updated`, `event.changes` (old and new values per column in an inline listener, only the column names in a queued one). They carry **no actor**: PHP's `IssueObserver` reads `auth()->user()` to skip notifying the actor and to name them. Listeners wait for the commit and are skipped on rollback (rule 10).

So the seam for PHP's `IssueObserver`, `IssueActivityTelegramObserver` and `CommentTelegramObserver` is: `Created<IssueActivity>` (its row has `kind`, `payload` with the from/to states and the assignee, and `actor_user_id`, written by `activity::record` in the same transaction as the change; PHP's Telegram observer is exactly an `IssueActivity::created` observer), `Created<Issue>` (the actor of a creation is `creator_user_id`) and `Created<Comment>`. Mail for an assignment or a status change should hang on the `assigned`/`status_changed` activity rows, not on `Updated<Issue>`. No `notify()` function and no listener exist today; a listener re-enters through `for_member` with the workspace and user ids (rule 9).

### Dump sections and MCP fixture files (Task 2.1)

- `dump-contract.php` ends with a loader that `require`s `tools/reference/sections/*.php` in name order, in the script's scope, and fails the dump when a section leaves a transaction open or changes any fixture the core script wrote (an md5 of each core file, taken before the first section). A section opens `DB::beginTransaction()`, freezes the clock, writes only its own files, rolls back, flushes the cache and restores the core's frozen clock (`2026-01-15 12:00:00`); after merging Phase 1 the loader also runs the close-out's `$checkpoint` hygiene guard after every section, and the script ends with the final checkpoint after the sections. Contract and recipe: `tools/reference/sections/README.md`. Verified with a probe section on `aims_reference_p2t1`: a full re-dump left every existing fixture byte-identical and added only the probe's file; a probe that rewrote `mcp-calls.json` stopped the dump.
- MCP cases come from `mcp-calls.json` plus every `mcp-calls-<group>.json` (`tests/support/mcp.rs`: `call_case_files`, `call_cases_by_file`, `call_cases`). Case names are unique across files; a case replays only the writing cases that precede it in its own file (each file is one dump run). `fixture_arguments_fit_the_input_schema`, the schema/rules check and the tool-order check cover every file. `every_case_of_the_ported_tools_has_a_test` compares `fixture_cases!` with the files as sets (order no longer matters, so parallel branches can append).
- `php tools/reference/mcp-tool-stub.php <tool>` prints a tool's `DESCRIPTION` and `input_schema` body from `mcp-tools-list.json` in PHP's key order (step 1 of "MCP tools (Task 10)"). For `issues-list` its output equals the committed code up to whitespace; for `issues-create` the description matches and the schema differs only because the hand-written file factors shared strings into constants.

### Task 2.2

Web writes of issues: `src/modules/issues/write.rs` (`store`, `update`, `archive`, `unarchive`, `destroy`), routes in `routes.rs`, replayed by `tests/issues_write.rs` against `tests/fixtures/php/issues-write.json` (dump section `tools/reference/sections/p2-2-issues-write.php`: about 100 cases, each with the issue row and its `issue_activities` rows read back by names, in order).

- **The shared core matched PHP unchanged.** The fixture holds the activity rows PHP wrote for a create, single-field updates of every field, a many-field update (title, description, state to a completed type, priority, assignee, project, cycle, due date, estimate, labels added and removed in one request), a no-op update (nothing recorded), a move completed to started (stamps kept), archive, unarchive and delete; the port produces the same kinds, payloads, actors, order and `occurred_at`. No change to `activity`, `transitions`, `milestone` or `identifier` was needed.
- **Deviation (D2, a leak fixed):** `state_id`, `project_id`, `cycle_id`, `assignee_user_id` (store) and `workflow_state_id`, `project_id`, `cycle_id`, `assignee_user_id`, `labels.*` (update) are checked through the door: another workspace's row, a soft-deleted project or a user who is not a member answers 422 with Laravel's `The selected <attribute> is invalid.`, exactly as for an id that exists nowhere. PHP's `exists:table,id` accepted them and wrote them (the fixture's `*_is_accepted_by_php` cases). The check runs after the typed validation passes: a request with both a malformed field and a foreign id reports the malformed one only (PHP reports both; fixture case `store_blank_title_and_unknown_project_report_both_in_php`, overridden in the replay). Several refused ids are reported in the order of PHP's rules (update: state, assignee, project, cycle, labels).
- **Deviation (D4):** a title above 255 characters is a 422 (`The title field must not be greater than 255 characters.`) on both web routes and in `issues-create`. PHP's rule was `max:500`, so 256 to 500 reached the `varchar(255)` column and answered a 500 (fixture cases `*_title_256_is_a_500_in_php`); above 500 PHP says "500". `tests/mcp_tools.rs::issues_create_refuses_a_title_longer_than_the_column` sits beside `issues_create_is_atomic`, which now forces its failure with a team counter set behind the existing numbers (its old injector, a 300 character title, is a validation error now); no `mcp-calls.json` case has a title above 255, so no fixture override was needed.
- **Deviation:** a team with no workflow state: PHP inserts state `0` and the foreign key answers a 500 (`store_in_a_team_without_states_is_a_500_in_php`); here it is a 422 on `state_id` ("This team has no workflow states.").
- **Deviation:** `due_date` is read as `YYYY-MM-DD` only (PHP's `date` rule accepts anything `strtotime` reads; fixture case `update_due_date_with_a_time_is_accepted_by_php`, overridden in the replay).
- **PHP quirks carried over:** any member, a guest included, writes issues (D1, `the_issue_write_routes_by_role_follow_php`); a state of another team of the same workspace is accepted on store, and so are labels of another team on update (D3); on update a state of another team is `abort(422, 'Invalid state for this team.')` (D13) while a state of another workspace is the D2 message; archive and unarchive record an activity even when nothing changes (and archiving again moves `archived_at`); delete is a soft delete with no activity.
- **Ordering:** PHP resolves the identifier (404) before it validates; so does the port. A malformed identifier is a 404 from the handler (the framework's text, not PHP's "route could not be found").
- **Atomicity:** write, labels and activity run in one `db::transaction` after `ws.lock(&issue)`; the stamps, the milestone rule and the snapshot are computed from the locked row. `a_store_that_fails_after_the_counter_moved_leaves_nothing` injects a failure with a counter behind the team's issues (the unique `(team_id, number)` meets the insert after the increment): no issue, activity or counter change. No request can make the label sync or the activity fail after the update write (every id is checked first), so `save_update` (the transaction's body, public for this) is called directly by `an_update_that_fails_after_the_write_leaves_nothing` with a label of another workspace, which the door refuses at the sync after `ws.update`: the new title, the activity and the labels are all undone. `issues_create_is_atomic` (MCP) does the same with a counter behind existing numbers and checks the counter.
- **Test plumbing:** `json()` on the test client also sets `Accept: application/json`; an Inertia visit sets its headers after the body.

### Task 2.3: issue detail page and preview

`src/modules/issues/detail.rs` (`GET /issues/{identifier}`, Inertia `issues/Show`) and `preview.rs` (`GET /issues/{identifier}/preview`), compared with `inertia-issues-show*.json` and `issues-preview.json` from `tools/reference/sections/p2-3-issues-show.php` (whole document and key order; `tests/issues_show.rs`). Archived issues are shown, trashed ones are 404 (`identifier::resolve`).

- **Loading:** every row through the door, one `ws.query::<Model>()` per model, matched in memory. A fully filled issue runs 32 queries including the session, the shared props and the two of `resolve`, the same with 1 or 21 rows of every many-side (`tests/issues_show_queries.rs`, its own binary because `db::listen` is process-wide). Orders: comments `created_at, id`; activities `occurred_at, id`; resources `created_at desc, id desc` (PHP's `latest()`); outgoing relations by target then id (MySQL reads PHP's `where source_issue_id = ?` through the unique key), incoming by id; labels by label id; children by id. `estimate` and the `estimate_changed` payload print a whole float as an integer (`3`), as PHP's `json_encode`. A media URL is `media::url(&media)?` (an error for another disk than `public`), the plan URL is `{APP_URL}/plans/{id}/raw` (route registered by Task 2.5; PHP's `route()` uses the request host, the port the configured one).
- **D5 (deviation):** a relation whose other issue is trashed (or, in a corrupt copy, not in the workspace) is skipped. PHP answers 500 (`$r->target` is null). The PHP case stays in `issues-show-errors.json` (`relation_to_a_trashed_issue`, 500); the replay overrides it.
- **D6 (deviation):** `issue.children` lists the real children (not trashed, same workspace), shaped as PHP's map, keyed on the shown issue's team (D7). PHP always renders `[]` because its eager load omits `parent_issue_id`; its own test is a `->todo()`. The PHP fixture keeps `[]`; the replay overrides that one key. `Show.vue` renders them: a "Sub-issues" list in the right rail (status icon, identifier, title, each a link to the child) when `children.length`, and the same list is passed to `IssueActions` as `related`.
- **D7 (PHP quirk kept for the parent only):** `parent.identifier` uses the shown issue's team key even when the parent belongs to another team (PHP's `team.key-parent.number`), so the link built from it names another issue. Pinned by `a_parent_of_another_team_keeps_the_shown_teams_key_as_php_does`. Children use their own team's key (fix round 1, controller's ruling: PHP always rendered `children: []`, so there is no PHP behaviour to keep and a link to the wrong issue would be a defect we introduce); the children's teams ride along in the one team query of the relations (`a_child_of_another_team_has_its_own_identifier`).
- **D8:** `legacy_linked_pull_requests`, `linked_branches`, `linked_pull_requests` and `available_github_sources` are `[]` until Phase 5. Parity row stays `partial`.
- **Users are shown only while members of the workspace (deviation, a leak fixed).** `users` has no workspace column, so a user row reached through a corrupt reference (a comment author, activity actor, resource creator, assignee or creator who belongs only to another workspace) would show that user's name and email on this workspace's page. One `workspace_members` query and one `users` query decide: a user who is not a member renders `null`, where PHP renders any user row. Consequence: an author who left the workspace (PHP has no path that removes a member; the fixture deletes the row) is `null` too; the fixture keeps PHP's name, the replay overrides it (`inertia-issues-show-left-author.json`). `issues/Index` still shows any assignee, as its Task 7 note says; the two pages now differ for a non-member assignee, which the owner may want to align. Fields exposed are exactly `id, name, email` (children's assignee `id, name`).
- **Activity payload references (deviation, fix round 1, controller's ruling):** an activity stores the name (and colour, slug, number) next to the id. A row copied from PHP before decision D2 can name a row of another workspace, and PHP shows what was stored. The page now treats each payload reference as an allow-list: it is shown as stored only when its id was positively found in this workspace; otherwise every field of the reference except the id is `null` (so a field added later is hidden by default). The id is read as a JSON number or a numeric string (`payload_id`, one parser for collecting and for blanking); a missing or non-numeric id is not found, so its fields are `null` too, and a reference that is not an object is `null`. Checked once per kind through the door: `assigned.user_id` against the members already loaded for the page, `project_id` against the workspace's projects already loaded, `label_id`, `cycle_id` and `milestone_id` one query each, `status_changed` `from.id`/`to.id` through the states query. Keys and order stay as stored for rows found. A row of the workspace that was deleted since also blanks: its history shows `null` where PHP shows the old name. Not checked: `resource_added`/`resource_removed` names (a resource of the issue itself; a deleted resource cannot be told from a foreign one) and the free text of `title_changed`. `leak_issue_show_blanks_names_in_activity_payloads_of_another_workspace` (B's user, project, label, cycle, milestone and state; `cycle_number`; string, missing and non-numeric ids). `tools/reference/audit-cross-workspace.sql` still audits the stored rows.
- **Preview:** exactly PHP's JSON; the same 404 texts through `identifier::resolve`. The route pattern `[A-Za-z]+-\d+` of PHP is a handler check here (`Invalid issue identifier.`, 404), as for teams; PHP's router answers its own "route could not be found" text for such a URL, which no page shows.
- **Dump section:** `p2-3-issues-show.php` drives PHP's real routes (`POST /issues`, `PATCH`, archive, resources including a `UploadedFile::fake()` file on the redirected `public` disk) so the recorder writes the activity; parent, relations, comments, plans and the milestone (no web route) are models or the recorder called directly. The random media file name is scrubbed (`/storage/{id}/<file>`) and the replay scrubs the id too. The Rust dataset in `tests/issues_show.rs` repeats it step by step at the same minutes, writing through the door, `activity::*`, `transitions` and `milestone` (what the Rust handlers will call).

### Task 2.5: inbox page and raw plan route

`src/modules/issues/inbox.rs` (`GET /inbox`), `src/modules/plans/{handlers,routes}.rs` (`GET /plans/{plan}/raw`). Replayed by `tests/inbox.rs` against four fixtures from the dump section `tools/reference/sections/p2-5-inbox-plans.php` (its header describes the world: 45 old comments so the 40-comment cap bites, 20 bulk issues so the merged feed passes 60 entries, an archived assigned issue, a comment by the user herself, a comment on an issue she is not involved in, a trashed issue with a plan): `inertia-inbox.json`, `inertia-inbox-preview.json`, `inbox-cases.json` (19 cases: other users, `?preview=` edge cases) and `plans-raw.json` (10 cases: status, `Content-Type`, `X-Content-Type-Options`, `Cache-Control`, body). All matched on the first replay, key order included.

- **Query count.** Three door queries as PHP (assigned 50, created 30, comments 40 through a door subquery on issues), then one per related model: the comments' issues, teams, workflow states and users. `tests/inbox_queries.rs` counts every query with `db::listen` for 1 and for 21 rows (own test binary, the listener is process-wide) and shows red against a per-issue lookup. A preview adds a fixed set (identifier resolve, state, project, labels, comments, users).
- **Users only while members (deviation, a leak fixed).** `actor`, the preview's `assignee`, `creator` and comment `user` come from one query: `User` filtered by the ids and by a door subquery on `WorkspaceMember`. A user who left (or never belonged: a corrupt row) is `null`, the entry stays. PHP names any user.
- **`?preview=`** is read from the raw query string: the last `preview`, trimmed (Laravel's `TrimStrings` calls `Str::trim`, which in the vendored version strips `\s` with `/u`, the `INVISIBLE_CHARACTERS` list (U+00A0, U+00AD, U+034F, U+061C, U+115F, U+1160, U+17B4, U+17B5, U+180E, U+2000 to U+200F, U+202F, U+205F to U+2065, U+206A to U+206F, U+3000, U+2800, U+3164, U+FEFF, U+FFA0 and a few more) and `" \n\r\t\v\0"`; the port trims Unicode whitespace plus U+FEFF, U+200B and U+200E only, so a preview ending in, say, U+200D or a NUL byte resolves in PHP and is `null` here: the safe direction, not copied), empty is absent, a name starting `preview[` makes it an array (PHP's `parse_str` would read an unclosed `preview[x` as the key `preview_x`; again `null` here, the safe direction) and PHP's `is_string` check answers `null`. `identifier::resolve` (2.1) does the rest; the cases ` ENG-1 `, `ENG-1\n`, `ENG-04`, `ENG-4-1` and a trashed issue match PHP.
- **`strip_tags` subset.** Ported for the snippet: a `<` followed by whitespace is text; any other `<` opens a tag that runs to its `>` (nested `<` counted, quotes respected, so `<a title=">">` is one tag); `<!-- ... -->`, `<!...>` and `<?...?>` are removed; an unterminated tag swallows the rest (`love <3 you` becomes `love`). Not modelled: NUL bytes (PHP drops them), PHP's quote rules inside `<?...?>`, backslash-escaped quotes inside `<!...>`, a `<` at the very end of the input (PHP 8 swallows it), `<!-->` (the `-->` overlapping the opening is not found, so the rest is swallowed), allowed tags. The snippet is rendered as text (`{{ }}`, no `v-html`), so none of this can inject markup. The fixture cases (attribute with `>`, comment, `<3`, unterminated tag, entity left as is, 200 two-byte characters) match PHP.
- **Rows without a timestamp.** An issue with `updated_at` NULL or a comment with `created_at` NULL is left out of the feed before the cap of 60 and out of `counts.total` (PHP filters `occurred_at !== null` first), but still counts in `assigned`/`comments`. Fixture case `inbox_of_eve_rows_without_a_timestamp_are_left_out`; the replay was red before the fix (review I1).
- **Two `strip_tags` ports exist.** This one (`issues/inbox.rs`, with `<!-- -->`, `<!...>` and `<?...?>` states) and the smaller one inside `issues/mcp/inbox_list.rs` (task 2.6, no comment or PHP-block states, `<` followed by whitespace also counted as nesting inside a tag). They give the same result on every input the 2.5 fixtures cover; they differ only on `<!-->`-like and `<?...?>` edge inputs. Do not unify in a merge: the close-out task should merge them into one function.
- **Sort.** Stable, descending by the ISO string, merged in PHP's order (assigned, created, commented), so equal instants keep that order (fixture: an issue and a comment at the same second).
- **Raw plan.** The door's visibility for a `Plan` only requires the owner to be in the workspace (`owned_through` does not look at `deleted_at`), so the plan of a trashed issue was served (the fixture replay caught it). The handler reads the owner through the door too (`planable_is_live`), as PHP's `$plan->planable` is null for a trashed owner. A segment that is not all digits is 404 (PHP's lookup would also match `1abc` as 1: MySQL casts the string; not carried over).
- **Headers.** As recorded from PHP: `Content-Type` `text/html; charset=UTF-8` for `html`, `text/plain; charset=UTF-8` otherwise, `X-Content-Type-Options: nosniff`, `Cache-Control: no-cache, private`. Added (D9): `Content-Security-Policy: sandbox allow-scripts allow-popups` on both formats.
- **No-workspace branch** (PHP `:32-37`) is unreachable behind the workspace middleware for a browser; a JSON request is refused by the extractor with 403 (the existing deviation). Not special-cased.
- **PHP correction to `docs/parity.md` 1.14.** The 403 branch of `PlanRawController` is unreachable: `Issue` and `Project` are scoped, so a plan of another workspace has a null `planable` and answers 404. The old Rust test "denies a non-member" is 404 here.
- **Before production, for the raw plan** (nothing changed here, behaviour is PHP's plus the sandbox): (1) serve plans from a separate origin (for example `plans.<domain>`, cookieless) so even a sandbox bypass does not reach the app's session; (2) add `Referrer-Policy: no-referrer`, `Cross-Origin-Resource-Policy: same-origin` and `Cross-Origin-Opener-Policy: same-origin`, so a plan neither leaks the app's URL nor shares a browsing context with it; (3) tighten the policy beyond `sandbox` if plans do not need the network: `default-src 'none'; img-src data: https:; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'none'; frame-ancestors 'none'` stops exfiltration by a script; (4) sanitise or restrict who may attach an `html` plan (any member, a guest included, can today: see the issue write quirks); (5) cap the stored size; (6) the sandbox keeps `allow-popups` but not `allow-popups-to-escape-sandbox`, so a popup opened by a plan stays sandboxed: keep it that way.

### Task 2.6

The MCP read tools `issues-get`, `board-issues`, `board-issue`, `inbox-list`, `labels-list` (`src/modules/issues/mcp/`) and `search` (`src/modules/workspaces/mcp/search.rs`, moved from Phase 6 by D20). Replayed against `mcp-calls-issues-read.json` (112 cases; dump section `tools/reference/sections/p2-6-mcp-read.php`, world rebuilt by `tests/support/read_world.rs`; the section resets the dump's `$tick` while it seeds so its rows carry the core dataset's minutes, and rewrites the plan URL's row id to the first plan, as on a fresh database).

**Shared presenters for 2.7 and 2.8** (public, no tool-specific parsing):
- `board.rs`: `Board::load(ws, &[Issue])` (seven queries however many issues) then `board.row(&issue)` (PHP's `boardIssueRow`), `board.identifier`, `state_row`, `branch_name(stored, title, identifier)`, `issue_url`, `priority_label`, `slug`, `by_id`, `member_users(ws, ids)`.
- `graph.rs`: `issue_graph(ws, &issue) -> IssueGraph { blocks, blocked_by, related, duplicate_of }` (four queries). Relations are read from the source side through the door (`ws.query::<IssueRelation>()`), the other issue re-read through the door; a relation whose other issue is not visible (trashed, or another workspace's through a corrupt row) is dropped.
- `filters.rs`: the filters `issues-list` and `board-issues` share (team, state, assignee, priority, labels, project, cycle_number), all door subqueries. Both tools use this one (PHP keeps two copies; `issues-list` was moved onto it in a refactor commit with no behaviour change).

**Users are shown only while members of the workspace.** `member_users` is one query (`users` filtered by a subquery of `workspace_members` through the door): an assignee, creator or comment author who is not a member (never was, or left) shows as `null` (`assignee`, `creator`, comment `user`/`author`, inbox `actor`). PHP names them. The fixture keeps PHP's value; `adjust_for_membership` in `tests/mcp_tools.rs` overrides it narrowly in the two cases that show one (`issues_get_archived`, `board_issue_archived`: ENG-4 is assigned to a non-member). `issues-list` (task 2.1/10) still names any assignee: not changed here.

**Search text is bound, never concatenated.** `board-issues` `query`: PHP's `LOWER(title) LIKE ? ESCAPE '!'` over the `!`-escaped lower-cased text becomes `Issue::title.contains(text)`, whose bound pattern escapes `%`, `_` and `\` with a backslash. Same literal matching (pinned by the `%`, `_`, `!`, `\` and accent cases); the `LOWER` is dropped because the column's `utf8mb4_unicode_ci` collation already ignores case and accents (`cafe` finds `Café` in PHP too). `search`: PHP's own pattern (`%` and `_` escaped with `\`, `%…%`) is built the same way and bound with `.like(..)`.

**PHP quirks carried over**
- `search` does not escape `\` in the term. MySQL's default `LIKE` escape then reads it as escaping the next character, and a trailing one turns the closing `%` into a literal: searching `\` finds the descriptions that end with `%` (`search_backslash_quirk`). `board-issues` escapes with `!`, so `\` is literal there (`board_issues_query_backslash`: nothing).
- `issues-get` shows archived issues and archived children; `board-issue` hides archived children; `board-issues`, `search` and `inbox-list`'s assignments hide archived issues; `inbox-list`'s comment source does not.
- `issues-get` builds a child's identifier with the caller's team key (`$team->key`), `board-issue` with each child's own team key (empty when unreadable).
- `inbox-list` answers every workspace-resolution failure with `No active workspace.`; `issues-get`, `board-issue`, `labels-list` and `search` give the resolver's message.
- `board-issue` on a team key of another workspace says `Team 'OPS' not found in workspace '<own slug>'.`, `issues-get` says `Team 'OPS' not found.`: both identical to an unknown key.
- Floats: `estimate: 3.0` is `3` (`json_encode` without `JSON_PRESERVE_ZERO_FRACTION`).

**Deviations / notes**
- `strip_tags` (inbox snippets) is a small port: a `<` followed by non-whitespace opens a tag that runs to the matching `>` (quotes and nesting counted); an unterminated tag drops the rest. PHP's comment and `<?` handling and its allowed-tags list are not reproduced.
- Branch names slug with `deunicode` (D19): `🚀` becomes `rocket` where PHP drops it. The helper is a copy of the door's private `slug` (`src/core/workspace.rs`, not editable by tasks); a shared home for both would be a core change.
- Ties in `ORDER BY updated_at` (`search`, `board-issues`, `inbox-list`) are unspecified in PHP and here alike; comments order by `created_at`, then `id`.
- Query counts (`tests/mcp_issues_read_queries.rs`, one test binary because the listener is process-wide): `board-issues` 11, `issues-get` 17, `inbox-list` 9, `search` 7, identical with 1 and with 21 more issues/labels/comments/relations/children.
- No route changes, so `not-served.txt` is untouched.

## Phase 1 close-out

Run on 2026-12-11 in a fresh worktree of `feat/phase-1` (branch `feat/phase-1-task-9`, base `f0b9fbb`): empty `target/`, `npm ci`, MySQL 8.4.3, databases `open_aims_rust_p19`, `open_aims_rust_test_p19*` and `aims_reference_p19` created for the run and dropped at the end.

### Results from clean

| Command | Result |
|---|---|
| `cargo test --no-fail-fast` (first build of all test binaries from an empty `target/`) | **659 passed, 0 failed**, 28 binaries (below); no timeouts or connection errors, so no binary needed a rerun |
| `cargo fmt --check` | clean |
| `cargo clippy --all-targets -- -D warnings` | clean |
| `npm run build` | passes (the 500 kB chunk warning of `3d-force-graph` is inherited) |
| `~/.laravel/bin/laravel migrate` on an empty database, then `php tools/reference/schema-diff.php open_aims_rust_p19` | 55 migrations ran; "schema matches schema.json (48 tables)" |
| route drift | not run: `tests/route_drift.rs` exists only on the Phase 2 branch |

`cargo test` per binary: unit tests of the library 23; `appearance` 7; `arch_workspace_scope` 81; `auth` 11; `boot_guard` 1; `email_verification` 18; `github_oauth` 51; `guest_ip_limit` 3; `identity_switch` 3; `invitations_behaviour` 20; `issues_index` 6; `labels` 11; `leaks` 30; `mcp_contract` 7; `mcp_protocol` 21; `mcp_tools` 72; `oauth` 49; `password_confirmation` 12; `password_reset` 29; `schema` 1; `teams` 13; `two_factor` 46; `user_create` 15; `user_create_password_rule` 1; `welcome` 1; `workspace_invitations` 4; `workspace_scope` 92; `workspaces` 31; the binary and doc-tests run 0. Total 659, equal to `tools/reference/parity-check.sh`.

### What changed at the close

- **The dump script no longer leaks state between sections** (`tools/reference/dump-contract.php`, README "Every section leaves the dataset as it found it"). Known offender: section 9c left user `cy@example.test`, the workspaces it created and its edits of Alpha Lab, and the invitations section had to adapt. An audit with a per-table checksum found more: the OAuth client registered in section 5, the issue the valid `issues-create` call made in section 6 (and the team counter), user `cy` again in 7b, a reset token in section 8, user_a's `updated_at` from the two-factor section, the labels of 9b, and the cast and teams of section 10. Every writing section now runs in a transaction it rolls back, and a guard stops the dump if a table, the cache, a transaction or the frozen clock is left dirty. Fixtures that had depended on leaked state were re-recorded: `invitations-calls.json` (no `cy`; the user search now lists `mia` within its ten rows), `teams-write.json` and `teams-json.json` (issue counter 3, issue count 3, not 4), `inertia-team-labels.json` (label counts), and `auth.user.updated_at` in four team and workspace pages; the Rust worlds lost the matching extras (`cy`, the fourth issue, the `updated_at` overrides). Two consecutive full re-dumps on `aims_reference_p19` leave `git diff --stat tests/fixtures` empty.
- **`docs/parity.md` corrections found while planning Phase 2**, each checked against PHP at `7076386`: `issues/Show` has a `relations` prop (`IssueDetailController.php:319`); nothing reads issue subscriptions; the `IssuesArchive`/`IssuesDelete` bypass removes only `WorkspaceScope`, so trashed issues are not found (the graph sites use `withoutGlobalScopes()` and do see them); `/plans/{plan}/raw` answers 404 for another workspace's plan; the stale 403 note of `IssueListControllerTest` is gone; one of `IssueDetailControllerTest`'s 7 cases is a `->todo()`. Phase 1 rows were marked (models, pages, notification mails), and the table of Rust test files (8.1) was brought up to the real counts.
- **"Before production" is one ordered, deduplicated list** (19 items in four groups) covering Phases 0 and 1.
- **"For the owner: findings in the PHP app"** (below) collects every finding about the original app, ordered by severity.

### Leaks found and fixed during Phase 1

- **Existing in PHP, fixed here:** a foreign workspace slug answered 403 and an unknown one 404 (slug oracle: both 404 now on edit and switch; `join` still answers 403 for a private slug and 404 for an unknown one, as PHP, see owner item 13); GitHub email adoption overwrote another account's GitHub link; GitHub sign-in skipped two-factor; the invitation inbox trusted an unverified email; `users/search`, discovery and `join` are kept as PHP (they list instance-wide by design, see the owner section).
- **Introduced and caught in review, fixed before merge:** the door let any handler create owner memberships or promote through update (closed: `CREATABLE` off, role immutable, named paths only); `force_delete` cascaded into other workspaces through corrupt references (inbound-reference check, fail closed for unmodelled child tables); the operator-only console functions were reachable through a re-export or wrapper (type-level `Operator<'c>` token, console-module architecture rules, `laravel::testing` facade rule); invitation and join-request writes were generic (closed to named functions `ws.invite`, accept, decline, join); the inbox matched by collation (accent variants leaked: one ASCII-lowercase rule everywhere); a consent OAuth test had stopped proving its property after the onboarding gate (restored, shown red).

### Deferred to later phases

Profile, security, appearance and developer settings pages and their routes (Phase 6: `settings/*`, including the profile-email change that must clear `email_verified_at`, GitHub connect landing page `/settings/profile`); `issues/Show` and every issue write route (Phase 2); the four issue and project notification mails and Telegram (Phase 5); a prune job for expired OAuth rows (Phase 6).

## For the owner: findings in the PHP app (open-aims)

Everything below is about the ORIGINAL app (`open-aims` at `7076386`), collected during Phases 0 and 1, ordered by severity. "How established" says what was done: **read in code** (file and line in the PHP repo), **reproduced in the PHP fixture dump** (`tools/reference/dump-contract.php` drives the real PHP kernel; the answer is in `tests/fixtures/php/`), **reproduced in browser** (a real browser run), or **reported by the port's implementer, not re-verified** (the implementer's report says so; this close-out did not repeat it). Nothing here was changed in the PHP repo. "Port" says what this app does instead. Phase 2 to 6 findings will be appended.

### Security: an account or a workspace can be taken, or a second factor skipped

1. **GitHub sign-in relinks an account that already has a different GitHub link.** `GithubOAuthController.php:107-119`: when no user has the GitHub id, the callback takes `User::where('email', $email)->first()` and writes `github_id`, `github_login` and `github_avatar_url` into it, without checking whether that user is already linked to a different GitHub id. The email is not taken on trust: Socialite replaces it with the first address GitHub reports as both primary and verified (`vendor/laravel/socialite/src/Two/GithubProvider.php:47-48, 72-74`), so whoever signs in must have that address verified on a GitHub account (control of the mailbox, now or earlier). What stands is that such a person signs in as the account with that email, the account's previous GitHub link is replaced, and (item 2) the sign-in skips two-factor. *Established:* read in code (Socialite and the controller); not exploited. *Port:* adoption happens only for a user with no GitHub link (a user linked to another id is never relinked, `tests/github_oauth.rs`); the email is compared as the ASCII-lowercased address. The primary and verified rule is the same as PHP's.
2. **GitHub sign-in skips two-factor.** `GithubOAuthController.php:128` calls `Auth::login($user, remember: true)` directly, so a user with confirmed two-factor never meets the challenge when signing in through GitHub, and the cookie is a remember cookie. *Established:* read in code. *Port:* the callback goes through the same function as the password login (`auth::sign_in`) and a confirmed-two-factor user gets the challenge, also when the link was just adopted.
3. **Profile email change plus the invitation inbox is entry into another workspace.** `User` is not `MustVerifyEmail` and `ProfileUpdateRequest` lets a signed-in user change the email to any free address; the inbox (`InvitationInboxController`) and accept-by-id match invitations by the user's current email. A signed-in user can change their email to an invited address and accept that invitation from the inbox, joining another workspace with the invitation's role, without ever owning the mailbox. *Established:* read in code (reported by the door-2 reviewer; not run in a browser). *Port:* the inbox and accept-by-id require `email_verified_at` (deviation "inbox requires a verified email"); the profile page that changes the email is Phase 6 and must clear the verification when the address changes.
4. **`error_description` is reflected on the login page without a state check.** `GithubOAuthController.php:52-56` turns `?error=...&error_description=...` into `redirect('/login')->withErrors(['github' => <that text>])` before Socialite checks any state, so anyone can make a victim's login page show attacker text through a crafted link (`GET /gh/callback?error=x&error_description=...`). *Established:* read in code; the page props carry it (`inertia-login-github-error.json`). *Port:* the callback shows the failure only for a flow the session started (a stored single-use state); without state it shows no query text.
5. **Connecting GitHub adds a login credential with the session alone.** `GithubOAuthController.php:79-101` (intent `connect`) links an account to the signed-in user without asking for the password again, so a hijacked session (or an unattended browser) permanently adds a way to sign in. *Established:* read in code. *Port:* starting a connect and its callback both require a recent password confirmation (deviation, stricter than PHP); disconnect stays as PHP.
6. **`users.github_id` has a non-unique index.** `2026_04_30_155330_add_github_columns_to_users.php:15` is `$table->index('github_id')`; only application code (`GithubOAuthController.php:85-93`, a read then a write) prevents two users sharing one GitHub id, so two racing connects can link one GitHub id to two users and the later sign-in then picks one arbitrarily. *Established:* read in code. *Port:* the code refuses a duplicate (`tests/github_oauth.rs`), but the column keeps PHP's schema (the schema fixture is the contract), so the race window is the same; a unique index is a cutover decision (check for duplicates first).
7. **`PATCH /teams/{key}` has no role gate.** `TeamWriteController.php:59-` (update) checks only that the team is in the current workspace; `store` (line 36) requires owner or admin. A `guest` (or any member) can rename a team and, through `github_repo_full_name`, repoint the team's GitHub repository. The MCP tool `teams-create` does enforce owner or admin. *Established:* read in code; pinned by the replay of `teams-write.json` in `tests/teams.rs`. *Port:* kept as PHP and recorded; a role gate is a one-line change once decided.
8. **Guests can write labels, issues and the rest.** `LabelWriteController` and the issue, project, cycle, initiative, view, favourite and graph write controllers check membership only, never the role (`docs/parity.md` 7.2); every MCP tool does the same. A `guest` is therefore a full writer. *Established:* read in code (labels also pinned by `a_guest_member_can_write_labels_as_in_php`). *Port:* kept as PHP.
9. **Any signed-in user can read the names and emails of every user of the instance.** `POST /workspaces` is open to any signed-in user (`WorkspaceWriteController::store`), who becomes the owner of the new workspace; `GET /workspace/users/search` is limited to owners and admins of the current workspace, but `WorkspaceUserSearchController.php:39-48` searches the whole `users` table (name or email `LIKE`, current members excluded, 10 rows ordered by name), not just people connected to the workspace, and does not escape the `LIKE` wildcards (`q=%%` matches everyone; fixture `users_search_wildcards_are_not_escaped`). PHP answers `[]` for fewer than two characters (`mb_strlen($q) < 2`, fixture `users_search_short_query`), so the walk uses two-character probes (`aa`, `ab`, ...). *Established:* read in code and in the fixture cases of `invitations-calls.json`; not exploited. *Port:* reproduced on purpose, for parity: `CurrentWorkspace::users_to_invite` (`src/core/workspace.rs:1690`) has the same scope, minimum length and unescaped wildcards. It is a decision for the cutover, listed in "Before production" (item 13).
10. **`POST /forgot-password` reveals whether an email has an account.** Fortify answers an unknown address with the validation error "We can't find a user with that email address." and a known one with a status; a second request within a minute also reveals the account. No route throttle on `/forgot-password` or `/reset-password`. *Established:* read in Fortify's code and pinned by `unknown_email_gets_the_php_validation_error`. *Port:* kept as PHP; the framework's own broker answers both alike, so switching is a one-line decision.
11. **A foreign workspace slug answers `403`, an unknown one `404` (slug oracle).** `WorkspaceWriteController.php:62-80` (and the switch route, lines 136-150) answers `AccessDeniedHttpException` for a workspace the user is not in and `NotFoundHttpException` for a missing one, so any user can learn which slugs exist, private workspaces included. *Established:* reproduced in the PHP fixture dump (`workspaces-http.json`: `update_foreign_slug` 403 against `update_unknown_slug` 404). *Port:* both are `404` (deviation).
12. **Re-inviting and re-requesting mail without any throttle.** `InvitationWriteController.php:45-58` (`updateOrCreate` then notify) mails the address every time an owner or admin invites it, and `WorkspaceDiscoveryController.php:61-72` resets the request to `pending` and mails every owner and admin every time a user presses join; neither route has a throttle, so an admin can mail-bomb an address and a member can mail-bomb the admins. *Established:* read in code. *Port:* kept as PHP (the mails are queued; a worker, not a limit, bounds them).
13. **Quirks of the invitation link** (all read in code, kept): `InvitationAcceptController.php:44-62` signs a signed-in user into the new account when the invitation is for an address with no account, silently replacing the identity; for an existing account the "sign in first" answer redirects to `/login`, which bounces a signed-in user away with no message; `GET /invite/{token}` returns `accountExists` to any token holder; an owner or admin may invite an address that is already a member, and an admin may invite admins; joining a private workspace answers `403` and an unknown slug `404`; the ten-workspace limit is a read then an insert without a lock. *Established:* read in code and replayed against the PHP fixtures (`invitations-calls.json`); the race: reported by the port's implementer, not re-verified.
14. **Remaining items from the Phase 0 final review that may apply to PHP too** (reported by the reviewer for the port; the PHP side was not re-verified): Passport grants and tokens survive a password reset and the activation of two-factor (the port revokes them); the login limiter is keyed by email plus IP (`FortifyServiceProvider.php:85`), so rotating emails pays a bcrypt each time without being limited; Fortify's TOTP replay protection is a global `md5(code)` cache key for 60 seconds, racy (read in the vendor code by the Task 1.2 implementer).

### Bugs: a request answers `500`, a page does not work, or a form fails

15. **`TwoFactorChallenge.vue` has a temporal-dead-zone bug: a user with two-factor cannot log in through the browser.** `resources/js/pages/auth/TwoFactorChallenge.vue:15-40`: the computed `authConfigContent` reads `showRecoveryInput` (line 16) and a `watchEffect` (line 33) evaluates it immediately, but `const showRecoveryInput = ref(false)` is declared at line 40, so the setup throws `ReferenceError` and the form never renders. *Established:* read in code (the file is byte-identical in the port, where the browser run reproduced the error and the one-line reordering fixed it); not reproduced in a browser against the PHP app itself. *Port:* the declaration moved before its first use (deliberate deviation); copy the fix upstream.
16. **The onboarding form fails with `422` unless a team name is typed.** `Onboarding.vue:20-26` posts `team_name: ''` and `team_key: ''`; the global `ConvertEmptyStringsToNull` makes them `null`, and `WorkspaceWriteController.php:38` validates `'team_name' => 'sometimes|string|max:80'`, which fails on `null` ("The team name field must be a string."). The placeholder text suggests the field is optional. *Established:* reproduced in the PHP fixture dump (`workspaces-http.json`: `store_ui_payload_empty_optionals` 422) and in production per the ledger. *Port:* an empty team name or key is treated as not sent (deviation), so PHP's own defaults apply.
17. **`GET /labels/{id}/preview` is a `500`.** `LabelPreviewController.php:34` queries `DB::table('issue_label')`, a table that does not exist (the table is `issue_labels`). *Established:* reproduced in the PHP fixture dump (`labels-calls.json`: `preview_is_a_server_error_in_php`). *Port:* answers the intended JSON (deviation).
18. **Renaming a label onto a name the team already has is a `500`.** The update path has no duplicate check and the database's unique key on the team and name raises. *Established:* reproduced in the PHP fixture dump (`update_to_a_taken_name_is_a_server_error`, and the case-only variant). *Port:* a validation error instead (deviation).
19. **Team colour `null` and a key that normalises onto an existing key are `500`s.** `PATCH /teams/{key}` with `color: null` fails the `NOT NULL` column; a typed key is checked for uniqueness before normalisation (`my-key!` against `MYKEY`) and then collides on the unique index; the MCP tool `teams-create` misses duplicates of keys longer than 8 characters and keys that normalise to empty, and answers `-32603` instead of its friendly message. *Established:* reproduced in the PHP fixture dump for the MCP tool (`teams_create_duplicate_after_truncation`); the HTTP cases: reported by the port's implementer (they are cases of `teams-write.json`), not re-verified beyond the fixtures. *Port:* validation errors instead (deviations).
20. **`Login.vue` never renders `errors.github`.** Every GitHub failure (not configured, no matching account, GitHub error) redirects to `/login` with `errors.github` (`GithubOAuthController.php:31`, `:123`, `:153`), but `Login.vue` only prints `errors.email` and `errors.password` (lines 50-81), so the user sees nothing. *Established:* read in code and in the fixture `inertia-login-github-error.json`, which has the prop. *Port:* the Vue file is verbatim, so the same: the message exists in the props and is not shown.
21. **Smaller data quirks** (read in code, kept): team create stores the colour as typed (`abc`) while update adds a `#`; removing the last member of a team, or yourself, is allowed; emptying `workspaces.settings` stores `[]`, not `{}`; any member, guests included, sees the workspace members list with emails; a GitHub link's `read:org` scope is requested and never used.
