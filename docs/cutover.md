# Cutover: from the PHP app to this one

The order of the day, with a check and a way back for each step. The reasons behind each item are in
[framework-notes.md, "Before production"](framework-notes.md#before-production); the numbers in brackets are its items.

**Nothing here has been run in production.** It was rehearsed on a development machine with a local copy of the PHP
database (see "What the rehearsal covered").

```mermaid
flowchart TD
  D[Owner's decisions] --> S[Look at the server, change nothing]
  S --> B[Build on Linux]
  B --> R[Rehearse on a fresh production copy]
  R -->|audit clean| M[Maintenance: PHP stops writing]
  R -->|audit not clean| X[Fix the data in PHP, rehearse again]
  X --> R
  M --> C[Copy database and files]
  C --> V{Private checks pass?}
  V -- yes --> P[Send the public traffic here]
  V -- no --> K[Way back: PHP again, nothing lost]
  P --> W[Watch]
  W -->|serious fault| K2[Way back: PHP again, new writes lost]
```

## 1. Decisions the owner has to take first

None of these is a bug in the port. Each keeps the PHP behaviour, or a safer default, until someone chooses.

| Decision | Today | Recommendation |
| --- | --- | --- |
| Unverified emails [11] | People without a verified email see an empty invitation inbox until they verify it. | Accept it, and tell them. |
| Page lists without a limit [25] | Views, projects and initiatives load every row. Same as PHP. | Accept it while the instance is small. |
| Row lock wait [21] | 5 seconds. | Keep it. |
| Content-Security-Policy [F] | Pages forbid framing by other sites, plugins, a foreign `<base>` and images from other sites. Scripts are not restricted. | Add a script policy in report-only mode after the cutover, not on the day. |
| HTML plans in their frame [F] | A plan may send data out with `fetch`. | Label the frame as untrusted content. |
| Deleting a project for good [23, 34] | Also deletes its plans, files and graphs; PHP left them behind. | Accept it, and tell the workspace owners. |

What people will notice, and should be told beforehand:

- Everybody signs in again.
- Two-factor authentication has to be set up again [10].
- MCP clients connect again, and personal tokens are generated again [14, 44].
- Only Claude and ChatGPT (`claude.ai`, `claude.com`, `chatgpt.com`, `chat.openai.com`) and apps on one's own machine can
  connect as MCP clients. The list is `src/config/mcp.rs`.
- Generating a personal token asks for the password first.
- Attached files are downloaded, never opened in the browser, and only by members of the workspace. Old `/storage/...`
  links stop working.
- Images from other sites inside a description or a comment are no longer shown.
- Guests can no longer delete issues or graphs, nor trash or restore projects. Only owners and admins edit or delete
  labels, change a team's settings or delete a project for good.
- Searching people to invite finds only members of one's other workspaces; anyone else is invited by exact email.
- The interface, the mails and the Telegram messages are in Spanish (`APP_LOCALE=es`), with new colours. Default state
  names and default colours change in the data too; names and colours somebody chose stay.
- The inbox starts over: it shows what others did, one row per issue, with read and unread.

## 2. Look at the server (changes nothing)

This repository does not record how production is set up. Find out before writing a single command for it:

- operating system and CPU, and whether a long-running process of our own can be installed (systemd or similar);
- MySQL version (8.0.19 or later, **not MariaDB** [8, 35]) and its strict mode [27];
- its glibc version (`ldd --version`), which decides where to build;
- the MySQL time zone that PHP's connection sees: the copy is right only if it is dumped under that same zone [9];
- what stands in front (Plesk, nginx, Cloudflare) and from which addresses it calls the app [5];
- where PHP keeps `storage/app/public`, and how much it weighs;
- which domains reach the app: GitHub's webhook, GitHub's callbacks and the MCP address must stay the same.

**Check:** every line above has an answer. **Way back:** not needed.

## 3. Build

On Linux, with the same CPU type and a glibc no newer than the server's (`ldd --version`). Built on Ubuntu 24.04 the
binary needs glibc 2.39: it would not start on Debian 12 or Ubuntu 22.04, so build on the server's own version.

```sh
npm install && npm run build
cargo build --release --locked
```

`npm ci` fails on Linux: the lockfile was written on Windows and leaves out optional packages. The assets do not depend
on the platform, so `public/build` may also be built on Windows and copied.

The server needs the binary `target/release/open-aims-rust`, plus `public/`, `resources/views/`, `lang/` and a writable
`storage/`. Migrations are inside the binary. The translations are not: without `lang/es.json` everything the server
says is in English.

**Check:** the binary starts on the server and prints its commands with `./open-aims-rust list`.
**Way back:** delete the directory.

## 4. Environment

`.env` next to the binary, readable only by the user that runs it: items 1 to 7 and 19 to 21 of "Before production",
and 41 and 42 if Telegram and the GitHub App are used. `APP_KEY` is a new one (`key:generate --show`), kept somewhere
safe: losing it locks out everyone with two-factor authentication.

Three permanent processes, or four with a separate web server:

| Process | Command | Without it |
| --- | --- | --- |
| Web | `./open-aims-rust` | Nothing works |
| Queue | `./open-aims-rust queue:work` | No invitation or password reset email leaves [17] |
| Scheduler, every minute | `./open-aims-rust schedule:run` | Expired tokens pile up [43] |

**Check:** `GET /up` answers 200 from the server itself. **Way back:** stop the processes; PHP has not been touched.

## 5. Rehearse on a fresh production copy

`tools/copy-data.sh` works only between two databases of the local server, and the target name must begin with
`open_aims_rust`. Restore a production backup beside the target, then (with Docker, the commands are in
[despliegue-docker.md](despliegue-docker.md)):

```sh
./open-aims-rust migrate --force                              # into the empty target
tools/copy-data.sh <php_copy> open_aims_rust                  # reads the source, empties and fills the target
./open-aims-rust migrate --force                              # again: three migrations adapt the copied rows
mysql open_aims_rust < tools/reference/audit-cross-workspace.sql
```

**Check:**

- both databases have the same number of rows in every table;
- the second `migrate` runs three migrations, and no row of `media` is left on the `public` disk;
- `cross_workspace_rows` and `orphan_rows` are 0 everywhere [12, 24, 32];
- the largest graphs are within the limits of item 31;
- a known issue shows the same date and time in both apps (this catches a wrong time zone);
- one real password-reset email arrives, and one real GitHub sign-in works [19, 20].

Write down how long the copy takes: that is the length of the maintenance window.

**Way back:** drop the target and repeat. If the audit is not clean, stop here.

## 6. The day

| # | Step | Check | Way back |
| --- | --- | --- | --- |
| 1 | Announce the window | | |
| 2 | Put PHP in maintenance (`php artisan down`) and stop its queue and cron | The site shows the maintenance page; the `jobs` table is empty | `php artisan up`, start queue and cron |
| 3 | Back up the PHP database and `storage/app/public` | The backup restores somewhere else | As 2 |
| 4 | Run the copy of section 5, with its second `migrate` | Equal row counts, audit at 0 | As 2: the PHP database was only read |
| 5 | Copy PHP's `storage/app/public/` into this app's **`storage/app/private/`**, with the same directory names | As many directories as rows in `media`; `storage/app/public/` stays empty | As 2 |
| 6 | Start the three processes, still private | `GET /up` is 200 | Stop them, then as 2 |
| 7 | Go through the private checks below | All of them pass | Stop them, then as 2 |
| 8 | Send the public traffic to the new app | The public address answers and a new sign-in works | Send it back to PHP, then as 2 |

**Up to step 7 the way back loses nothing. After step 8, whatever people write in the new app is lost if PHP comes
back:** there is no copy in the other direction. Agree beforehand who takes that decision and until when.

Private checks for step 7: sign in; open the board, an issue with files, a project, a cycle, the map and the settings;
download a file; create an issue and a comment, then delete them; send an invitation to an address of your own and
open its link; connect an MCP client and list issues; watch the log for errors meanwhile.

**Someone cannot sign in:** besides the reset email, `user:password <email>` on the server sets a new password and ends
that account's sessions and tokens. It asks for the password, so it never lands in the shell history.

## 7. Afterwards

- **First hour:** errors in the log, the `failed_jobs` table, GitHub's webhook deliveries, memory of the web process.
- **First day:** `oauth:prune` ran; emails keep leaving.
- **Keep PHP's database and files for a month**, stopped and read-only. Never point both apps at one database [9].

## What the rehearsal covered

On 2026-12-23, on a Windows development machine, with laravel-rust 0.5.0:

| Covered | Result |
| --- | --- |
| 56 migrations into an empty database, then `copy-data.sh` | 44 tables, 1388 rows, equal counts |
| Cross-workspace audit | 0 everywhere |
| `APP_ENV=production` with the built assets | `/up` 200; another `Host` gets 400; cookies `Secure` |
| 24 pages as the owner of a small workspace, 26 as the owner of the large one (275 issues) | No 500 and no console error; rows of the other workspace answer 404 |
| Writing | An issue title changed and read back |
| Leaked passwords, against the real service | A leaked password refused, a random one accepted |
| Release build on Ubuntu 24.04 | Built in 8 minutes with two jobs; starts, answers `/up` and stops cleanly. It needs glibc 2.39 or later |

On 2026-12-24, in Docker on the same machine: the image and every command of `despliegue-docker.md`, except those of
GitHub, Resend and Telegram. The copy of the same old data, dumped with `--skip-tz-utc` from a server in another time
zone, kept its 279 issues and their dates, with the audit at 0.

Not covered, so still open:

- **Recent data.** The local copy ends in April 2026 and has no graphs or plans: section 5 has to run on a fresh
  production copy.
- **The production server.** Nobody has looked at it from this repository.
- **Real services:** Resend, GitHub sign-in, the GitHub App and Telegram ran only against fakes.
- **Uploaded files** were not copied.
