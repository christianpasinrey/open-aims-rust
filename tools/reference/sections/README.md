# Dump sections

`dump-contract.php` ends with a loader that `require`s every `tools/reference/sections/*.php` in name
order (`sort(.., SORT_STRING)`). A task that needs PHP fixtures of its own (new pages, new MCP
tools) adds one file here instead of editing the core script, so parallel tasks never conflict and
the order of merging does not matter. Name it `p<phase>-<task>-<topic>.php`, for example
`p2-7-mcp-write.php`.

## What a section sees

The file is included in the script's top-level scope, after every core fixture has been written:

| Variable | Content |
|---|---|
| `$app`, `$kernel` | the PHP application and its HTTP kernel |
| `$outDir` | the fixtures directory |
| `$users` | `['user_a' => .., 'user_b' => ..]`; the later core sections also define `$cleo`, `$dan`, `$eve`, `$gus` (workspace A's other members) |
| `$a`, `$b` | `['user' =>, 'workspace' =>, 'team' =>]` of the two seeded workspaces |
| `$seedWorkspace`, `$advance` | the closures that build a workspace in the dataset's way and move the frozen clock by a minute |
| helpers | `write_fixture`, `normalize_document`, `normalize_mcp_result`, `mcp`, `mcp_cases` (runs `[name, tool, as, arguments, before?]` cases and returns the entries of an `mcp-calls-<group>.json`), `http`, `get_json`, `singular` |

Read `dump-contract.php` for the exact names before relying on one.

**The database is not the pristine dataset.** The core script's earlier sections have changed it
(renamed team, extra members and teams, invitations, an extra user). Build what you need yourself
inside your transaction (a fresh workspace with `$seedWorkspace(..)` and its own users) instead of
depending on `$a` and `$b` being untouched.

## The contract

A section must, in this order:

1. open `DB::beginTransaction()` (`Illuminate\Support\Facades\DB`) — never `START TRANSACTION`, `BEGIN` or `COMMIT` as raw SQL: Laravel would not see that
   transaction, and the loader's `ALTER TABLE ... AUTO_INCREMENT` after the section would commit it;
2. freeze the clock at an instant of its own (`Carbon::setTestNow(..)`), so its timestamps do not
   depend on how many sections ran before;
3. write only its own fixture files with `write_fixture($outDir, '<name>.json', ..)`. MCP tool
   cases go to `mcp-calls-<group>.json` (an array of `{name, tool, as, arguments, response}` like
   `mcp-calls.json`; `mcp_cases($kernel, $users, [..])` builds the array), never to `mcp-calls.json`. Case names
   are unique across all `mcp-calls*.json` files;
4. finish with `DB::rollBack()`, `app('auth')->forgetGuards()`, flush the array cache it filled
   (`app('cache')->store()->flush()`) and restore the core's frozen clock
   (`Carbon::setTestNow('2026-01-15 12:00:00')`): the loader runs `$checkpoint` after every section
   and stops the dump when a table changed, the cache holds keys or the clock moved.

Prefix your own variables with the section's name (`$p27_cases`): every section shares one scope.

MySQL does not roll back auto-increment counters on a rollback. The loader reads every table's
`AUTO_INCREMENT` before the first section and puts the counters back after each section, so every
section starts from the same ids whatever ran before it. Still, normalise ids to placeholders
(`<id:issue:1>`) and never write a raw id into a fixture.

## What the loader guarantees

After each section the loader throws, and the dump stops, when

- the database transaction level differs from before the section (a missing `rollBack`), or
- a transaction is still open when the counters are put back (Laravel's level is not 0, or the server
  lists a transaction on the connection in `information_schema.INNODB_TRX`: raw SQL), or
- the dataset hygiene `$checkpoint` fails (changed tables, cache keys, clock, or `AUTO_INCREMENT`
  counters that are not back where they were before the section), or
- any fixture written before the section (by the core script or by an earlier section) has changed
  by a single byte (a section touched a file that is not its own, `mcp-calls.json` included).

Adding a section therefore leaves every existing fixture byte-identical; after a dump,
`git diff --stat tests/fixtures/php` shows only your new files. After merging a branch that adds a
section, run the dump again on the merged branch and check the same.

A task that adds or reorders a section must re-run the full dump (twice, from a fresh reference
database: the two runs must be byte-identical) and commit whatever fixtures move; the byte guard now
stops a section that rewrites another section's file, so nothing moves silently. The script exits 1
when a section or a checkpoint stops it.

## Adding a section, step by step

1. `tools/reference/sections/p<phase>-<task>-<topic>.php` following the contract above.
2. `export DB_DATABASE=aims_reference_<tag>` (a database you created, `utf8mb4_unicode_ci`),
   `DB_USERNAME`, and on Windows `OPENSSL_CONF`; then
   `php tools/reference/dump-contract.php ../dermolinear tests/fixtures/php`.
3. `git diff --stat tests/fixtures/php`: only your new files may appear.
4. In Rust, list your MCP case names in `fixture_cases!` (`tests/mcp_tools.rs`); the loader in
   `tests/support/mcp.rs` finds your `mcp-calls-<group>.json` by itself.
5. For a new tool, `php tools/reference/mcp-tool-stub.php <tool-name>` prints its `DESCRIPTION` and
   `input_schema` body from the fixture.
