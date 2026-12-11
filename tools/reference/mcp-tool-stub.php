<?php

declare(strict_types=1);

/*
 * Prints the contract part of an MCP tool file from the PHP fixture, so nobody types it by hand:
 *
 *   php tools/reference/mcp-tool-stub.php <tool-name> [path-to-mcp-tools-list.json]
 *
 * Output: `const DESCRIPTION: &str = "...";` and the body of `input_schema`'s `json!({ .. })`, with
 * every key in PHP's order (`description`, `items`, `type` per property; `properties`, `type`,
 * `required` at the top), as `src/modules/issues/mcp/issues_list.rs` writes them. Paste both into
 * the tool's file (recipe: docs/framework-notes.md, "MCP tools (Task 10)", step 1) and run
 * `cargo fmt`. Reads only the fixture; needs no database and no PHP app.
 */

$tool = $argv[1] ?? null;
$file = $argv[2] ?? dirname(__DIR__, 2).'/tests/fixtures/php/mcp-tools-list.json';
if ($tool === null || ! is_file($file)) {
    fwrite(STDERR, "Usage: php mcp-tool-stub.php <tool-name> [mcp-tools-list.json]\n");
    exit(2);
}

$list = json_decode((string) file_get_contents($file), false, 512, JSON_THROW_ON_ERROR);
$found = null;
foreach ($list->tools as $candidate) {
    if ($candidate->name === $tool) {
        $found = $candidate;
    }
}
if ($found === null) {
    $names = implode(', ', array_map(static fn (object $t): string => $t->name, $list->tools));
    fwrite(STDERR, "No tool named {$tool}. Known: {$names}\n");
    exit(1);
}

const WIDTH = 100;

/** A Rust string literal; long text is wrapped after spaces with `\` continuations. */
function rust_string(string $text, int $indent, int $first): string
{
    $escaped = str_replace(['\\', '"', "\n", "\r", "\t"], ['\\\\', '\\"', '\\n', '\\r', '\\t'], $text);
    $room = max(WIDTH - $first - 2, 30);
    if (mb_strlen($escaped) <= $room) {
        return '"'.$escaped.'"';
    }
    $lines = [];
    $current = '';
    foreach (preg_split('/(?<= )/', $escaped) ?: [] as $word) {
        $limit = $lines === [] ? $room : max(WIDTH - $indent - 5 - 3, 30);
        if ($current !== '' && mb_strlen($current.$word) > $limit) {
            $lines[] = $current;
            $current = '';
        }
        $current .= $word;
    }
    $lines[] = $current;
    $pad = str_repeat(' ', $indent + 5);

    return '"'.implode("\\\n".$pad, $lines).'"';
}

function is_leaf(mixed $value): bool
{
    return ! ($value instanceof stdClass) && ! is_array($value);
}

function scalar(mixed $value): string
{
    return match (true) {
        $value === null => 'null',
        is_bool($value) => $value ? 'true' : 'false',
        is_int($value) => (string) $value,
        is_float($value) => rtrim(rtrim(sprintf('%.14F', $value), '0'), '.'),
        default => rust_string((string) $value, 0, 0),
    };
}

/** The value as one line, when it holds no containers but flat arrays and one-level objects. */
function inline(mixed $value): ?string
{
    if (is_leaf($value)) {
        $text = scalar($value);

        return str_contains($text, "\\\n") ? null : $text;
    }
    if (is_array($value)) {
        $parts = array_map(inline(...), $value);

        return in_array(null, $parts, true) ? null : '['.implode(', ', $parts).']';
    }
    $parts = [];
    foreach (get_object_vars($value) as $key => $item) {
        $text = inline($item);
        if ($text === null) {
            return null;
        }
        $parts[] = '"'.$key.'": '.$text;
    }

    return $parts === [] ? '{}' : '{ '.implode(', ', $parts).' }';
}

function render(mixed $value, int $indent): string
{
    $pad = str_repeat(' ', $indent);
    if (is_leaf($value)) {
        return is_string($value) ? rust_string($value, $indent, $indent) : scalar($value);
    }
    if (is_array($value)) {
        $one = inline($value);
        if ($one !== null && $indent + mb_strlen($one) < WIDTH) {
            return $one;
        }
        $out = "[\n";
        foreach ($value as $item) {
            $out .= $pad.'    '.render($item, $indent + 4).",\n";
        }

        return $out.$pad.']';
    }
    $one = inline($value);
    if ($one !== null && $indent + mb_strlen($one) < WIDTH) {
        return $one;
    }
    $out = "{\n";
    foreach (get_object_vars($value) as $key => $item) {
        $prefix = $pad.'    "'.$key.'": ';
        $out .= $prefix.(is_leaf($item) && is_string($item)
            ? rust_string($item, $indent + 4, mb_strlen($prefix))
            : render($item, $indent + 4)).",\n";
    }

    return $out.$pad.'}';
}

echo 'const DESCRIPTION: &str = '.rust_string($found->description, 0, mb_strlen('const DESCRIPTION: &str = ')).";\n\n";
echo 'json!('.render($found->inputSchema, 0).")\n";
