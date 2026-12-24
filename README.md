# open-aims-rust

A port of open-aims, an issue tracker with a built-in MCP server, from Laravel (PHP) to [Laravel for Rust](https://laravel.com/rust/docs). The port is a work in progress: the URLs, the Inertia pages and the MCP contract stay the same as the PHP app.

Framework details that were checked against this codebase are in [docs/framework-notes.md](docs/framework-notes.md).

## Requirements

- Rust 1.99 or later (rustup, stable). On Windows, use the MSVC toolchain with the Visual Studio Build Tools (C++ workload).
- The Laravel CLI (`laravel new`, `laravel dev`, `laravel migrate`). If another `laravel` binary is first on your PATH, call this one by its full path, `~/.laravel/bin/laravel`.
- Node.js (LTS) and npm.
- MySQL 8.4. Never older than 8.0.19: the password-reset token upsert uses `INSERT … AS new ON DUPLICATE KEY UPDATE`, which older servers reject.

## Getting started

```sh
cp .env.example .env
npm install
# create the databases open_aims_rust and open_aims_rust_test in MySQL
laravel key:generate     # writes APP_KEY to .env
laravel migrate
npm run build            # needed before serving without `laravel dev`: the OAuth consent page needs the built assets
laravel dev              # http://127.0.0.1:8000, health check at /up
```

Tests run against MySQL. Create a `.env.testing` (gitignored) that copies `.env` and points `DATABASE_URL` at `open_aims_rust_test`. The test runner creates numbered copies of that database (`open_aims_rust_test_1`, …), so the database user needs permission to create databases.

```sh
cargo test
```

## Production

One server with Docker: [docs/despliegue-docker.md](docs/despliegue-docker.md) (in Spanish). Moving from the PHP app: [docs/cutover.md](docs/cutover.md).

## CI

`.github/workflows/tests.yml` runs on pushes to `master` and `feat/**` and on pull requests to `master`, against a `mysql:8.4` service container. It creates `.env` and `.env.testing` from the examples (a random `APP_KEY` in the `base64:` form that `key:generate` writes, and the CI database URLs), then runs:

- Blocking: `npm install`, `npm run build`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`.
- Informational (`continue-on-error`, marked "known red: inherited debt"): `npm run types:check` and `npm run check`. See "Inherited frontend debt" in [docs/framework-notes.md](docs/framework-notes.md).

## License

MIT. See [LICENSE](LICENSE).
