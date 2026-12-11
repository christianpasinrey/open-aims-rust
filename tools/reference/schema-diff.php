<?php

declare(strict_types=1);

/*
 * Compares a database's schema with the PHP reference (tests/fixtures/php/schema.json).
 *
 * Usage: php tools/reference/schema-diff.php <database> [schema.json]
 *
 * Dumps <database> with the same logic as dump-schema.php and lists every table, column,
 * index and foreign key that is missing, extra or different, including column order.
 * Exits 0 when the schemas match, 1 when they differ, 2 on usage errors.
 *
 * Connection settings come from DB_HOST, DB_PORT, DB_USERNAME and DB_PASSWORD
 * (defaults: 127.0.0.1, 3306, root, empty).
 */

require __DIR__.'/schema.php';

$database = $argv[1] ?? null;
if ($database === null || $database === '') {
    fwrite(STDERR, "Usage: php schema-diff.php <database> [schema.json]\n");
    exit(2);
}
$referencePath = $argv[2] ?? dirname(__DIR__, 2).'/tests/fixtures/php/schema.json';
$expected = json_decode((string) file_get_contents($referencePath), true, flags: JSON_THROW_ON_ERROR);
$actual = schema_dump(schema_connect(), $database);

$differences = schema_differences($expected, $actual);

foreach ($differences as $difference) {
    echo $difference, "\n";
}
if ($differences === []) {
    printf("schema of %s matches %s (%d tables)\n", $database, basename($referencePath), count($expected));
    exit(0);
}
printf("%d difference(s) between %s and %s\n", count($differences), $database, basename($referencePath));
exit(1);

/** @return list<string> */
function schema_differences(array $expected, array $actual): array
{
    $out = [];
    foreach ($expected as $table => $definition) {
        if (! array_key_exists($table, $actual)) {
            $out[] = "table {$table}: missing";

            continue;
        }
        array_push($out, ...table_differences($table, $definition, $actual[$table]));
    }
    foreach (array_diff_key($actual, $expected) as $table => $_) {
        $out[] = "table {$table}: extra";
    }

    return $out;
}

/** @return list<string> */
function table_differences(string $table, array $expected, array $actual): array
{
    $out = [];
    foreach (['columns' => 'column', 'indexes' => 'index', 'foreign_keys' => 'foreign key'] as $key => $kind) {
        $want = array_column($expected[$key], null, 'name');
        $have = array_column($actual[$key], null, 'name');
        foreach ($want as $name => $definition) {
            if (! array_key_exists($name, $have)) {
                $out[] = "table {$table}: {$kind} {$name} missing (want ".describe($definition).')';
            } elseif ($have[$name] !== $definition) {
                $out[] = "table {$table}: {$kind} {$name} differs: want ".describe($definition).', have '.describe($have[$name]);
            }
        }
        foreach (array_diff_key($have, $want) as $name => $definition) {
            $out[] = "table {$table}: {$kind} {$name} extra (".describe($definition).')';
        }
    }

    $wantOrder = array_column($expected['columns'], 'name');
    $haveOrder = array_column($actual['columns'], 'name');
    $common = array_values(array_intersect($wantOrder, $haveOrder));
    if ($common !== array_values(array_intersect($haveOrder, $wantOrder))) {
        $out[] = "table {$table}: column order differs: want ".implode(',', $wantOrder).'; have '.implode(',', $haveOrder);
    }

    return $out;
}

function describe(array $definition): string
{
    unset($definition['name']);

    return json_encode($definition, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE);
}
