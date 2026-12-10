<?php

declare(strict_types=1);

/*
 * Dumps the MySQL schema of the PHP reference app's database to JSON.
 *
 * Usage: php tools/reference/dump-schema.php <database> [output-file]
 *
 * Connection settings come from DB_HOST, DB_PORT, DB_USERNAME and DB_PASSWORD
 * (defaults: 127.0.0.1, 3306, root, empty). The PHP app is not needed: this is
 * plain PDO against information_schema.
 */

require __DIR__.'/schema.php';

$database = $argv[1] ?? null;
if ($database === null || $database === '') {
    fwrite(STDERR, "Usage: php dump-schema.php <database> [output-file]\n");
    exit(1);
}
$output = $argv[2] ?? dirname(__DIR__, 2).'/tests/fixtures/php/schema.json';

$schema = schema_dump(schema_connect(), $database);

file_put_contents(
    $output,
    json_encode($schema, JSON_PRETTY_PRINT | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES)."\n",
);
fwrite(STDERR, sprintf("schema: %d tables -> %s\n", count($schema), $output));
