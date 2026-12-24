#!/usr/bin/env bash
# Copies the rows (no schema) of a local AIMS database into an open_aims_rust* database whose
# schema the Rust migrations already built.
#
# Usage: tools/copy-data.sh <source_db> <target_db>
#
# NEVER POINT THE PHP APP AND THE RUST APP AT THE SAME DATABASE; cut over by copy, with this script.
# Shared, they break four ways: the two-factor columns are unreadable across the apps (different
# encrypters), timestamp instants differ by the server's UTC offset (PHP stores shifted instants, the
# Rust app reads true UTC), the oauth_* tables have a different schema from Passport's, and the
# reset-token expiry would be judged against the wrong instant.
#
# - Both names must match ^[A-Za-z0-9_]+$; the target must start with open_aims_rust and differ
#   from the source; the server must be local (DB_HOST 127.0.0.1 or localhost).
# - The source is only read: mysqldump --no-create-info --single-transaction --skip-lock-tables.
# - Framework tables are skipped (keep in sync with tools/reference/schema.php and tests/schema.rs).
# - The dump is written to a temporary file first, so a failed dump leaves the target untouched.
# - Every copied table is emptied in the target before loading, so the copy can be re-run.
# - Foreign key checks are off only inside the import session.
# - Afterwards users.two_factor_secret, two_factor_recovery_codes and two_factor_confirmed_at
#   are set to NULL in the target.
# - The migrations that change rows, not the schema, already ran on the empty target. They are left
#   pending again: run `migrate` after the copy.
# - Time zone: the PHP app (app timezone UTC, no DB session zone) writes UTC wall-clock text that
#   MySQL reads in the server's default zone, so its `timestamp` instants are shifted by that offset.
#   Dumping with --skip-tz-utc under the server default renders the text PHP wrote; loading it under
#   time_zone '+00:00' stores the true UTC instants the Rust app reads. `datetime` is copied as is.
#
# Connection: DB_HOST, DB_PORT, DB_USERNAME, DB_PASSWORD (defaults 127.0.0.1, 3306, root, empty).
# Client binaries: $MYSQL_BIN/mysql and $MYSQL_BIN/mysqldump when MYSQL_BIN is set, else PATH.
set -euo pipefail

if [ "$#" -ne 2 ]; then
    echo "Usage: $0 <source_db> <target_db>" >&2
    exit 2
fi
source_db=$1
target_db=$2

for name in "$source_db" "$target_db"; do
    if [[ ! "$name" =~ ^[A-Za-z0-9_]+$ ]]; then
        echo "Refusing: database name '$name' must match ^[A-Za-z0-9_]+\$." >&2
        exit 1
    fi
done
case "$target_db" in
    open_aims_rust*) ;;
    *)
        echo "Refusing: target database '$target_db' does not start with open_aims_rust." >&2
        exit 1
        ;;
esac
if [ "$source_db" = "$target_db" ]; then
    echo "Refusing: source and target are the same database ('$source_db')." >&2
    exit 1
fi
db_host=${DB_HOST:-127.0.0.1}
case "$db_host" in
    127.0.0.1 | localhost) ;;
    *)
        echo "Refusing: DB_HOST '$db_host' is not local (127.0.0.1 or localhost)." >&2
        exit 1
        ;;
esac

bin_dir=${MYSQL_BIN:-}
mysql_cmd=${bin_dir:+$bin_dir/}mysql
mysqldump_cmd=${bin_dir:+$bin_dir/}mysqldump
for cmd in "$mysql_cmd" "$mysqldump_cmd"; do
    if ! command -v "$cmd" > /dev/null 2>&1; then
        echo "Cannot find '$cmd'. Set MYSQL_BIN to the directory holding mysql and mysqldump." >&2
        exit 1
    fi
done

export MYSQL_PWD=${DB_PASSWORD:-}
connection=(--host="$db_host" --port="${DB_PORT:-3306}" --user="${DB_USERNAME:-root}" --default-character-set=utf8mb4)

# Same exclusions as tools/reference/schema.php and tests/schema.rs.
app_tables() {
    "$mysql_cmd" "${connection[@]}" --batch --skip-column-names -e "
        SELECT TABLE_NAME FROM information_schema.TABLES
        WHERE TABLE_SCHEMA = '$1' AND TABLE_TYPE = 'BASE TABLE'
          AND TABLE_NAME NOT IN ('migrations', 'sessions', 'job_batches', 'job_batch_jobs', 'failed_jobs')
          AND TABLE_NAME NOT LIKE 'cache%' AND TABLE_NAME NOT LIKE 'jobs%' AND TABLE_NAME NOT LIKE 'oauth\\_%'
        ORDER BY TABLE_NAME" | tr -d '\r'
}

if ! source_list=$(app_tables "$source_db"); then
    echo "Cannot list the tables of '$source_db' (see the mysql error above)." >&2
    exit 1
fi
if ! target_list=$(app_tables "$target_db"); then
    echo "Cannot list the tables of '$target_db' (see the mysql error above)." >&2
    exit 1
fi
mapfile -t source_tables <<< "$source_list"
mapfile -t target_tables <<< "$target_list"
if [ -z "$source_list" ]; then
    echo "Refusing: source database '$source_db' has no tables to copy." >&2
    exit 1
fi
if [ -z "$target_list" ]; then
    echo "Refusing: target database '$target_db' has no tables; run the migrations first." >&2
    exit 1
fi
missing=$(comm -23 <(printf '%s\n' "${source_tables[@]}") <(printf '%s\n' "${target_tables[@]}"))
if [ -n "$missing" ]; then
    echo "Refusing: tables in '$source_db' that '$target_db' lacks: $(echo "$missing" | tr '\n' ' ')" >&2
    exit 1
fi

dump=$(mktemp)
trap 'rm -f "$dump"' EXIT

echo "Dumping ${#source_tables[@]} tables from $source_db..." >&2
# --complete-insert names the columns, so rows from a source that lacks newer nullable columns still load.
if ! "$mysqldump_cmd" "${connection[@]}" --no-create-info --single-transaction --skip-lock-tables \
    --complete-insert --hex-blob --no-tablespaces --skip-triggers --set-gtid-purged=OFF --skip-tz-utc \
    -- "$source_db" "${source_tables[@]}" > "$dump"; then
    echo "mysqldump failed; '$target_db' was not changed." >&2
    exit 1
fi

echo "Loading into $target_db..." >&2
if ! {
    echo "SET FOREIGN_KEY_CHECKS=0;"
    echo "SET time_zone = '+00:00';"
    for table in "${target_tables[@]}"; do
        echo "TRUNCATE TABLE \`$table\`;"
    done
    cat "$dump"
    echo "SET FOREIGN_KEY_CHECKS=1;"
    echo "DELETE FROM migrations WHERE migration IN ('2026_12_23_170000_media_make_attachments_private', '2026_12_23_180000_apply_warm_palette_to_default_colors', '2026_12_23_180100_teams_rename_default_workflow_states_to_spanish');"
    echo "UPDATE users SET two_factor_secret = NULL, two_factor_recovery_codes = NULL, two_factor_confirmed_at = NULL;"
} | "$mysql_cmd" "${connection[@]}" --database="$target_db"; then
    echo "Import failed after the target tables were emptied: '$target_db' is now INCOMPLETE. Fix the error above and run the copy again." >&2
    exit 1
fi

echo "Done. Now run the migrations: they adapt the copied rows." >&2
