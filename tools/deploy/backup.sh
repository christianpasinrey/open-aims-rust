#!/usr/bin/env bash
# Backup of AIMS: database, files and keys. Keeps the 14 most recent.
set -euo pipefail
cd "$(dirname "$0")"
BACKUP_DIR=${BACKUP_DIR:-/var/backups/aims}
umask 077
mkdir -p "$BACKUP_DIR"
exec 9> "$BACKUP_DIR/.running"
flock -n 9 || { echo "$(date '+%F %T') ERROR: another backup is running" >&2; exit 1; }
dc() { docker compose ${PROJECT:+-p "$PROJECT"} --env-file .env.docker "$@"; }

name=$(date +%Y-%m-%d_%H%M%S)
tmp="$BACKUP_DIR/.incomplete"
trap 'echo "$(date "+%F %T") ERROR: the backup failed; the previous ones are intact" >&2' ERR
rm -rf "$tmp"; mkdir "$tmp"

dc exec -T db sh -c 'MYSQL_PWD="$MYSQL_ROOT_PASSWORD" exec mysqldump --single-transaction --no-tablespaces --set-gtid-purged=OFF --default-character-set=utf8mb4 open_aims_rust' | gzip > "$tmp/db.sql.gz"
zcat "$tmp/db.sql.gz" | tail -1 | grep -q 'Dump completed'
dc run --rm --no-deps -T web tar cz -C /app storage > "$tmp/files.tar.gz" 2> "$tmp/err" || { cat "$tmp/err" >&2; false; }
rm "$tmp/err"
gzip -t "$tmp/files.tar.gz"
cp .env.docker "$tmp/env.docker"

mv "$tmp" "$BACKUP_DIR/$name"
# The 14 most recent always stay, whatever their date. Old ones go only once today's is complete.
# restore.sh sets KEEP_ALL: the one it is about to restore may be the oldest.
[ -n "${KEEP_ALL:-}" ] || find "$BACKUP_DIR" -mindepth 1 -maxdepth 1 -type d -name '20??-??-??_??????' | sort | head -n -14 | while read -r old; do rm -rf "$old"; done
echo "$(date '+%F %T') OK $BACKUP_DIR/$name ($(du -sh "$BACKUP_DIR/$name" | cut -f1))"
