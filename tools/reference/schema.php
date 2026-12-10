<?php

declare(strict_types=1);

/*
 * Shared by dump-schema.php and schema-diff.php: reads a MySQL database's schema from
 * information_schema into the shape of tests/fixtures/php/schema.json.
 *
 * Connection settings come from DB_HOST, DB_PORT, DB_USERNAME and DB_PASSWORD
 * (defaults: 127.0.0.1, 3306, root, empty).
 */

function schema_connect(): PDO
{
    $host = getenv('DB_HOST') ?: '127.0.0.1';
    $port = getenv('DB_PORT') ?: '3306';
    $user = getenv('DB_USERNAME') ?: 'root';
    $pass = getenv('DB_PASSWORD') !== false ? getenv('DB_PASSWORD') : '';

    return new PDO("mysql:host={$host};port={$port};dbname=information_schema;charset=utf8mb4", $user, $pass, [
        PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION,
        PDO::ATTR_DEFAULT_FETCH_MODE => PDO::FETCH_ASSOC,
    ]);
}

/** Framework plumbing, not app schema: PHP tables the Rust port does not mirror, and Rust's own (job_batch_jobs). Keep in sync with tests/schema.rs and tools/copy-data.sh. */
function schema_is_excluded(string $table): bool
{
    return in_array($table, ['migrations', 'sessions', 'job_batches', 'job_batch_jobs', 'failed_jobs'], true)
        || str_starts_with($table, 'cache')
        || str_starts_with($table, 'jobs')
        || str_starts_with($table, 'oauth_');
}

/**
 * @return array<string, array{columns: list<array>, indexes: list<array>, foreign_keys: list<array>}>
 */
function schema_dump(PDO $pdo, string $database): array
{
    $query = static function (string $sql, array $params) use ($pdo): array {
        $stmt = $pdo->prepare($sql);
        $stmt->execute($params);

        return $stmt->fetchAll();
    };

    $tables = array_column($query(
        "SELECT TABLE_NAME AS n FROM TABLES WHERE TABLE_SCHEMA = ? AND TABLE_TYPE = 'BASE TABLE' ORDER BY TABLE_NAME",
        [$database],
    ), 'n');

    $schema = [];
    foreach ($tables as $table) {
        if (schema_is_excluded($table)) {
            continue;
        }

        $columns = [];
        foreach ($query(
            'SELECT COLUMN_NAME, COLUMN_TYPE, IS_NULLABLE, COLUMN_DEFAULT, EXTRA FROM COLUMNS
             WHERE TABLE_SCHEMA = ? AND TABLE_NAME = ? ORDER BY ORDINAL_POSITION',
            [$database, $table],
        ) as $c) {
            $columns[] = [
                'name' => $c['COLUMN_NAME'],
                'type' => $c['COLUMN_TYPE'],
                'nullable' => $c['IS_NULLABLE'] === 'YES',
                'default' => $c['COLUMN_DEFAULT'],
                'extra' => $c['EXTRA'],
            ];
        }

        $indexes = [];
        foreach ($query(
            'SELECT INDEX_NAME, NON_UNIQUE, COLUMN_NAME, SEQ_IN_INDEX FROM STATISTICS
             WHERE TABLE_SCHEMA = ? AND TABLE_NAME = ? ORDER BY INDEX_NAME, SEQ_IN_INDEX',
            [$database, $table],
        ) as $i) {
            $name = $i['INDEX_NAME'];
            $indexes[$name] ??= ['name' => $name, 'unique' => (int) $i['NON_UNIQUE'] === 0, 'columns' => []];
            $indexes[$name]['columns'][] = $i['COLUMN_NAME'];
        }

        $foreignKeys = [];
        foreach ($query(
            'SELECT k.CONSTRAINT_NAME, k.COLUMN_NAME, k.REFERENCED_TABLE_NAME, k.REFERENCED_COLUMN_NAME,
                    r.UPDATE_RULE, r.DELETE_RULE
             FROM KEY_COLUMN_USAGE k
             JOIN REFERENTIAL_CONSTRAINTS r
               ON r.CONSTRAINT_SCHEMA = k.CONSTRAINT_SCHEMA AND r.CONSTRAINT_NAME = k.CONSTRAINT_NAME
              AND r.TABLE_NAME = k.TABLE_NAME
             WHERE k.TABLE_SCHEMA = ? AND k.TABLE_NAME = ? AND k.REFERENCED_TABLE_NAME IS NOT NULL
             ORDER BY k.CONSTRAINT_NAME, k.ORDINAL_POSITION',
            [$database, $table],
        ) as $f) {
            $name = $f['CONSTRAINT_NAME'];
            $foreignKeys[$name] ??= [
                'name' => $name,
                'columns' => [],
                'references_table' => $f['REFERENCED_TABLE_NAME'],
                'references_columns' => [],
                'on_update' => $f['UPDATE_RULE'],
                'on_delete' => $f['DELETE_RULE'],
            ];
            $foreignKeys[$name]['columns'][] = $f['COLUMN_NAME'];
            $foreignKeys[$name]['references_columns'][] = $f['REFERENCED_COLUMN_NAME'];
        }

        $schema[$table] = [
            'columns' => $columns,
            'indexes' => array_values($indexes),
            'foreign_keys' => array_values($foreignKeys),
        ];
    }

    return $schema;
}
