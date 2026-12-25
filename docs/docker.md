# AIMS on one server, with Docker

Four permanent containers: the web, the queue (mail, Telegram, notices to agents, GitHub) and the task scheduler, all three from the same image, and MySQL 8.4. A fifth applies the migrations and finishes before the others start.

```mermaid
flowchart LR
  P[HTTPS proxy] -->|127.0.0.1:8000| W[web]
  W --> D[(MySQL)]
  Q[queue] --> D
  S[scheduler] --> D
  M[migrate, once] --> D
  W --- F[(storage volume)]
  Q --- F
```

## Before you start

- Docker with `docker compose` 2.24 or later and the `buildx` plugin (package `docker-buildx-plugin`).
- A domain and a proxy with HTTPS in front. The web only listens on `127.0.0.1`: without a proxy nobody reaches it from outside.
- To build on the server itself, 4 GB of free memory and 25 GB of disk. The scripts limit the build to 3.5 GB plus swap, and create 4 GB of swap in `/swapfile-aims` if the server has none. With less memory, [build the image on another machine](#building-the-image-on-another-machine).
- The scripts are for Debian and Ubuntu, with systemd and root. Anywhere else, install [by hand](#installing-by-hand).
- Once running and idle, everything together takes about 700 MB of memory, nearly all of it MySQL's.

## Installing

Replace `YOUR-USER` with the owner of the repository or fork, and the address with your own:

```sh
git clone https://github.com/YOUR-USER/open-aims-rust.git /opt/aims/source
bash /opt/aims/source/tools/deploy/install.sh https://aims.example.com
```

It builds the image, generates the keys in `/opt/aims/.env.docker`, starts AIMS and schedules a daily backup. The first build can take half an hour. Then:

1. **The proxy.** For nginx, adapt [`nginx.conf.example`](../tools/deploy/nginx.conf.example). It must send the whole domain to `http://127.0.0.1:8000` with `Host`, `X-Forwarded-For` and `X-Forwarded-Proto`, and accept uploads of 200 MB. `X-Forwarded-For` carries `$remote_addr`, not what the visitor says: the rate limits depend on it.
2. **The first account**, which asks for the password. There is no public registration; everybody else joins by invitation:

   ```sh
   cd /opt/aims && docker compose --env-file .env.docker exec web open-aims-rust user:create
   ```

3. **A copy of `/opt/aims/.env.docker` outside the server.** Without its `APP_KEY` the secrets in the database cannot be read.

In **Plesk**, which already defines `location /`, put the directives of the example in the domain's additional nginx directives inside `location ~ ^/ { … }` instead, without the `server` blocks.

## Publishing on each push

GitHub tells the server, and the server downloads the code, builds the image, makes a backup and updates. It does not use GitHub Actions.

```mermaid
flowchart LR
  G[push] -->|signed webhook| N[proxy: /_deploy]
  N --> W[aims-webhook, unprivileged]
  W -->|leaves a request| A[aims-update]
  A --> B[limited build] --> C[backup] --> U[update]
  U -->|does not start| V[back to the previous version]
```

1. Check `/opt/aims/deploy.env`: `REPO` is your repository or fork (`https://` if public, `git@github.com:` if private) and `BRANCH` the branch to publish.
2. Install the receiver. At the end it prints the exact values for the next steps:

   ```sh
   bash /opt/aims/install-webhook.sh
   ```

3. In the proxy, send `/_deploy` to `http://127.0.0.1:9811/hooks/aims`; it is in the nginx example.
4. In GitHub, *Settings → Webhooks → Add webhook*:

   | Field | Value |
   | --- | --- |
   | Payload URL | `https://aims.example.com/_deploy` |
   | Content type | `application/json` |
   | Secret | what `bash /opt/aims/webhook-secret.sh` prints |
   | Events | Just the push event |

   GitHub's first test must answer `Hook rules were not satisfied`: it is right, it is not a push.
5. Only for a private repository, *Settings → Deploy keys*: add the public key the installer prints, **without** write access.

What to know:

- **Nothing runs the tests first:** whatever reaches the branch is published if it builds and starts. Protect the branch if you need more.
- **If it does not build or start**, the previous version stays. If the new one applied migrations, the database goes back too, and what was written in those minutes is lost.
- **Log:** `/var/log/aims-deploy.log`; the build, in `/opt/aims/last-build.log`.
- **By hand:** `systemctl start aims-update`, or `bash /opt/aims/update.sh --retry` to repeat a commit that failed.
- Changes to `compose.yml` are applied on their own. Those to `tools/deploy/` are not: bring them with `bash /opt/aims/source/tools/deploy/install-webhook.sh`. New settings in `.env.docker.example` are added by hand.

## Backups

`install.sh` leaves a daily one at 04:15 in `/var/backups/aims`, which keeps the 14 most recent: the database, the `storage` volume (uploaded files and the GitHub key) and `.env.docker`. The log is `/var/log/aims-backup.log`. They are on the same server: copy them somewhere else too.

```sh
bash /opt/aims/backup.sh                                       # one now
bash /opt/aims/restore.sh /var/backups/aims/2026-12-26_041500   # replaces the current data
```

`restore.sh` asks before replacing anything and first makes a backup of what there is. `docker compose down` keeps the data; `down -v` deletes it.

## Optional services

Fill in the values in `.env.docker` and repeat `docker compose --env-file .env.docker up -d`.

- **Mail:** `MAIL_MAILER=resend`, `RESEND_API_KEY` and a sender on a domain verified in Resend. Without it no invitation is sent.
- **Sign in with GitHub:** `GITHUB_CLIENT_ID` and `GITHUB_CLIENT_SECRET` of an OAuth App whose callback is `APP_URL/gh/callback`.
- **GitHub App** (pull requests and change map): the `GITHUB_APP_*` values, and the private key in the volume:

  ```sh
  docker compose --env-file .env.docker exec -T web sh -c 'umask 077; cat > storage/keys/github-app.pem' < github-app.pem
  docker compose --env-file .env.docker up -d
  docker compose --env-file .env.docker exec web open-aims-rust changes:backfill
  ```

  The last command brings the pull requests of the last 30 days (`--days=90` for more), so that the map does not start empty.
- **Telegram:** `TELEGRAM_BOT_TOKEN`.

## Installing by hand

From a clone of the repository:

```sh
cp .env.docker.example .env.docker && chmod 600 .env.docker
docker compose --env-file .env.docker build migrate
docker run --rm open-aims-rust:latest open-aims-rust key:generate --show
```

In `.env.docker`, fill in `APP_URL` (the public address, with `https://`), `APP_KEY` (what the last command printed) and `DB_PASSWORD` (letters and numbers). The rest can wait.

```sh
docker compose --env-file .env.docker up -d
docker compose --env-file .env.docker ps
```

`web` and `db` must show as `healthy`. To update, change `APP_VERSION` for a new name, for example the date, and repeat `build migrate` and `up -d`: the previous image stays. To go back, restore the previous `APP_VERSION` and repeat `up -d`; if the new version brought migrations, restore the database from a backup too.

The backup, without the scripts:

```sh
docker compose --env-file .env.docker exec -T db sh -c \
  'MYSQL_PWD="$MYSQL_PASSWORD" mysqldump -u aims --single-transaction --no-tablespaces open_aims_rust' | gzip > aims.sql.gz
docker compose --env-file .env.docker exec -T web tar cz -C /app storage > storage.tar.gz
```

And to restore it:

```sh
docker compose --env-file .env.docker stop web queue scheduler
gunzip -c aims.sql.gz | docker compose --env-file .env.docker exec -T db sh -c \
  'MYSQL_PWD="$MYSQL_PASSWORD" mysql -u aims open_aims_rust'
docker compose --env-file .env.docker run --rm --no-deps -T web tar xz -C /app < storage.tar.gz
docker compose --env-file .env.docker up -d
```

## Building the image on another machine

```sh
docker compose --env-file .env.docker build migrate
docker save open-aims-rust:latest | gzip > open-aims-rust.tar.gz
# on the server
gunzip -c open-aims-rust.tar.gz | docker load
```

Both machines need the same type of processor. The server only needs `compose.yml` and `.env.docker`.

## Bringing the data of the PHP AIMS

The order of the day, the checks and the way back are in [cutover.md](cutover.md). Here, only how the copy is done with Docker. Rehearse it first: it can be repeated as many times as needed, and it **deletes whatever is in the new AIMS**.

On the server of the PHP AIMS (adjust user, database and folder). `--skip-tz-utc` is essential: without it the dates can end up shifted. MariaDB's `mysqldump` does not have `--set-gtid-purged`: leave it out there.

```sh
mysqldump --single-transaction --no-tablespaces --set-gtid-purged=OFF --skip-tz-utc -u USER -p DATABASE | gzip > php.sql.gz
tar czf public.tar.gz -C storage/app/public .
```

On the new one, with those two files, and `tools/copy-data.sh` and `tools/reference/audit-cross-workspace.sql` of the repository:

```sh
docker compose --env-file .env.docker stop web queue scheduler
docker compose --env-file .env.docker cp tools/copy-data.sh db:/tmp/copy-data.sh
docker compose --env-file .env.docker cp tools/reference/audit-cross-workspace.sql db:/tmp/audit.sql

docker compose --env-file .env.docker exec -T db sh -c \
  'MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -e "DROP DATABASE IF EXISTS aims_php; CREATE DATABASE aims_php"'
gunzip -c php.sql.gz | docker compose --env-file .env.docker exec -T db sh -c 'MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql aims_php'
docker compose --env-file .env.docker exec -T db sh -c \
  'DB_PASSWORD="$MYSQL_ROOT_PASSWORD" bash /tmp/copy-data.sh aims_php open_aims_rust'
docker compose --env-file .env.docker run --rm migrate
docker compose --env-file .env.docker exec -T db sh -c 'MYSQL_PWD="$MYSQL_ROOT_PASSWORD" mysql -t open_aims_rust < /tmp/audit.sql'

docker compose --env-file .env.docker run --rm --no-deps -T web tar xz -C /app/storage/app/private < public.tar.gz
docker compose --env-file .env.docker up -d
```

`migrate` must apply three migrations: they adapt the files, the colours and the state names that come from PHP. In the audit, the columns of crossed and orphan rows must be 0. When it is done, `aims_php` can be deleted.

## When something fails

| What you see | Where to look |
| --- | --- |
| `migrate` ends with an error and nothing else starts | `docker compose --env-file .env.docker logs migrate` |
| Every page gives 400 | `APP_URL` is not the domain you enter by, or the proxy does not send `Host` |
| Mail does not arrive | `logs queue`; with `MAIL_MAILER=log` it is only written there |
| Signing in does nothing, without an error | HTTPS or `X-Forwarded-Proto` is missing: the cookies only travel encrypted |
| Somebody has lost access | `exec web open-aims-rust user:password <email>` |
| GitHub's webhook gives 502 | `systemctl status aims-webhook` |
| A push does nothing | `/var/log/aims-deploy.log`, and `BRANCH` in `/opt/aims/deploy.env` |
