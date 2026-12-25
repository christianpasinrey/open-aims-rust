# AIMS

**A self-hosted issue tracker for small teams that work with AI agents.** Plan issues, projects and sprints on the web; let Claude and other MCP clients work on the same board, with the same permissions as the person who connects them.

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Rust 1.99+](https://img.shields.io/badge/rust-1.99%2B-orange.svg)
![Vue 3](https://img.shields.io/badge/vue-3-42b883.svg)

[Features](#features) · [Deploy with Docker](#deploy-with-docker) · [Publish on each push](#publish-on-each-push) · [Connect an agent](#connect-an-agent) · [Development](#development) · [Documentation](#documentation)

> The interface is in Spanish. The code, the MCP tools and the documentation are in English.

## Features

- **Planning.** Issues with sub-issues, relations, labels, estimates and a triage state; projects with milestones, cycles, initiatives, saved views, an inbox and a trash you can restore from.
- **Agents.** A built-in MCP server with OAuth. Agents pick up issues, ask questions, deliver work for review and hand it over; people decide.
- **Code.** A GitHub App links pull requests to issues and draws a map of what is changing. Code graphs show what a change affects.
- **Clients.** A portal for each client, offers with their own presentation, and a [support widget](docs/support-widget.md) to put inside the client's application.
- **Notices.** Mail through Resend, and Telegram digests.
- **Your server, your data.** Workspaces with roles, two-factor authentication, invitations instead of public registration, and [your own colours](docs/theme.example.json).

## Deploy with Docker

You need a Debian or Ubuntu server with Docker (Compose 2.24 or later and the `buildx` plugin), 4 GB of free memory to build, and a domain behind a proxy with HTTPS. As root:

```sh
git clone https://github.com/YOUR-USER/open-aims-rust.git /opt/aims/source
bash /opt/aims/source/tools/deploy/install.sh https://aims.example.com
```

The installer builds the image, generates the keys, starts everything and schedules a daily backup. Two steps are left:

1. Point your proxy at `http://127.0.0.1:8000`; there is an [nginx example](tools/deploy/nginx.conf.example).
2. Create the first account:

   ```sh
   cd /opt/aims && docker compose --env-file .env.docker exec web open-aims-rust user:create
   ```

The [Docker guide](docs/docker.md) covers the rest: installing by hand, building on another machine, mail, the GitHub App, restoring a backup and what to look at when something fails.

```mermaid
flowchart LR
  P[HTTPS proxy] --> W[web]
  W --> D[(MySQL 8.4)]
  Q[queue] --> D
  S[scheduler] --> D
```

## Publish on each push

Optional. A push to your repository or fork updates the server by itself: it builds the image, makes a backup, updates, and goes back to the previous version if the new one does not start.

```sh
bash /opt/aims/install-webhook.sh
```

It prints what to fill in on GitHub: the address of the webhook, its secret and, for a private repository, a read-only deploy key. The repository and the branch are in `/opt/aims/deploy.env`. The tests are not run first: see [what to know](docs/docker.md#publishing-on-each-push).

## Connect an agent

The MCP server is at `/mcp` and signs in with OAuth. In Claude Code:

```sh
claude mcp add --transport http aims https://aims.example.com/mcp
```

Then `/mcp` inside Claude Code opens the browser to authorise it. Any other MCP client with OAuth uses the same address.

## Development

Built with [Laravel for Rust](https://laravel.com/rust/docs), Inertia, Vue 3, TypeScript and Tailwind CSS.

**Requirements**

- Rust 1.99 or later. On Windows, the MSVC toolchain with the Visual Studio Build Tools (C++ workload).
- The Laravel CLI. If another `laravel` binary is first on your PATH, call this one by its full path, `~/.laravel/bin/laravel`.
- Node.js (LTS) and npm.
- MySQL 8.4; never older than 8.0.19.

**Getting started**

```sh
cp .env.example .env
npm install
# create the databases open_aims_rust and open_aims_rust_test in MySQL
laravel key:generate     # writes APP_KEY to .env
laravel migrate
npm run build            # the OAuth consent page needs the built assets
cargo run -- user:create # the first account
laravel dev              # http://127.0.0.1:8000, health check at /up
```

**Checks**

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
npm run build && npm test
```

The tests use MySQL. Copy `.env.testing.example` to `.env.testing`, with an `APP_KEY` and `DATABASE_URL` pointing at `open_aims_rust_test`. The runner creates numbered copies of that database, so its user needs permission to create databases.

[GitHub Actions](.github/workflows/tests.yml) runs the same checks on `master`, on integration branches and on pull requests. `npm run types:check` and `npm run check` are known to fail and do not block; the reasons are in [framework-notes.md](docs/framework-notes.md), "Inherited frontend debt".

## Documentation

| Document | What it covers |
| --- | --- |
| [docker.md](docs/docker.md) | Installing, publishing on each push, backups and problems |
| [support-widget.md](docs/support-widget.md) | The support button for a client's application |
| [cutover.md](docs/cutover.md) | Moving from the original PHP version |
| [ui-glossary.md](docs/ui-glossary.md) | The words of the interface |
| [framework-notes.md](docs/framework-notes.md) | Framework details checked against this code, and design decisions |
| [parity.md](docs/parity.md) | How the port matches the PHP version |

## Contributing

Issues and pull requests are welcome. Read [AGENTS.md](AGENTS.md) for the conventions, and make sure the checks above pass.

## Acknowledgements

AIMS began as [open-aims](https://github.com/christianpasinrey/open-aims), written in Laravel (PHP). Much of what came later was first built in [HaTRuM's fork](https://github.com/HaTRuM/project-manager): the client portal, offers, the review flow, the support widget and the change map, among others. Both are MIT.

## License

MIT. See [LICENSE](LICENSE).
