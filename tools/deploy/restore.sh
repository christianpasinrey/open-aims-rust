#!/usr/bin/env bash
# Takes AIMS back to a backup. It REPLACES the current data, after making a backup of it.
# Usage: bash restore.sh /var/backups/aims/DATE
set -euo pipefail
cd "$(dirname "$0")"
backup=${1:?The folder of the backup is missing, for example /var/backups/aims/2026-12-26_041500}
dc() { docker compose ${PROJECT:+-p "$PROJECT"} --env-file .env.docker "$@"; }
gzip -t "$backup/db.sql.gz" "$backup/files.tar.gz"
zcat "$backup/db.sql.gz" | tail -1 | grep -q 'Dump completed'
[ "$(grep '^APP_KEY=' "$backup/env.docker")" = "$(grep '^APP_KEY=' .env.docker)" ] || { echo "The backup has another APP_KEY: recover its env.docker first." >&2; exit 1; }

read -rp "The current data will be replaced with $backup. Type YES to go on: " answer
[ "$answer" = YES ] || { echo "Nothing has changed."; exit 1; }

dc stop web queue scheduler
KEEP_ALL=1 bash ./backup.sh
trap 'echo "FAILED: AIMS is stopped. What there was is in the most recent backup." >&2' ERR
dc exec -T db sh -c 'MYSQL_PWD="$MYSQL_ROOT_PASSWORD" exec mysql -e "DROP DATABASE open_aims_rust; CREATE DATABASE open_aims_rust CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci"'
gunzip -c "$backup/db.sql.gz" | dc exec -T db sh -c 'MYSQL_PWD="$MYSQL_ROOT_PASSWORD" exec mysql --default-character-set=utf8mb4 open_aims_rust'
dc run --rm --no-deps -T web tar xz -C /app < "$backup/files.tar.gz"
dc up -d
echo "Restored from $backup"
