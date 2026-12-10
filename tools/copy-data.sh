#!/usr/bin/env bash
# Copies the rows (no schema) of a local AIMS database into an open_aims_rust* database whose
# schema the Rust migrations already built.
#
# Usage: tools/copy-data.sh <source_db> <target_db>
#
# - The source is only read: mysqldump --no-create-info --single-transaction --skip-lock-tables.
# - Framework tables are skipped (migrations, sessions, cache*, jobs*, job_batches,
#   job_batch_jobs, failed_jobs, oauth_*), as in tools/reference/schema.php.
# - Every copied table is emptied in the target first, so the copy can be re-run.
# - Foreign key checks are off only inside the import session.
# - Afterwards users.two_factor_secret, two_factor_recovery_codes and two_factor_confirmed_at
#   are set to NULL in the target.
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
connection=(--host="${DB_HOST:-127.0.0.1}" --port="${DB_PORT:-3306}" --user="${DB_USERNAME:-root}" --default-character-set=utf8mb4)

app_tables() {
    "$mysql_cmd" "${connection[@]}" --batch --skip-column-names -e "
        SELECT TABLE_NAME FROM information_schema.TABLES
        WHERE TABLE_SCHEMA = '$1' AND TABLE_TYPE = 'BASE TABLE'
          AND TABLE_NAME NOT IN ('migrations', 'sessions', 'job_batches', 'job_batch_jobs', 'failed_jobs')
          AND TABLE_NAME NOT LIKE 'cache%' AND TABLE_NAME NOT LIKE 'jobs%' AND TABLE_NAME NOT LIKE 'oauth\\_%'
        ORDER BY TABLE_NAME" | tr -d '\r'
}

mapfile -t source_tables < <(app_tables "$source_db")
mapfile -t target_tables < <(app_tables "$target_db")
if [ "${#source_tables[@]}" -eq 0 ]; then
    echo "Refusing: source database '$source_db' has no tables to copy." >&2
    exit 1
fi
if [ "${#target_tables[@]}" -eq 0 ]; then
    echo "Refusing: target database '$target_db' has no tables; run the migrations first." >&2
    exit 1
fi
missing=$(comm -23 <(printf '%s\n' "${source_tables[@]}") <(printf '%s\n' "${target_tables[@]}"))
if [ -n "$missing" ]; then
    echo "Refusing: tables in '$source_db' that '$target_db' lacks: $(echo "$missing" | tr '\n' ' ')" >&2
    exit 1
fi

echo "Copying ${#source_tables[@]} tables from $source_db to $target_db..." >&2
{
    echo "SET FOREIGN_KEY_CHECKS=0;"
    for table in "${target_tables[@]}"; do
        echo "TRUNCATE TABLE \`$table\`;"
    done
    # --complete-insert names the columns, so a source missing newer nullable columns still loads...
    "$mysqldump_cmd" "${connection[@]}" --no-create-info --single-transaction --skip-lock-tables \
        --complete-insert --hex-blob --no-tablespaces --skip-triggers --set-gtid-purged=OFF \
        "$source_db" "${source_tables[@]}"
    echo "SET FOREIGN_KEY_CHECKS=1;"
    echo "UPDATE users SET two_factor_secret = NULL, two_factor_recovery_codes = NULL, two_factor_confirmed_at = NULL;"
} | "$mysql_cmd" "${connection[@]}" "$target_db"

echo "Done." >&2
