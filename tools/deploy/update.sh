#!/usr/bin/env bash
# Publishes the last commit of the branch in deploy.env: downloads it, builds the image, makes a backup and updates.
# If the new version does not start, it goes back to the previous one. --retry repeats a commit that already failed.
set -euo pipefail
cd "$(dirname "$0")"
. ./deploy.env
SOURCE=$PWD/source
export BACKUP_DIR=${DEPLOY_BACKUP_DIR:-/var/backups/aims-deploys}
export GIT_SSH_COMMAND='ssh -i /root/.ssh/aims_deploy -o IdentitiesOnly=yes -o UserKnownHostsFile=/opt/aims/github_known_hosts'

exec 8> .updating
flock -n 8 || { echo "An update is already running."; exit 0; }
say() { echo "$(date '+%F %T') $*"; }
dc() { docker compose ${PROJECT:+-p "$PROJECT"} --env-file .env.docker "$@"; }
value() { sed -n "s/^$1=//p" .env.docker; }
set_version() { sed -i "s|^APP_VERSION=.*|APP_VERSION=$1|" .env.docker; }
migrations() { dc exec -T db sh -c 'MYSQL_PWD="$MYSQL_ROOT_PASSWORD" exec mysql -Ne "SELECT migration FROM open_aims_rust.migrations ORDER BY migration"'; }

start() {
  dc up -d || return 1
  local host; host=$(value APP_URL); host=${host#*://}
  for _ in $(seq "${ATTEMPTS:-45}"); do
    [ "$(dc exec -T web curl -s -o /dev/null -w '%{http_code}' -H "Host: $host" -H 'X-Forwarded-Proto: https' http://127.0.0.1:8000/login 2>/dev/null)" = 200 ] &&
      [ "$(dc ps --status running --services | grep -cE '^(web|queue|scheduler)$')" = 3 ] && return 0
    sleep 2
  done
  return 1
}

git -C "$SOURCE" remote set-url origin "$REPO"
git -C "$SOURCE" fetch -q --depth 1 origin "refs/heads/$BRANCH"
commit=$(git -C "$SOURCE" rev-parse FETCH_HEAD)
new=${commit:0:12}
previous=$(value APP_VERSION)
if [ "$new" = "$previous" ]; then say "$new is already running."; exit 0; fi
if [ "${1:-}" != --retry ] && [ "$(cat .failed 2>/dev/null)" = "$new" ]; then say "$new already failed before."; exit 0; fi

# A push that arrives meanwhile does not start another update: it is looked for at the end.
check_newer() {
  local latest
  latest=$(git -C "$SOURCE" ls-remote origin "refs/heads/$BRANCH" | cut -c1-12) || true
  if [ -n "$latest" ] && [ "$latest" != "$new" ]; then say "There is a newer commit: $latest"; exec bash "$0"; fi
}
fail() { trap - ERR; echo "$new" > .failed; say "ERROR: $1 $previous is still running."; check_newer; exit 1; }

say "== $new: $(git -C "$SOURCE" log -1 --format=%s FETCH_HEAD)"
trap 'fail "it could not be prepared."' ERR
git -C "$SOURCE" checkout -q -f --detach FETCH_HEAD
git -C "$SOURCE" clean -fdxq
say "Building"
# The logs can carry links and tokens of mails: only root reads them.
touch last-build.log last-failure.log
chmod 600 last-build.log last-failure.log
bash ./build.sh "$new" > last-build.log 2>&1 || fail "it does not build; see /opt/aims/last-build.log."

bash ./backup.sh
backup=$(find "$BACKUP_DIR" -mindepth 1 -maxdepth 1 -type d -name '20*' | sort | tail -1)
before=$(migrations)
trap - ERR

say "Updating $previous -> $new"
cp compose.yml .compose.previous
cp "$SOURCE/compose.yml" compose.yml
set_version "$new"
if ! start; then
  say "The new version does not start: going back to $previous"
  dc logs --tail 40 migrate web > last-failure.log 2>&1 || true
  # A migration that fails halfway leaves tables changed and is not in the list of migrations.
  migrate_exit=$(dc ps -a --format '{{.ExitCode}}' migrate) || true
  cp .compose.previous compose.yml
  set_version "$previous"
  # Migrations are not undone on their own: if the new version touched the database, it goes back too.
  if [ "$migrate_exit" != 0 ] || [ "$(migrations)" != "$before" ]; then echo YES | bash ./restore.sh "$backup"; fi
  start || { echo "$new" > .failed; say "SERIOUS: $previous does not start either. Backup: $backup"; exit 1; }
  fail "it does not start; see /opt/aims/last-failure.log."
fi

rm -f .failed
say "OK: $new is running"
# The three most recent images stay, to be able to go back.
docker images open-aims-rust --format '{{.CreatedAt}}|{{.Tag}}' | sort -r | cut -d'|' -f2 | { grep -vxF -e "$new" -e "$previous" || true; } | tail -n +2 |
  while read -r old; do docker image rm "open-aims-rust:$old" > /dev/null || true; done
docker buildx prune --builder aims -f --max-used-space 15GB > /dev/null || true
check_newer
