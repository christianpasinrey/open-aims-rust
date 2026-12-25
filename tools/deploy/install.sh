#!/usr/bin/env bash
# First installation of AIMS on a server with Docker. As root:
#   git clone https://github.com/YOUR-USER/open-aims-rust.git /opt/aims/source
#   bash /opt/aims/source/tools/deploy/install.sh https://aims.example.com
set -euo pipefail
url=${1:-}; url=${url%/}
[[ "$url" =~ ^https://[A-Za-z0-9.-]+$ ]] || { echo "Usage: bash install.sh https://aims.example.com" >&2; exit 1; }
[ "$(id -u)" = 0 ] || { echo "Run it as root." >&2; exit 1; }
cd /opt/aims
[ -d source/.git ] || { echo "The code must be cloned in /opt/aims/source." >&2; exit 1; }
[ ! -e .env.docker ] || { echo "AIMS is already installed here: to update it, bash /opt/aims/update.sh" >&2; exit 1; }
# A database from before has another password, and its secrets another APP_KEY.
! docker volume inspect "${PROJECT:-aims}_db" > /dev/null 2>&1 || { echo "There is already a database of another AIMS (volume ${PROJECT:-aims}_db). Nothing has changed." >&2; exit 1; }
dc() { docker compose ${PROJECT:+-p "$PROJECT"} --env-file .env.docker "$@"; }

bash source/tools/deploy/sync-scripts.sh
cp source/compose.yml .
version=$(git -C source rev-parse --short=12 HEAD)
echo "Building the image. The first time can take half an hour; follow it with: tail -f /opt/aims/last-build.log"
bash ./build.sh "$version" > last-build.log 2>&1 || { tail -n 20 last-build.log >&2; echo "The build failed." >&2; exit 1; }

( umask 077
  # Through stdin: arguments are visible to every user of the server.
  sed -f /dev/stdin source/.env.docker.example > .env.docker <<END
s|^APP_VERSION=.*|APP_VERSION=$version|
s|^APP_PORT=.*|APP_PORT=${APP_PORT:-8000}|
s|^APP_URL=.*|APP_URL=$url|
s|^APP_KEY=.*|APP_KEY=base64:$(openssl rand -base64 32)|
s|^DB_PASSWORD=.*|DB_PASSWORD=$(openssl rand -hex 24)|
END
)
dc up -d
for _ in $(seq 45); do dc exec -T web curl -fsS -o /dev/null http://127.0.0.1:8000/up 2> /dev/null && break; sleep 2; done
dc exec -T web curl -fsS -o /dev/null http://127.0.0.1:8000/up || { echo "AIMS does not start: cd /opt/aims && docker compose --env-file .env.docker logs" >&2; exit 1; }
install -m 644 aims-backup /etc/cron.d/aims-backup

cat <<END

INSTALLED. AIMS listens on http://127.0.0.1:${APP_PORT:-8000}, inside this server only. Still to do:
  1. The HTTPS proxy for $url: there is an example in /opt/aims/nginx.conf.example
  2. Your account:  cd /opt/aims && docker compose --env-file .env.docker exec web open-aims-rust user:create
  3. Optional, publish on each push:  bash /opt/aims/install-webhook.sh
Keep a copy of /opt/aims/.env.docker outside this server: without its APP_KEY the secrets in the database cannot be read.
END
