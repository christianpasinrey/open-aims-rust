<?php

declare(strict_types=1);

/*
 * Dumps the reference fixtures of the PHP app (the contract the Rust port must match).
 *
 * Usage: php tools/reference/dump-contract.php [path-to-php-app] [output-dir]
 *
 *   path-to-php-app  defaults to ../dermolinear relative to this repository
 *   output-dir       defaults to tests/fixtures/php in this repository
 *
 * The database is chosen ONLY through the process environment (DB_DATABASE must be
 * `aims_reference`, or `aims_reference_<suffix>` so that parallel runs don't share one; the
 * script refuses anything else because it runs migrate:fresh).
 * DB_HOST / DB_PORT / DB_USERNAME / DB_PASSWORD are read from the environment and,
 * when absent, from the PHP app's own .env (read-only). Nothing is written inside
 * the PHP app: its storage path is redirected to a temporary directory.
 *
 * Everything is driven in-process: the HTTP kernel of the PHP app handles real
 * requests (POST /mcp with a Passport-authenticated user, GET /issues and GET /login
 * with X-Inertia, the OAuth discovery documents and dynamic registration).
 */

use Illuminate\Contracts\Console\Kernel as ConsoleKernel;
use Illuminate\Contracts\Http\Kernel as HttpKernel;
use Illuminate\Http\Request;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\Hash;
use Symfony\Component\HttpFoundation\Response as HttpResponse;

$repoRoot = dirname(__DIR__, 2);
$appPath = realpath($argv[1] ?? $repoRoot.'/../dermolinear');
$outDir = $argv[2] ?? $repoRoot.'/tests/fixtures/php';

if ($appPath === false || ! is_file($appPath.'/bootstrap/app.php')) {
    fwrite(STDERR, "PHP app not found. Usage: php dump-contract.php [path-to-php-app] [output-dir]\n");
    exit(1);
}
if (! is_dir($outDir) && ! mkdir($outDir, 0777, true)) {
    fwrite(STDERR, "Cannot create output dir {$outDir}\n");
    exit(1);
}

const BASE_URL = 'http://localhost';

// ---------------------------------------------------------------------------
// Environment: real process env vars override the app's .env.
// ---------------------------------------------------------------------------
$setEnv = static function (string $key, string $value): void {
    putenv("{$key}={$value}");
    $_ENV[$key] = $value;
    $_SERVER[$key] = $value;
};

$referenceDatabase = getenv('DB_DATABASE') ?: '';
if (preg_match('/^aims_reference(_[a-z0-9]+)?$/', $referenceDatabase) !== 1) {
    fwrite(STDERR, "Refusing to run: DB_DATABASE must be set to aims_reference (or aims_reference_<suffix>) in the process environment.\n");
    exit(1);
}

$storage = sys_get_temp_dir().DIRECTORY_SEPARATOR.'aims-reference-storage';
foreach (['framework/views', 'framework/cache', 'framework/sessions', 'logs', 'app'] as $dir) {
    if (! is_dir("{$storage}/{$dir}")) {
        mkdir("{$storage}/{$dir}", 0777, true);
    }
}

foreach ([
    'APP_ENV' => 'testing',
    'APP_DEBUG' => 'false',
    'APP_URL' => BASE_URL,
    'DB_CONNECTION' => 'mysql',
    'MAIL_MAILER' => 'array',
    'QUEUE_CONNECTION' => 'sync',
    'CACHE_STORE' => 'array',
    'SESSION_DRIVER' => 'array',
    'BROADCAST_CONNECTION' => 'null',
    'LOG_CHANNEL' => 'null',
    'VIEW_COMPILED_PATH' => "{$storage}/framework/views",
] as $key => $value) {
    $setEnv($key, $value);
}

// Passport needs an RSA pair to build its resource server. A throwaway pair is generated in
// memory (never written anywhere) unless the caller supplies PASSPORT_PRIVATE_KEY/PUBLIC_KEY.
// On Windows PHP may need OPENSSL_CONF pointing at an openssl.cnf for this to work.
if (getenv('PASSPORT_PRIVATE_KEY') === false || getenv('PASSPORT_PUBLIC_KEY') === false) {
    $pair = openssl_pkey_new(["private_key_bits" => 2048, "private_key_type" => OPENSSL_KEYTYPE_RSA]);
    if ($pair === false || ! openssl_pkey_export($pair, $privateKey)) {
        fwrite(STDERR, "Cannot generate a throwaway RSA key pair (set OPENSSL_CONF or PASSPORT_PRIVATE_KEY/PASSPORT_PUBLIC_KEY).\n");
        exit(1);
    }
    $setEnv('PASSPORT_PRIVATE_KEY', $privateKey);
    $setEnv('PASSPORT_PUBLIC_KEY', openssl_pkey_get_details($pair)["key"]);
}
// Connection settings: process env first, then the PHP app's .env (read-only).
$dotenv = [];
if (is_file($appPath.'/.env')) {
    foreach (file($appPath.'/.env', FILE_IGNORE_NEW_LINES | FILE_SKIP_EMPTY_LINES) as $line) {
        if (preg_match('/^\s*([A-Z0-9_]+)\s*=\s*(.*)$/', $line, $m) === 1) {
            $dotenv[$m[1]] = trim($m[2], " \t\"'");
        }
    }
}
foreach (['DB_HOST', 'DB_PORT', 'DB_USERNAME', 'DB_PASSWORD'] as $key) {
    if (getenv($key) === false && isset($dotenv[$key])) {
        $setEnv($key, $dotenv[$key]);
    }
}

require $appPath.'/vendor/autoload.php';

/** @var Illuminate\Foundation\Application $app */
$app = require $appPath.'/bootstrap/app.php';
$app->useStoragePath($storage);
$app->make(ConsoleKernel::class)->bootstrap();

// Laravel's exception handler (registered by the bootstrap, and again by the HTTP kernel) prints an
// uncaught exception and lets PHP exit 0, so a section or a checkpoint that throws would look like a
// successful dump. Whatever stops the script before its last line exits 1.
$GLOBALS['dump_completed'] = false;
register_shutdown_function(static function (): void {
    if ($GLOBALS['dump_completed'] !== true) {
        exit(1);
    }
});

if (config('database.connections.mysql.database') !== $referenceDatabase) {
    fwrite(STDERR, "Refusing to run: the app resolved a database other than {$referenceDatabase}.\n");
    exit(1);
}
if (! in_array(config('database.connections.mysql.host'), ['127.0.0.1', 'localhost'], true)) {
    fwrite(STDERR, "Refusing to run: the database host must be 127.0.0.1 or localhost (the script runs migrate:fresh).\n");
    exit(1);
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------
/** Writes a fixture: pretty-printed, UTF-8 unescaped, trailing newline. */
function write_fixture(string $dir, string $name, mixed $data): void
{
    $GLOBALS['dump_written_fixtures'][$name] = true; // the section loader protects what the core script wrote
    $json = json_encode($data, JSON_PRETTY_PRINT | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_THROW_ON_ERROR);
    file_put_contents($dir.'/'.$name, $json."\n");
    fwrite(STDERR, sprintf("  %-28s %6d bytes\n", $name, strlen($json) + 1));
}

function singular(string $word): string
{
    if (str_ends_with($word, 'ies')) {
        return substr($word, 0, -3).'y';
    }

    return str_ends_with($word, 's') && ! str_ends_with($word, 'ss') ? substr($word, 0, -1) : $word;
}

/**
 * Replaces volatile values with stable placeholders (see tools/reference/README.md):
 *   - integer `id` / `*_id` values -> "<id:{kind}:{n}>"
 *   - client ids                   -> "<client_id>", tokens/codes -> "<token>"
 *   - the host of absolute URLs    -> "<host>"
 * `$rootKind` is the kind used for a bare `id` found at the root of the document.
 */
function normalize_document(mixed $value, string $rootKind): mixed
{
    $ids = [];

    return walk($value, $rootKind, $ids, null, $rootKind);
}

/** @param array<string, array<int, int>> $ids */
function walk(mixed $value, string $rootKind, array &$ids, ?string $key, string $parentName): mixed
{
    if (is_array($value) || $value instanceof stdClass) {
        $isObject = $value instanceof stdClass;
        $items = $isObject ? get_object_vars($value) : $value;
        $out = [];
        foreach ($items as $k => $v) {
            // `$parentName` of a container is the name of the key that holds it (list items inherit
            // the name of their list); a scalar receives the name of the container it sits in, so a
            // bare `id` is typed after its owner (issues[].id -> issue).
            $isContainer = is_array($v) || $v instanceof stdClass;
            $out[$k] = walk($v, $rootKind, $ids, is_string($k) ? $k : null, $isContainer && is_string($k) ? $k : $parentName);
        }

        return $isObject ? (object) $out : $out;
    }

    if ($key !== null && is_int($value) && ($key === 'id' || str_ends_with($key, '_id'))) {
        $kind = singular($key === 'id' ? $parentName : substr($key, 0, -3));
        $ids[$kind] ??= [];
        $ids[$kind][$value] ??= count($ids[$kind]) + 1;

        return '<id:'.$kind.':'.$ids[$kind][$value].'>';
    }

    if (is_string($value)) {
        if ($key === 'client_id') {
            return '<client_id>';
        }
        if (in_array($key, ['access_token', 'refresh_token', 'token', 'code'], true)) {
            return '<token>';
        }

        return str_replace('//'.parse_url(BASE_URL, PHP_URL_HOST), '//<host>', $value);
    }

    return $value;
}

/**
 * Normalizes an MCP tools/call result. The tool payload travels as a JSON *string* inside
 * content[].text, so it is decoded, normalized and re-encoded with the flags the app uses.
 */
function normalize_mcp_result(mixed $result, string $rootKind): mixed
{
    $result = json_decode(json_encode($result));
    if (is_object($result) && isset($result->content) && is_array($result->content)) {
        foreach ($result->content as $item) {
            if (isset($item->type, $item->text) && $item->type === 'text' && is_string($item->text)) {
                $decoded = json_decode($item->text);
                if (json_last_error() === JSON_ERROR_NONE && (is_object($decoded) || is_array($decoded))) {
                    $item->text = json_encode(
                        normalize_document($decoded, $rootKind),
                        JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE,
                    );
                } else {
                    $item->text = str_replace('//'.parse_url(BASE_URL, PHP_URL_HOST), '//<host>', $item->text);
                }
            }
        }
    }

    return normalize_document($result, $rootKind);
}

function http(HttpKernel $kernel, string $method, string $uri, array $server = [], ?string $body = null): HttpResponse
{
    app()->forgetInstance('current.workspace');
    $request = Request::create(BASE_URL.$uri, $method, [], [], [], $server, $body);
    $response = $kernel->handle($request);

    return $response;
}

/** POSTs a JSON-RPC message to /mcp as the given user and returns the decoded JSON-RPC response. */
function mcp(HttpKernel $kernel, ?App\Models\User $user, string $method, array $params = [], int $id = 1): stdClass
{
    if ($user !== null) {
        Laravel\Passport\Passport::actingAs(App\Models\User::findOrFail($user->id), ['mcp']);
    }
    $payload = ['jsonrpc' => '2.0', 'id' => $id, 'method' => $method, 'params' => (object) $params];
    $response = http($kernel, 'POST', '/mcp', [
        'CONTENT_TYPE' => 'application/json',
        'HTTP_ACCEPT' => 'application/json, text/event-stream',
        'HTTP_MCP_SESSION_ID' => 'fixture-session',
    ], json_encode($payload, JSON_THROW_ON_ERROR));
    if ($response->getStatusCode() !== 200) {
        throw new RuntimeException("POST /mcp {$method} returned HTTP {$response->getStatusCode()}: ".$response->getContent());
    }
    $decoded = json_decode((string) $response->getContent());
    if (! $decoded instanceof stdClass) {
        throw new RuntimeException("POST /mcp {$method} returned a non JSON-RPC body: ".$response->getContent());
    }

    return $decoded;
}

/**
 * Runs MCP `tools/call` cases in order and returns the entries of an `mcp-calls-<group>.json` file
 * (the shape of `mcp-calls.json`). Each case is `[name, tool, as, arguments, before?]`; `as` is a key
 * of `$users` (name => User), `before` an optional closure that prepares the data. Sections use it
 * inside their transaction.
 *
 * @param  array<string, App\Models\User>  $users
 * @param  list<array{0: string, 1: string, 2: string, 3: array<mixed>, 4?: ?Closure}>  $cases
 * @return list<array<string, mixed>>
 */
function mcp_cases(HttpKernel $kernel, array $users, array $cases): array
{
    $entries = [];
    foreach ($cases as $i => [$name, $tool, $as, $arguments]) {
        $before = $cases[$i][4] ?? null;
        if ($before !== null) {
            $before();
        }
        $reply = mcp($kernel, $users[$as], 'tools/call', [
            'name' => $tool,
            'arguments' => (object) $arguments,
        ], 100 + $i);
        $response = isset($reply->result)
            ? normalize_mcp_result($reply->result, $tool === 'current' ? 'workspace' : 'root')
            : (object) ['error' => normalize_document($reply->error, 'root')];
        $entries[] = [
            'name' => $name,
            'tool' => $tool,
            'as' => $as,
            'arguments' => $arguments === [] ? new stdClass : $arguments,
            'response' => $response,
        ];
    }

    return $entries;
}

function get_json(HttpKernel $kernel, string $uri, array $headers = []): stdClass
{
    $response = http($kernel, 'GET', $uri, $headers + ['HTTP_ACCEPT' => 'application/json']);
    if ($response->getStatusCode() !== 200) {
        throw new RuntimeException("GET {$uri} returned HTTP {$response->getStatusCode()}");
    }

    return json_decode((string) $response->getContent());
}

// ---------------------------------------------------------------------------
// 1. Fresh database + deterministic dataset
// ---------------------------------------------------------------------------
fwrite(STDERR, "Migrating {$referenceDatabase} (migrate:fresh)...\n");
Carbon::setTestNow(Carbon::parse('2026-01-15 09:00:00', 'UTC'));
$console = $app->make(ConsoleKernel::class);
$status = $console->call('migrate:fresh', ['--force' => true]);
if ($status !== 0) {
    fwrite(STDERR, $console->output());
    exit(1);
}

$tick = 0;
$advance = static function () use (&$tick): void {
    Carbon::setTestNow(Carbon::parse('2026-01-15 09:00:00', 'UTC')->addMinutes(++$tick));
};

/**
 * @return array{user: App\Models\User, workspace: App\Modules\Workspaces\Models\Workspace, team: App\Modules\Teams\Models\Team}
 */
$seedWorkspace = static function (string $userName, string $email, string $wsName, string $wsSlug, string $teamName, string $teamKey, string $labelName, string $projectName, string $projectSlug, array $issueTitles) use ($advance): array {
    $advance();
    $user = new App\Models\User(['name' => $userName, 'email' => $email, 'password' => 'password']);
    $user->forceFill(['email_verified_at' => Carbon::now()])->save();

    $workspace = App\Modules\Workspaces\Models\Workspace::create([
        'name' => $wsName,
        'slug' => $wsSlug,
        'owner_user_id' => $user->id,
        'join_policy' => 'request',
    ]);
    App\Modules\Workspaces\Models\WorkspaceMember::create([
        'workspace_id' => $workspace->id,
        'user_id' => $user->id,
        'role' => 'owner',
        'joined_at' => Carbon::now(),
    ]);
    app()->instance('current.workspace', $workspace);

    $team = app(App\Modules\Teams\Support\TeamProvisioner::class)->create($workspace, $teamName, $teamKey);
    $states = App\Modules\Teams\Models\WorkflowState::query()->where('team_id', $team->id)->get()->keyBy('name');
    $label = App\Modules\Teams\Models\Label::create(['team_id' => $team->id, 'name' => $labelName, 'color' => '#22c55e']);

    $project = App\Modules\Projects\Models\Project::create([
        'workspace_id' => $workspace->id,
        'name' => $projectName,
        'slug' => $projectSlug,
        'creator_user_id' => $user->id,
        'color' => '#0ea5e9',
        'icon' => 'rocket',
    ]);
    $project->teams()->attach($team->id);
    $milestone = App\Modules\Projects\Models\ProjectMilestone::create([
        'project_id' => $project->id,
        'name' => 'Alpha',
        'sort_order' => 0,
    ]);
    $cycle = App\Modules\Cycles\Models\Cycle::create([
        'team_id' => $team->id,
        'name' => 'Cycle 1',
        'number' => 1,
        'starts_at' => Carbon::parse('2026-01-12 00:00:00', 'UTC'),
        'ends_at' => Carbon::parse('2026-01-26 00:00:00', 'UTC'),
    ]);

    $defs = [
        ['title' => $issueTitles[0], 'priority' => 1, 'state' => 'In Progress', 'assignee' => $user->id, 'rich' => true],
        ['title' => $issueTitles[1], 'priority' => 3, 'state' => 'Todo', 'assignee' => null, 'rich' => false],
        ['title' => $issueTitles[2], 'priority' => 0, 'state' => 'Backlog', 'assignee' => null, 'rich' => false],
    ];
    foreach ($defs as $i => $def) {
        $advance();
        $issue = App\Modules\Issues\Models\Issue::create([
            'workspace_id' => $workspace->id,
            'team_id' => $team->id,
            'number' => $i + 1,
            'title' => $def['title'],
            'workflow_state_id' => $states[$def['state']]->id,
            'priority' => $def['priority'],
            'assignee_user_id' => $def['assignee'],
            'creator_user_id' => $user->id,
            'project_id' => $def['rich'] ? $project->id : null,
            'project_milestone_id' => $def['rich'] ? $milestone->id : null,
            'cycle_id' => $def['rich'] ? $cycle->id : null,
        ]);
        if ($def['rich']) {
            $issue->labels()->sync([$label->id]);
        }
    }
    $team->update(['issue_counter' => count($defs)]);

    return compact('user', 'workspace', 'team');
};

fwrite(STDERR, "Seeding two workspaces...\n");
$a = $seedWorkspace('Ada Example', 'ada@example.test', 'Alpha Lab', 'alpha-lab', 'Engineering', 'ENG', 'backend', 'Platform', 'platform', [
    'Set up CI pipeline', 'Write onboarding guide', 'Fix login redirect',
]);
$b = $seedWorkspace('Ben Example', 'ben@example.test', 'Beta Works', 'beta-works', 'Operations', 'OPS', 'infra', 'Rollout', 'rollout', [
    'Provision staging cluster', 'Document runbooks', 'Rotate API credentials',
]);
app()->forgetInstance('current.workspace');
Carbon::setTestNow(Carbon::parse('2026-01-15 12:00:00', 'UTC'));

$users = ['user_a' => $a['user'], 'user_b' => $b['user']];

/** @var HttpKernel $kernel */
$kernel = $app->make(HttpKernel::class);

// Hygiene guard. Every section must leave the reference dataset as it found it (so a fixture never
// depends on what an earlier section wrote, and a section can be re-ordered or skipped). The dataset
// is checksummed table by table right after it is seeded; `$checkpoint` runs at each section boundary
// and stops the dump naming the tables that changed, the cache if it still holds limiter or claim keys
// and the clock if it is not the frozen one. A section that writes runs inside a transaction it rolls
// back (`DB::beginTransaction()` ... `DB::rollBack()`) and flushes the cache it filled.
$datasetChecksums = static function (): array {
    $tables = array_map(static fn (object $row): string => (string) array_values((array) $row)[0], Illuminate\Support\Facades\DB::select('SHOW TABLES'));
    $sums = [];
    foreach ($tables as $table) {
        $row = Illuminate\Support\Facades\DB::selectOne('CHECKSUM TABLE `'.$table.'`');
        $sums[$table] = (string) ($row->Checksum ?? '');
    }

    return $sums;
};
$datasetBaseline = $datasetChecksums();
// MySQL does not roll AUTO_INCREMENT back: a section that inserted and rolled back leaves the counters
// moved, and the next section's rows get other ids (fixtures carry some raw ids: a media id in a storage
// URL, a milestone id in a page URL). The section loader reads them before each section and puts them
// back after it; `$checkpoint` then checks they are back. The values are read fresh
// (`information_schema_stats_expiry = 0` only for the read, the session's setting is restored).
$autoIncrements = static function (): array {
    $db = Illuminate\Support\Facades\DB::connection();
    $expiry = $db->selectOne('SELECT @@SESSION.information_schema_stats_expiry AS expiry')->expiry;
    $db->statement('SET SESSION information_schema_stats_expiry = 0');
    $rows = $db->select('SELECT TABLE_NAME AS name, AUTO_INCREMENT AS next FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() AND AUTO_INCREMENT IS NOT NULL ORDER BY TABLE_NAME');
    $db->statement('SET SESSION information_schema_stats_expiry = '.(int) $expiry);
    $counters = [];
    foreach ($rows as $row) {
        $counters[(string) $row->name] = (int) $row->next;
    }

    return $counters;
};
$checkpoint = static function (string $reachedSection, ?array $counters = null) use ($datasetChecksums, $datasetBaseline, $autoIncrements): void {
    $problems = [];
    if ($counters !== null) {
        $moved = array_keys(array_diff_assoc($autoIncrements(), $counters));
        if ($moved !== []) {
            $problems[] = 'AUTO_INCREMENT counters moved: '.implode(', ', $moved);
        }
    }
    if (Illuminate\Support\Facades\DB::transactionLevel() !== 0) {
        $problems[] = 'a transaction is still open';
    }
    $now = Carbon::getTestNow();
    if ($now === null || $now->format('Y-m-d H:i:s') !== '2026-01-15 12:00:00') {
        $problems[] = 'the frozen clock is '.($now?->toDateTimeString() ?? 'not set').', not 2026-01-15 12:00:00';
    }
    // The array cache holds the rate limiters and the replay claims of the requests made so far.
    $store = app('cache')->store()->getStore();
    if (! $store instanceof Illuminate\Cache\ArrayStore) {
        // Only the array store can be inspected; any other would make this check pass silently.
        throw new RuntimeException('the dump expects the array cache store, got '.get_class($store));
    }
    $held = array_keys((new ReflectionProperty($store, 'storage'))->getValue($store));
    if ($held !== []) {
        $problems[] = 'the cache still holds '.implode(', ', array_slice($held, 0, 5));
    }
    $changed = array_keys(array_diff_assoc($datasetChecksums(), $datasetBaseline));
    if ($changed !== []) {
        $problems[] = 'tables changed: '.implode(', ', $changed);
    }
    if ($problems !== []) {
        throw new RuntimeException("The section before \"{$reachedSection}\" left the dataset dirty: ".implode('; ', $problems));
    }
};

$checkpoint('2. password-hash.json (bcrypt salts are random: keep the existing hash while it verifies)');
// ---------------------------------------------------------------------------
// 2. password-hash.json (bcrypt salts are random: keep the existing hash while it verifies)
// ---------------------------------------------------------------------------
$hashFile = $outDir.'/password-hash.json';
$hash = null;
if (is_file($hashFile)) {
    $existing = json_decode((string) file_get_contents($hashFile), true);
    if (($existing['plain'] ?? null) === 'password' && Hash::check('password', (string) ($existing['hash'] ?? ''))) {
        $hash = $existing['hash'];
    }
}
fwrite(STDERR, "Writing fixtures to {$outDir}\n");
write_fixture($outDir, 'password-hash.json', ['plain' => 'password', 'hash' => $hash ?? Hash::make('password')]);

$checkpoint('3. MCP: initialize and listings');
// ---------------------------------------------------------------------------
// 3. MCP: initialize and listings
// ---------------------------------------------------------------------------
$init = mcp($kernel, $users['user_a'], 'initialize', [
    'protocolVersion' => '2025-11-25',
    'capabilities' => new stdClass,
    'clientInfo' => ['name' => 'fixture-client', 'version' => '1.0.0'],
]);
write_fixture($outDir, 'mcp-initialize.json', normalize_document($init->result, 'root'));

$toolsList = mcp($kernel, $users['user_a'], 'tools/list');
write_fixture($outDir, 'mcp-tools-list.json', normalize_document($toolsList->result, 'root'));
write_fixture($outDir, 'mcp-resources-list.json', normalize_document(mcp($kernel, $users['user_a'], 'resources/list')->result, 'root'));
write_fixture($outDir, 'mcp-prompts-list.json', normalize_document(mcp($kernel, $users['user_a'], 'prompts/list')->result, 'root'));

$checkpoint('4. Inertia pages (login first: it needs a guest)');
// ---------------------------------------------------------------------------
// 4. Inertia pages (login first: it needs a guest)
// ---------------------------------------------------------------------------
$inertiaVersion = (string) app(App\Http\Middleware\HandleInertiaRequests::class)->version(Request::create(BASE_URL.'/'));
$inertia = static function (string $uri, ?App\Models\User $user) use ($kernel, $inertiaVersion): stdClass {
    $auth = app('auth');
    if ($user !== null) {
        $auth->shouldUse('web');
        $auth->guard('web')->setUser(App\Models\User::findOrFail($user->id));
    } else {
        $auth->shouldUse('web');
        $auth->guard('web')->forgetUser();
    }
    $response = http($kernel, 'GET', $uri, [
        'HTTP_ACCEPT' => 'text/html, application/xhtml+xml',
        'HTTP_X_INERTIA' => 'true',
        'HTTP_X_INERTIA_VERSION' => $inertiaVersion,
        'HTTP_X_REQUESTED_WITH' => 'XMLHttpRequest',
    ]);
    if ($response->getStatusCode() !== 200 || ! str_contains((string) $response->headers->get('X-Inertia'), 'true')) {
        throw new RuntimeException("GET {$uri} was not an Inertia 200 response (HTTP {$response->getStatusCode()})");
    }
    $page = json_decode((string) $response->getContent());

    return (object) ['component' => $page->component, 'props' => $page->props, 'url' => $page->url];
};

write_fixture($outDir, 'inertia-login.json', normalize_document($inertia('/login', null), 'root'));
write_fixture($outDir, 'inertia-issues-index.json', normalize_document($inertia('/issues', $users['user_a']), 'root'));

$checkpoint('5. OAuth discovery + dynamic client registration');
// ---------------------------------------------------------------------------
// 5. OAuth discovery + dynamic client registration
// ---------------------------------------------------------------------------
DB::beginTransaction(); // registers an OAuth client
$registerRequest = [
    'client_name' => 'Fixture Client',
    'redirect_uris' => ['https://client.example.test/callback'],
];
$registerResponse = http($kernel, 'POST', '/oauth/register', [
    'CONTENT_TYPE' => 'application/json',
    'HTTP_ACCEPT' => 'application/json',
], json_encode($registerRequest, JSON_THROW_ON_ERROR));
if ($registerResponse->getStatusCode() !== 200) {
    throw new RuntimeException('POST /oauth/register returned HTTP '.$registerResponse->getStatusCode().': '.$registerResponse->getContent());
}
write_fixture($outDir, 'oauth-metadata.json', normalize_document((object) [
    'protected_resource' => get_json($kernel, '/.well-known/oauth-protected-resource'),
    'authorization_server' => get_json($kernel, '/.well-known/oauth-authorization-server'),
    'register_request' => (object) $registerRequest,
    'register_response' => json_decode((string) $registerResponse->getContent()),
], 'root'));

DB::rollBack();
$checkpoint('5b. HTTP-level behaviour of POST/GET/DELETE /mcp (mcp-transport.json)');
// ---------------------------------------------------------------------------
// 5b. HTTP-level behaviour of POST/GET/DELETE /mcp (mcp-transport.json)
// ---------------------------------------------------------------------------
$transportCases = [];
$transport = static function (string $name, string $method, array $headers, ?string $body, bool $asUser) use (&$transportCases, $kernel, $users): void {
    $auth = app('auth');
    $auth->forgetGuards(); // drop any user cached on a guard by earlier cases
    if ($asUser) {
        // Authenticated cases skip token minting: Passport::actingAs puts the user on the api guard
        // carrying an access token with the single scope `mcp`; auth:api still runs.
        Laravel\Passport\Passport::actingAs(App\Models\User::findOrFail($users['user_a']->id), ['mcp']);
    }
    $server = [];
    foreach ($headers as $header => $value) {
        $upper = strtoupper(str_replace('-', '_', $header));
        $server[in_array($upper, ['CONTENT_TYPE', 'CONTENT_LENGTH'], true) ? $upper : 'HTTP_'.$upper] = $value;
    }
    $response = http($kernel, $method, '/mcp', $server, $body);

    $decode = static function (?string $raw): mixed {
        if ($raw === null || $raw === '') {
            return '';
        }
        $decoded = json_decode($raw);

        return json_last_error() === JSON_ERROR_NONE ? $decoded : $raw;
    };
    $keep = ['content-type', 'www-authenticate', 'mcp-session-id', 'allow'];
    $responseHeaders = [];
    foreach ($keep as $h) {
        if ($response->headers->has($h)) {
            $responseHeaders[$h] = $response->headers->get($h);
        }
    }
    $requestHeaders = [];
    foreach ($headers as $header => $value) {
        $requestHeaders[strtolower($header)] = $value;
    }
    $cleanHeaders = static function (array $hs): array {
        foreach ($hs as $h => $v) {
            if ($h === 'mcp-session-id' && $v !== 'fixture-session') {
                $hs[$h] = '<session_id>';
            }
            $hs[$h] = str_replace('//'.parse_url(BASE_URL, PHP_URL_HOST), '//<host>', (string) $hs[$h]);
        }

        return $hs;
    };

    $transportCases[] = [
        'name' => $name,
        'request' => [
            'method' => $method,
            'headers' => $cleanHeaders($requestHeaders),
            'body' => $decode($body),
        ],
        'response' => [
            'status' => $response->getStatusCode(),
            'headers' => $cleanHeaders($responseHeaders),
            'body' => $decode((string) $response->getContent()),
        ],
    ];
};

$json = ['Content-Type' => 'application/json', 'Accept' => 'application/json, text/event-stream'];
$ping = json_encode(['jsonrpc' => '2.0', 'id' => 1, 'method' => 'ping'], JSON_THROW_ON_ERROR);
$bearer = ['Authorization' => 'Bearer <token>'];

$transport('post_without_authorization', 'POST', $json, $ping, false);
$transport('post_invalid_bearer_token', 'POST', $json + ['Authorization' => 'Bearer not-a-valid-token'], $ping, false);
$transport('get', 'GET', ['Accept' => 'application/json, text/event-stream'], null, false);
$transport('delete', 'DELETE', ['Accept' => 'application/json'], null, false);
$transport('initialize', 'POST', $json + $bearer, json_encode([
    'jsonrpc' => '2.0', 'id' => 1, 'method' => 'initialize',
    'params' => ['protocolVersion' => '2025-11-25', 'capabilities' => new stdClass, 'clientInfo' => ['name' => 'fixture-client', 'version' => '1.0.0']],
], JSON_THROW_ON_ERROR), true);
$session = ['MCP-Session-Id' => 'fixture-session'];
$transport('notification_initialized', 'POST', $json + $bearer + $session, json_encode([
    'jsonrpc' => '2.0', 'method' => 'notifications/initialized',
], JSON_THROW_ON_ERROR), true);
$transport('malformed_json_body', 'POST', $json + $bearer + $session, '{"jsonrpc": "2.0", "id": 1, "method": ', true);
$transport('unknown_method', 'POST', $json + $bearer + $session, json_encode([
    'jsonrpc' => '2.0', 'id' => 7, 'method' => 'does/not-exist',
], JSON_THROW_ON_ERROR), true);
$transport('tools_call_unknown_tool', 'POST', $json + $bearer + $session, json_encode([
    'jsonrpc' => '2.0', 'id' => 8, 'method' => 'tools/call',
    'params' => ['name' => 'no-such-tool', 'arguments' => new stdClass],
], JSON_THROW_ON_ERROR), true);
app('auth')->forgetGuards();
write_fixture($outDir, 'mcp-transport.json', $transportCases);

$checkpoint('6. MCP tool calls over the seeded data');
// ---------------------------------------------------------------------------
// 6. MCP tool calls over the seeded data
// ---------------------------------------------------------------------------
$gherkin = 'Dado un revisor autenticado, Cuando abre una issue cerrada, Entonces ve el botón de reabrir.';
$plan = ['plan_content' => '# Plan'."\n\n".'Steps to deliver the work.', 'plan_format' => 'md'];

$cases = [];
$add = static function (string $name, string $tool, string $as, array $arguments, ?Closure $before = null) use (&$cases): void {
    $cases[] = ['name' => $name, 'tool' => $tool, 'as' => $as, 'arguments' => $arguments, 'before' => $before];
};

$add('current_default', 'current', 'user_a', []);
$add('current_user_b', 'current', 'user_b', []);
$add('current_explicit_workspace', 'current', 'user_a', ['workspace_slug' => 'alpha-lab']);
$add('current_foreign_workspace_slug', 'current', 'user_a', ['workspace_slug' => 'beta-works']);

$add('issues_list_no_filters', 'issues-list', 'user_a', []);
$add('issues_list_no_filters_user_b', 'issues-list', 'user_b', []);

// One case per input-schema property of issues-list, discovered from tools/list.
$listFilters = [
    'team' => ['issues_list_filter_team' => ['team' => 'ENG']],
    'state' => [
        'issues_list_filter_state_started' => ['state' => 'started'],
        'issues_list_filter_state_backlog' => ['state' => 'backlog'],
    ],
    'assignee' => [
        'issues_list_filter_assignee_me' => ['assignee' => 'me'],
        'issues_list_filter_assignee_unassigned' => ['assignee' => 'unassigned'],
        'issues_list_filter_assignee_email' => ['assignee' => 'ada@example.test'],
    ],
    'priority' => ['issues_list_filter_priority' => ['priority' => 1]],
    'labels' => ['issues_list_filter_labels' => ['labels' => ['backend']]],
    'project' => ['issues_list_filter_project' => ['project' => 'platform']],
    'milestone' => ['issues_list_filter_milestone' => ['project' => 'platform', 'milestone' => 'alpha']],
    'cycle_number' => ['issues_list_filter_cycle_number' => ['cycle_number' => 1]],
    'limit' => ['issues_list_filter_limit' => ['limit' => 2]],
    'workspace_slug' => [
        'issues_list_filter_workspace_slug' => ['workspace_slug' => 'alpha-lab'],
        'issues_list_foreign_workspace_slug' => ['workspace_slug' => 'beta-works'],
    ],
];
$issuesListSchema = null;
foreach ($toolsList->result->tools as $tool) {
    if ($tool->name === 'issues-list') {
        $issuesListSchema = $tool->inputSchema;
    }
}
if ($issuesListSchema === null) {
    throw new RuntimeException('issues-list not found in tools/list');
}
foreach (array_keys(get_object_vars($issuesListSchema->properties)) as $property) {
    if (! isset($listFilters[$property])) {
        throw new RuntimeException("issues-list gained the filter [{$property}]; add a case for it in dump-contract.php");
    }
}
foreach ($listFilters as $property => $variants) {
    if (! property_exists($issuesListSchema->properties, $property)) {
        throw new RuntimeException("issues-list no longer has the filter [{$property}]");
    }
    foreach ($variants as $name => $arguments) {
        $add($name, 'issues-list', 'user_a', $arguments);
    }
}

$add('issues_create_valid', 'issues-create', 'user_a', [
    'team_key' => 'ENG',
    'title' => 'Add audit log export',
    'description' => 'Export the audit log as CSV.',
    'priority' => 2,
    'state' => 'Todo',
    'assignee' => 'me',
    'labels' => ['backend', 'missing-label'],
    'acceptance_criteria' => [$gherkin],
] + $plan);
$add('issues_create_missing_plan', 'issues-create', 'user_a', [
    'team_key' => 'ENG',
    'title' => 'No plan attached',
    'acceptance_criteria' => [$gherkin],
]);
$add('issues_create_missing_criteria', 'issues-create', 'user_a', [
    'team_key' => 'ENG',
    'title' => 'No acceptance criteria',
] + $plan);
$add('issues_create_non_gherkin_criterion', 'issues-create', 'user_a', [
    'team_key' => 'ENG',
    'title' => 'Criterion without Gherkin',
    'acceptance_criteria' => ['The button must be visible.'],
] + $plan);
$add('issues_create_foreign_workspace_slug', 'issues-create', 'user_a', [
    'workspace_slug' => 'beta-works',
    'team_key' => 'OPS',
    'title' => 'Cross workspace write',
    'acceptance_criteria' => [$gherkin],
] + $plan);
$add('issues_create_unknown_team', 'issues-create', 'user_a', [
    'team_key' => 'NOPE',
    'title' => 'Team does not exist',
    'acceptance_criteria' => [$gherkin],
] + $plan);
$add('issues_list_after_create', 'issues-list', 'user_a', []);

// Validation with several failures: Laravel reports plain fields first, then wildcard elements.
// None of these writes anything, so the cases above are unaffected.
$add('issues_create_validation_errors', 'issues-create', 'user_a', [
    'title' => 'Bad',
    'priority' => 9,
    'parent' => 'not an id',
    'labels' => ['ok', 7],
    'plan_libs' => ['mermaid'],
]);
$add('issues_create_validation_errors_wildcards', 'issues-create', 'user_a', [
    'team_key' => 'ENG',
    'title' => 'Wildcards',
    'skip_plan' => 'maybe',
    'labels' => [5],
    'acceptance_criteria' => [7, $gherkin],
    'plan_format' => 'html',
    'plan_libs' => ['d3'],
]);
$add('issues_create_validation_errors_dotted_key', 'issues-create', 'user_a', [
    'team_key' => 'ENG',
    'title' => 'Dotted label key',
    'labels' => ['a.b' => 5, 'ok' => 'fine'],
    'skip_plan' => true,
    'skip_scrum' => true,
]);
// Inputs the tool does not catch: PHP answers JSON-RPC -32603 (the transaction rolls back).
$add('issues_create_non_string_workspace_slug', 'issues-create', 'user_a', [
    'workspace_slug' => 5,
    'team_key' => 'ENG',
    'title' => 'Numeric slug',
    'skip_plan' => true,
    'skip_scrum' => true,
]);
$add('issues_create_blank_priority', 'issues-create', 'user_a', [
    'team_key' => 'ENG',
    'title' => 'Blank priority',
    'priority' => '',
    'skip_plan' => true,
    'skip_scrum' => true,
]);

// Teams tools (Phase 1, Task 1.7b). They create teams and a third user. Every case of this section
// runs inside one transaction rolled back after the last of them (the valid `issues-create` above
// and the teams tools write): the later fixtures see the dataset as before. Cases run in order on
// one dataset, like the ones above.
$add('teams_list_single', 'teams-list', 'user_a', []);
$add('teams_create_minimal', 'teams-create', 'user_a', ['name' => 'Design Systems']);
$add('teams_create_with_key', 'teams-create', 'user_a', ['name' => ' Zeta Ops ', 'key' => 'zz-9']);
$add('teams_create_numeric_key', 'teams-create', 'user_a', ['name' => 'Numbers Team', 'key' => 12]);
$add('teams_create_duplicate_key', 'teams-create', 'user_a', ['name' => 'Duplicate', 'key' => 'eng']);
$add('teams_create_long_key', 'teams-create', 'user_a', ['name' => 'Long Key', 'key' => 'designsys']);
$add('teams_create_duplicate_after_truncation', 'teams-create', 'user_a', ['name' => 'Longer Key', 'key' => 'designsys2']);
$add('teams_create_missing_name', 'teams-create', 'user_a', []);
$add('teams_create_blank_name', 'teams-create', 'user_a', ['name' => '   ', 'key' => 'BLANK']);
$add('teams_create_array_name', 'teams-create', 'user_a', ['name' => ['Not', 'a', 'string']]);
$add('teams_create_foreign_workspace_slug', 'teams-create', 'user_a', ['workspace_slug' => 'beta-works', 'name' => 'Sneaky']);
$add('teams_create_as_member', 'teams-create', 'user_c', ['name' => 'Member Team'], static function () use (&$users, $a): void {
    $user = new App\Models\User(['name' => 'Cam Example', 'email' => 'cam@example.test', 'password' => 'password']);
    $user->forceFill(['email_verified_at' => Carbon::now()])->save();
    App\Modules\Workspaces\Models\WorkspaceMember::create([
        'workspace_id' => $a['workspace']->id,
        'user_id' => $user->id,
        'role' => 'member',
        'joined_at' => Carbon::now(),
    ]);
    $users['user_c'] = $user;
});
$add('teams_create_as_guest', 'teams-create', 'user_c', ['name' => 'Guest Team'], static function () use (&$users, $a): void {
    App\Modules\Workspaces\Models\WorkspaceMember::query()
        ->where('workspace_id', $a['workspace']->id)
        ->where('user_id', $users['user_c']->id)
        ->update(['role' => 'guest']);
});
$add('teams_list_as_guest', 'teams-list', 'user_c', []);
$add('teams_list', 'teams-list', 'user_a', []);
$add('teams_list_explicit_workspace', 'teams-list', 'user_a', ['workspace_slug' => 'alpha-lab']);
$add('teams_list_foreign_workspace_slug', 'teams-list', 'user_a', ['workspace_slug' => 'beta-works']);
$add('teams_list_user_b', 'teams-list', 'user_b', []);
$add('teams_create_as_admin', 'teams-create', 'user_c', ['name' => 'Admin Team'], static function () use (&$users, $a): void {
    App\Modules\Workspaces\Models\WorkspaceMember::query()
        ->where('workspace_id', $a['workspace']->id)
        ->where('user_id', $users['user_c']->id)
        ->update(['role' => 'admin']);
});
$add('teams_create_team_key', 'teams-create', 'user_a', ['name' => 'Team Team', 'key' => 'team']);
$add('teams_create_key_without_letters', 'teams-create', 'user_a', ['name' => 'Bang', 'key' => '!!!']);
$add('teams_create_long_name', 'teams-create', 'user_a', ['name' => str_repeat('n', 256)]);

$calls = [];
DB::beginTransaction();
foreach ($cases as $i => $case) {
    if ($case['before'] !== null) {
        ($case['before'])();
    }
    $reply = mcp($kernel, $users[$case['as']], 'tools/call', [
        'name' => $case['tool'],
        'arguments' => (object) $case['arguments'],
    ], 100 + $i);
    if (isset($reply->result)) {
        $response = normalize_mcp_result($reply->result, $case['tool'] === 'current' ? 'workspace' : 'root');
    } else {
        $response = (object) ['error' => normalize_document($reply->error, 'root')];
    }
    $calls[] = [
        'name' => $case['name'],
        'tool' => $case['tool'],
        'as' => $case['as'],
        'arguments' => $case['arguments'] === [] ? new stdClass : $case['arguments'],
        'response' => $response,
    ];
}
DB::rollBack();
unset($users['user_c']); // the user the teams cases made is gone
write_fixture($outDir, 'mcp-calls.json', $calls);

$checkpoint('7. Fortify pages: forgot password, reset password, verify email');
// ---------------------------------------------------------------------------
// 7. Fortify pages: forgot password, reset password, verify email
// ---------------------------------------------------------------------------
// Runs after every earlier fixture, so nothing above sees the changes made here.
write_fixture($outDir, 'inertia-forgot-password.json', normalize_document($inertia('/forgot-password', null), 'root'));
write_fixture($outDir, 'inertia-reset-password.json', normalize_document(
    $inertia('/reset-password/fixture-reset-token?email=ada%40example.test', null),
    'root',
));

// The notice page redirects a verified user, so user_a is unverified for this one request.
$verifiedAt = Illuminate\Support\Facades\DB::table('users')->where('id', $users['user_a']->id)->value('email_verified_at');
Illuminate\Support\Facades\DB::table('users')->where('id', $users['user_a']->id)->update(['email_verified_at' => null]);
write_fixture($outDir, 'inertia-verify-email.json', normalize_document($inertia('/email/verify', $users['user_a']), 'root'));
Illuminate\Support\Facades\DB::table('users')->where('id', $users['user_a']->id)->update(['email_verified_at' => $verifiedAt]);
app('auth')->forgetGuards();

$checkpoint('7b. Workspace pages: onboarding (a user with no workspace), settings and members');
// ---------------------------------------------------------------------------
// 7b. Workspace pages: onboarding (a user with no workspace), settings and members
// ---------------------------------------------------------------------------
// user_c belongs to no workspace; for the members page they join Alpha Lab for a moment (rolled back).
DB::beginTransaction(); // creates user_c and a membership
$userC = new App\Models\User(['name' => 'Cy Example', 'email' => 'cy@example.test', 'password' => 'password']);
$userC->forceFill(['email_verified_at' => Carbon::now()])->save();
$users['user_c'] = $userC;

app('session')->driver()->flush();
write_fixture($outDir, 'inertia-onboarding.json', normalize_document($inertia('/onboarding', $users['user_c']), 'root'));
app('session')->driver()->flush();
write_fixture($outDir, 'inertia-workspace-settings.json', normalize_document($inertia('/workspace/settings', $users['user_a']), 'root'));

App\Modules\Workspaces\Models\WorkspaceMember::create([
    'workspace_id' => $a['workspace']->id,
    'user_id' => $userC->id,
    'role' => 'member',
    'joined_at' => Carbon::now(),
]);
app('session')->driver()->flush();
write_fixture($outDir, 'inertia-workspace-members.json', normalize_document($inertia('/workspace/members', $users['user_a']), 'root'));
$membersJson = static function (string $uri) use ($kernel, $users): stdClass {
    app('session')->driver()->flush();
    $auth = app('auth');
    $auth->shouldUse('web');
    $auth->guard('web')->setUser(App\Models\User::findOrFail($users['user_a']->id));
    $response = http($kernel, 'GET', $uri, ['HTTP_ACCEPT' => 'application/json']);
    if ($response->getStatusCode() !== 200) {
        throw new RuntimeException("GET {$uri} returned HTTP {$response->getStatusCode()}");
    }

    return json_decode((string) $response->getContent());
};
write_fixture($outDir, 'workspace-members-json.json', [
    'query_json' => normalize_document($membersJson('/workspace/members?json=1'), 'root'),
    'accept_json' => normalize_document($membersJson('/workspace/members'), 'root'),
]);
DB::rollBack();
unset($users['user_c']);
app('auth')->forgetGuards();

$checkpoint('8. Fortify mails: password reset and email verification for user_a');
// ---------------------------------------------------------------------------
// 8. Fortify mails: password reset and email verification for user_a
// ---------------------------------------------------------------------------
// The sender is pinned to `.env.example`'s defaults so the PHP app's local .env cannot leak into
// a fixture; the rest is what Laravel renders (vendor ResetPassword / VerifyEmail notifications).
config(['mail.from.address' => 'hello@example.com', 'mail.from.name' => config('app.name')]);
app('mail.manager')->forgetMailers(); // mailers resolved earlier keep the old sender
app()->forgetInstance('mailer');

/**
 * Renders the mails the array transport holds, with volatile values replaced (see README):
 * the reset token, the signature and expiry of the signed link, the user id in the link, the
 * app name, the current year of the footer and the host.
 */
$capturedMails = static function (): array {
    $transport = app('mailer')->getSymfonyTransport();
    $mails = [];
    foreach ($transport->messages() as $sent) {
        $email = $sent->getOriginalMessage();
        $addresses = static fn (array $list): array => array_map(
            static fn (Symfony\Component\Mime\Address $a): array => ['address' => $a->getAddress(), 'name' => $a->getName()],
            $list,
        );
        $mails[] = [
            'subject' => $email->getSubject(),
            'from' => $addresses($email->getFrom()),
            'to' => $addresses($email->getTo()),
            'text' => (string) $email->getTextBody(),
            'html' => (string) $email->getHtmlBody(),
        ];
    }
    $transport->flush();

    return $mails;
};
$mailPlaceholders = static function (array $mail, int $userId): array {
    $appName = (string) config('app.name');
    $replace = static function (string $value) use ($appName, $userId): string {
        $value = preg_replace('#/reset-password/[0-9a-f]{64}#', '/reset-password/<token>', $value);
        $value = preg_replace('#/email/verify/'.$userId.'/#', '/email/verify/<id:user:1>/', $value);
        $value = preg_replace('#expires=\d+#', 'expires=<expires>', $value);
        $value = preg_replace('#signature=[0-9a-f]{64}#', 'signature=<signature>', $value);
        $value = str_replace('© '.date('Y'), '© <year>', $value);
        $value = str_replace($appName, '<app_name>', $value);

        return str_replace('//'.parse_url(BASE_URL, PHP_URL_HOST), '//<host>', $value);
    };
    array_walk_recursive($mail, static function (mixed &$value) use ($replace): void {
        if (is_string($value)) {
            $value = $replace($value);
        }
    });

    return $mail;
};

DB::beginTransaction(); // the reset link writes a password_reset_tokens row
$capturedMails();
$userA = App\Models\User::findOrFail($users['user_a']->id);
$status = Illuminate\Support\Facades\Password::broker()->sendResetLink(['email' => $userA->email]);
if ($status !== Illuminate\Support\Facades\Password::RESET_LINK_SENT) {
    throw new RuntimeException("sendResetLink returned {$status}");
}
$resetMails = $capturedMails();
if (count($resetMails) !== 1) {
    throw new RuntimeException('expected one password reset mail, got '.count($resetMails));
}
write_fixture($outDir, 'mail-password-reset.json', $mailPlaceholders($resetMails[0], $userA->id));

$userA->sendEmailVerificationNotification();
$verifyMails = $capturedMails();
if (count($verifyMails) !== 1) {
    throw new RuntimeException('expected one verification mail, got '.count($verifyMails));
}
write_fixture($outDir, 'mail-verify-email.json', $mailPlaceholders($verifyMails[0], $userA->id));
DB::rollBack();

$checkpoint('9. Fortify password confirmation and two-factor: pages and JSON answers (user_a)');
// ---------------------------------------------------------------------------
// 9. Fortify password confirmation and two-factor: pages and JSON answers (user_a)
// ---------------------------------------------------------------------------
// It turns two-factor on for user_a and rolls back (every section does, see the README). Requests go
// through the HTTP kernel with a cookie jar, so the session (login, password confirmation, pending
// two-factor login) carries from one request to the next as in a browser.
DB::beginTransaction(); // two-factor is turned on and off again for user_a
write_fixture($outDir, 'inertia-confirm-password.json', normalize_document($inertia('/user/confirm-password', $users['user_a']), 'root'));
app('auth')->forgetGuards();

$jar = [];
$browser = static function (string $method, string $uri, array $headers = [], ?array $json = null) use ($kernel, &$jar): HttpResponse {
    app('auth')->forgetGuards();
    app()->forgetInstance('current.workspace');
    $server = $headers + ['HTTP_ACCEPT' => 'application/json'];
    $body = null;
    if ($json !== null) {
        $server['CONTENT_TYPE'] = 'application/json';
        $body = json_encode($json, JSON_THROW_ON_ERROR);
    }
    $request = Request::create(BASE_URL.$uri, $method, [], $jar, [], $server, $body);
    $response = $kernel->handle($request);
    foreach ($response->headers->getCookies() as $cookie) {
        $jar[$cookie->getName()] = $cookie->getValue();
    }

    return $response;
};

$userA = App\Models\User::findOrFail($users['user_a']->id);
$cases = [];
$secret = null;
$codes = [];
/** `{name, request, status, body}`, with the secret, the recovery codes and the SVG replaced. */
$case = static function (string $name, string $method, string $uri, ?array $json, HttpResponse $response) use (&$cases, &$secret, &$codes): void {
    $raw = (string) $response->getContent();
    $body = $raw === '' ? '' : json_decode($raw, true, flags: JSON_THROW_ON_ERROR);
    $replace = static function (mixed $value) use (&$replace, &$secret, &$codes): mixed {
        if (is_array($value)) {
            return array_map($replace, $value);
        }
        if (! is_string($value)) {
            return $value;
        }
        if (str_starts_with($value, '<svg')) {
            return '<svg>';
        }
        if (in_array($value, $codes, true)) {
            return '<recovery_code>';
        }
        if ($secret !== null) {
            $value = str_replace($secret, '<secret>', $value);
        }

        return str_replace(rawurlencode((string) config('app.name')), '<app_name>', $value);
    };
    // A valid TOTP code changes every 30 seconds; the refused one is fixed (`000000` unless valid).
    if ($name === 'confirm') {
        $json['code'] = '<code>';
    }
    $cases[] = [
        'name' => $name,
        'request' => ['method' => $method, 'uri' => $uri, 'body' => $replace($json)],
        'status' => $response->getStatusCode(),
        'body' => $replace($body),
    ];
};
$call = static function (string $name, string $method, string $uri, ?array $json = null) use ($browser, $case): HttpResponse {
    $response = $browser($method, $uri, [], $json);
    $case($name, $method, $uri, $json, $response);

    return $response;
};
$readSecrets = static function () use ($userA, &$secret, &$codes): void {
    $userA->refresh();
    $secret = Laravel\Fortify\Fortify::currentEncrypter()->decrypt($userA->two_factor_secret);
    $codes = $userA->recoveryCodes();
};

$call('login', 'POST', '/login', ['email' => $userA->email, 'password' => 'password']);
$call('password_confirmation_required', 'GET', '/user/two-factor-qr-code');
$call('confirmed_password_status_unconfirmed', 'GET', '/user/confirmed-password-status');
$call('confirm_password_wrong', 'POST', '/user/confirm-password', ['password' => 'wrong']);
$call('confirm_password', 'POST', '/user/confirm-password', ['password' => 'password']);
$call('qr_code_disabled', 'GET', '/user/two-factor-qr-code');
$call('secret_key_disabled', 'GET', '/user/two-factor-secret-key');
$call('recovery_codes_disabled', 'GET', '/user/two-factor-recovery-codes');
$call('enable', 'POST', '/user/two-factor-authentication');
$readSecrets();
$call('qr_code', 'GET', '/user/two-factor-qr-code');
$call('secret_key', 'GET', '/user/two-factor-secret-key');
$call('recovery_codes', 'GET', '/user/two-factor-recovery-codes');
$call('regenerate_recovery_codes', 'POST', '/user/two-factor-recovery-codes');
$readSecrets();
$google2fa = app(PragmaRX\Google2FA\Google2FA::class);
$wrong = '000000';
while ($google2fa->verifyKey($secret, $wrong)) {
    $wrong = sprintf('%06d', random_int(0, 999999));
}
$call('confirm_wrong_code', 'POST', '/user/confirmed-two-factor-authentication', ['code' => $wrong]);
$call('confirm', 'POST', '/user/confirmed-two-factor-authentication', ['code' => $google2fa->getCurrentOtp($secret)]);
$call('logout', 'POST', '/logout');
$call('login_two_factor', 'POST', '/login', ['email' => $userA->email, 'password' => 'password']);
$call('challenge_wrong_code', 'POST', '/two-factor-challenge', ['code' => $wrong]);

$challengePage = $browser('GET', '/two-factor-challenge', [
    'HTTP_ACCEPT' => 'text/html, application/xhtml+xml',
    'HTTP_X_INERTIA' => 'true',
    'HTTP_X_INERTIA_VERSION' => $inertiaVersion,
    'HTTP_X_REQUESTED_WITH' => 'XMLHttpRequest',
]);
if ($challengePage->getStatusCode() !== 200 || ! str_contains((string) $challengePage->headers->get('X-Inertia'), 'true')) {
    throw new RuntimeException("GET /two-factor-challenge was not an Inertia 200 response (HTTP {$challengePage->getStatusCode()})");
}
$page = json_decode((string) $challengePage->getContent());
write_fixture($outDir, 'inertia-two-factor-challenge.json', normalize_document(
    (object) ['component' => $page->component, 'props' => $page->props, 'url' => $page->url],
    'root',
));

$call('challenge_recovery_code', 'POST', '/two-factor-challenge', ['recovery_code' => $codes[0]]);
$call('confirm_password_again', 'POST', '/user/confirm-password', ['password' => 'password']);
$call('disable', 'DELETE', '/user/two-factor-authentication');
write_fixture($outDir, 'two-factor-json.json', $cases);
DB::rollBack();
app('cache')->flush(); // the login and two-factor limiters
app('auth')->forgetGuards();

$checkpoint('9b. Team labels: the management page and the write/preview endpoints (user_a)');
// ---------------------------------------------------------------------------
// 9b. Team labels: the management page and the write/preview endpoints (user_a)
// ---------------------------------------------------------------------------
// It adds labels and soft-deletes an issue of Alpha Lab inside its own transaction, rolled back at
// the end, so its place in the file does not matter. Requests go through the kernel as user_a
// (guard set directly).
DB::beginTransaction(); // labels are created, edited and deleted, an issue is trashed
app('auth')->forgetGuards();
app()->forgetInstance('current.workspace');
app('session.store')->flush(); // `back()` without a Referer falls back to the session's previous URL
Carbon::setTestNow(Carbon::parse('2026-01-15 13:00:00', 'UTC'));
$teamA = $a['team'];
$labelBackend = App\Modules\Teams\Models\Label::query()->where('team_id', $teamA->id)->where('name', 'backend')->firstOrFail();
$labelFrontend = App\Modules\Teams\Models\Label::create(['team_id' => $teamA->id, 'name' => 'frontend', 'color' => '#3b82f6', 'description' => 'UI work']);
$labelBug = App\Modules\Teams\Models\Label::create(['team_id' => $teamA->id, 'name' => 'Bug', 'color' => '#ef4444']);
$issuesA = App\Modules\Issues\Models\Issue::query()->where('team_id', $teamA->id)->orderBy('number')->get();
$labelBug->issues()->sync($issuesA->pluck('id')->all());
$issuesA[2]->delete(); // soft delete: `withCount('issues')` must not count it
$labelOtherTeam = App\Modules\Teams\Models\Label::query()->where('team_id', $b['team']->id)->firstOrFail();

write_fixture($outDir, 'inertia-team-labels.json', normalize_document($inertia('/teams/ENG/labels', $users['user_a']), 'root'));

$labelCalls = [];
/** The default error bag of the flashed `errors` (a ViewErrorBag, or its array form), as plain arrays. */
$flashErrors = static function (mixed $flashed): mixed {
    $bag = $flashed instanceof Illuminate\Support\ViewErrorBag ? $flashed->getBag('default') : (is_array($flashed) ? ($flashed['default'] ?? $flashed) : $flashed);

    $plain = json_decode(json_encode($bag, JSON_THROW_ON_ERROR), true, flags: JSON_THROW_ON_ERROR);

    return $plain['messages'] ?? $plain;
};
/**
 * One request as user_a. `$mode` is `json` (Accept: application/json, JSON body) or `inertia` (the
 * headers of an Inertia visit); a redirect's target is kept as `location`.
 */
$labelCall = static function (string $name, string $mode, string $method, string $uri, ?array $json = null, ?string $referer = 'http://localhost/teams/ENG/labels') use ($kernel, $users, $inertiaVersion, $flashErrors, &$labelCalls): HttpResponse {
    $auth = app('auth');
    $auth->shouldUse('web');
    $auth->guard('web')->setUser(App\Models\User::findOrFail($users['user_a']->id));
    $server = $mode === 'json'
        ? ['HTTP_ACCEPT' => 'application/json']
        : [
            'HTTP_ACCEPT' => 'text/html, application/xhtml+xml',
            'HTTP_X_INERTIA' => 'true',
            'HTTP_X_INERTIA_VERSION' => $inertiaVersion,
            'HTTP_X_REQUESTED_WITH' => 'XMLHttpRequest',
        ];
    $body = null;
    if ($json !== null) {
        $server['CONTENT_TYPE'] = 'application/json';
        $body = json_encode($json, JSON_THROW_ON_ERROR);
    }
    if ($referer !== null) {
        $server['HTTP_REFERER'] = $referer;
    }
    // One request per fresh session: `back()` without a Referer reads the session's previous URL,
    // and errors flashed by an earlier request must not show up here.
    app('session.store')->flush();
    $response = http($kernel, $method, $uri, $server, $body);
    $raw = (string) $response->getContent();
    $decoded = json_decode($raw);
    $flashed = app('session.store')->get('errors');
    $entry = [
        'name' => $name,
        'mode' => $mode,
        'request' => ['method' => $method, 'uri' => $uri, 'body' => $json],
        'status' => $response->getStatusCode(),
        'location' => $response->headers->get('Location'),
        'errors' => $response->isRedirection() && $flashed !== null ? $flashErrors($flashed) : null,
        'body' => $decoded !== null && str_contains((string) $response->headers->get('Content-Type'), 'json')
            ? normalize_document($decoded, 'label')
            : '',
    ];
    $labelCalls[] = $entry;

    return $response;
};

$longName = str_repeat('n', 81);
$labelCall('store_json_creates', 'json', 'POST', '/teams/ENG/labels', ['name' => 'Feature', 'color' => '#10b981', 'description' => 'New things']);
$labelCall('store_json_default_color', 'json', 'POST', '/teams/ENG/labels', ['name' => 'Docs']);
$labelCall('store_json_existing_name_returns_it', 'json', 'POST', '/teams/ENG/labels', ['name' => 'Feature', 'color' => '#000000']);
$labelCall('store_json_name_is_case_insensitive', 'json', 'POST', '/teams/ENG/labels', ['name' => 'BUG', 'color' => '#000000']);
$labelCall('store_json_lowercase_team_key', 'json', 'POST', '/teams/eng/labels', ['name' => 'Chore']);
$labelCall('store_json_name_is_trimmed', 'json', 'POST', '/teams/ENG/labels', ['name' => '  Spaced  ']);
$labelCall('store_json_validation_empty', 'json', 'POST', '/teams/ENG/labels', []);
$labelCall('store_json_validation_blank_name', 'json', 'POST', '/teams/ENG/labels', ['name' => '   ']);
$labelCall('store_json_validation_too_long', 'json', 'POST', '/teams/ENG/labels', ['name' => $longName, 'color' => '#1234567890', 'description' => str_repeat('d', 256)]);
$labelCall('store_json_validation_null_color', 'json', 'POST', '/teams/ENG/labels', ['name' => 'Nullcolor', 'color' => null]);
$labelCall('store_json_validation_non_string', 'json', 'POST', '/teams/ENG/labels', ['name' => ['x'], 'color' => 5, 'description' => 5]);
$labelCall('store_json_null_description_is_fine', 'json', 'POST', '/teams/ENG/labels', ['name' => 'Nodesc', 'description' => null]);
$labelCall('store_json_unknown_team', 'json', 'POST', '/teams/ZZZ/labels', ['name' => 'X']);
$labelCall('store_json_team_of_another_workspace', 'json', 'POST', '/teams/OPS/labels', ['name' => 'X']);
$labelCall('store_inertia_redirects_back', 'inertia', 'POST', '/teams/ENG/labels', ['name' => 'Viapage', 'color' => '#6366f1', 'description' => null]);
$labelCall('store_inertia_redirects_to_root_without_referer', 'inertia', 'POST', '/teams/ENG/labels', ['name' => 'Viapage2'], null);
$labelCall('store_inertia_validation_redirects_back', 'inertia', 'POST', '/teams/ENG/labels', ['name' => '']);
$labelCall('update_changes_fields', 'inertia', 'PATCH', '/labels/'.$labelFrontend->id, ['name' => 'front', 'color' => '#111111', 'description' => null]);
$labelCall('update_partial_only_color', 'inertia', 'PATCH', '/labels/'.$labelFrontend->id, ['color' => '#222222']);
$labelCall('update_empty_body_is_a_noop', 'inertia', 'PATCH', '/labels/'.$labelFrontend->id, []);
$labelCall('update_json_still_redirects', 'json', 'PATCH', '/labels/'.$labelFrontend->id, ['description' => 'again']);
$labelCall('update_json_validation_blank_name', 'json', 'PATCH', '/labels/'.$labelFrontend->id, ['name' => '']);
$labelCall('update_json_validation_null_color', 'json', 'PATCH', '/labels/'.$labelFrontend->id, ['color' => null]);
$labelCall('update_json_validation_too_long', 'json', 'PATCH', '/labels/'.$labelFrontend->id, ['name' => $longName, 'color' => '#1234567890', 'description' => str_repeat('d', 256)]);
$labelCall('update_inertia_validation_redirects_back', 'inertia', 'PATCH', '/labels/'.$labelFrontend->id, ['name' => '']);
$labelCall('update_to_a_taken_name_is_a_server_error', 'json', 'PATCH', '/labels/'.$labelFrontend->id, ['name' => 'backend']);
$labelCall('update_to_a_name_differing_in_case_only_is_a_server_error', 'json', 'PATCH', '/labels/'.$labelFrontend->id, ['name' => 'BACKEND']);
$labelCall('update_own_name_with_other_case_is_fine', 'json', 'PATCH', '/labels/'.$labelFrontend->id, ['name' => 'FRONT']);
$labelCall('update_unknown_label', 'json', 'PATCH', '/labels/999999', ['name' => 'x']);
$labelCall('update_label_of_another_workspace', 'json', 'PATCH', '/labels/'.$labelOtherTeam->id, ['name' => 'hacked']);
$labelCall('update_non_numeric_id', 'json', 'PATCH', '/labels/abc', ['name' => 'x']);
$labelCall('preview_is_a_server_error_in_php', 'json', 'GET', '/labels/'.$labelBug->id.'/preview');
$labelCall('preview_label_of_another_workspace', 'json', 'GET', '/labels/'.$labelOtherTeam->id.'/preview');
$labelCall('preview_unknown_label', 'json', 'GET', '/labels/999999/preview');
$labelCall('destroy_redirects_back', 'inertia', 'DELETE', '/labels/'.$labelFrontend->id);
$labelCall('destroy_again_is_not_found', 'json', 'DELETE', '/labels/'.$labelFrontend->id);
$labelCall('destroy_attached_label_removes_its_issue_labels', 'inertia', 'DELETE', '/labels/'.$labelBug->id);
$labelCall('destroy_label_of_another_workspace', 'json', 'DELETE', '/labels/'.$labelOtherTeam->id);
$labelCall('destroy_unknown_label', 'json', 'DELETE', '/labels/999999');
$labelCalls[] = [
    'name' => 'issue_labels_left_after_destroy',
    'mode' => 'db',
    'request' => ['method' => 'SELECT', 'uri' => 'issue_labels where label_id = <Bug>', 'body' => null],
    'status' => 200,
    'location' => null,
    'errors' => null,
    'body' => ['rows' => DB::table('issue_labels')->where('label_id', $labelBug->id)->count()],
];
write_fixture($outDir, 'labels-calls.json', $labelCalls);
DB::rollBack(); // the sections after this one count issues and labels
Carbon::setTestNow(Carbon::parse('2026-01-15 12:00:00', 'UTC'));
app('auth')->forgetGuards();

$checkpoint('9c. Workspace routes: what each answers (status, redirect, JSON, session, rows written)');
// ---------------------------------------------------------------------------
// 9c. Workspace routes: what each answers (status, redirect, JSON, session, rows written)
// ---------------------------------------------------------------------------
// The cases write: user_c (no workspace) creates workspaces, user_a edits Alpha Lab; all of it is
// rolled back at the end. Each case is one request as a signed-in user with a fresh array session.
DB::beginTransaction(); // user_c, the workspaces the cases create and the edits of Alpha Lab are rolled back
$userC = new App\Models\User(['name' => 'Cy Example', 'email' => 'cy@example.test', 'password' => 'password']);
$userC->forceFill(['email_verified_at' => Carbon::now()])->save();
$users['user_c'] = $userC;
$wsCases = [];
$wsSeen = [];
$wsState = static function (): array {
    $rows = [];
    foreach (App\Modules\Workspaces\Models\Workspace::query()->orderBy('id')->get() as $w) {
        $rows[] = [
            'name' => $w->name,
            'slug' => preg_replace('/-[a-z0-9]{6}$/', '-<suffix>', (string) $w->slug),
            'join_policy' => $w->join_policy,
            'owner' => App\Models\User::query()->whereKey($w->owner_user_id)->value('email'),
            'settings' => Illuminate\Support\Facades\DB::table('workspaces')->where('id', $w->id)->value('settings'),
            'members' => App\Modules\Workspaces\Models\WorkspaceMember::query()->where('workspace_id', $w->id)->orderBy('id')
                ->get()->map(fn ($m) => App\Models\User::query()->whereKey($m->user_id)->value('email').':'.$m->role)->all(),
            'teams' => Illuminate\Support\Facades\DB::table('teams')->where('workspace_id', $w->id)->orderBy('id')
                ->get()->map(fn ($t) => $t->name.'/'.$t->key.'/'.Illuminate\Support\Facades\DB::table('workflow_states')->where('team_id', $t->id)->count())->all(),
        ];
    }

    return $rows;
};
$wsCase = static function (string $name, string $as, string $method, string $uri, ?array $json = null, array $headers = []) use (&$wsCases, $kernel, &$users, $wsState, &$wsSeen): void {
    app('session')->driver()->flush();
    $auth = app('auth');
    $auth->forgetGuards();
    $auth->shouldUse('web');
    $auth->guard('web')->setUser(App\Models\User::findOrFail($users[$as]->id));
    app()->forgetInstance('current.workspace');
    $server = $headers;
    $body = null;
    if ($json !== null) {
        $server['CONTENT_TYPE'] = 'application/json';
        $body = json_encode($json, JSON_THROW_ON_ERROR);
    }
    $request = Request::create(BASE_URL.$uri, $method, [], [], [], $server, $body);
    $response = $kernel->handle($request);
    $snapshot = $wsState();
    $changed = array_values(array_filter($snapshot, static fn (array $row, int $i): bool => ($wsSeen[$i] ?? null) !== $row, ARRAY_FILTER_USE_BOTH));
    $wsSeen = $snapshot;
    $contentType = (string) $response->headers->get('Content-Type');
    $content = (string) $response->getContent();
    $entry = [
        'name' => $name,
        'as' => $as,
        'request' => ['method' => $method, 'uri' => $uri, 'headers' => $headers, 'body' => $json],
        'status' => $response->getStatusCode(),
        'location' => $response->headers->get('Location') !== null
            ? str_replace('//'.parse_url(BASE_URL, PHP_URL_HOST), '//<host>', (string) $response->headers->get('Location'))
            : null,
        'json' => str_contains($contentType, 'json') ? json_decode($content) : null,
        'session_workspace' => $request->hasSession()
            ? preg_replace('/-[a-z0-9]{6}$/', '-<suffix>', (string) App\Modules\Workspaces\Models\Workspace::query()->whereKey($request->session()->get('current_workspace_id'))->value('slug')) ?: null
            : null,
        'changed' => $changed,
    ];
    $wsCases[] = $entry;
    $auth->forgetGuards();
};
$jsonAccept = ['HTTP_ACCEPT' => 'application/json'];
$htmlFrom = static fn (string $from): array => ['HTTP_REFERER' => BASE_URL.$from];
$inertiaHeaders = ['HTTP_ACCEPT' => 'text/html, application/xhtml+xml', 'HTTP_X_INERTIA' => 'true', 'HTTP_X_INERTIA_VERSION' => $inertiaVersion, 'HTTP_X_REQUESTED_WITH' => 'XMLHttpRequest'];

// A user with no workspace.
$wsCase('loner_issues_page', 'user_c', 'GET', '/issues', null, ['HTTP_ACCEPT' => 'text/html']);
$wsCase('loner_issues_inertia', 'user_c', 'GET', '/issues', null, $inertiaHeaders);
$wsCase('loner_issues_json', 'user_c', 'GET', '/issues', null, $jsonAccept);
$wsCase('loner_members_query_json', 'user_c', 'GET', '/workspace/members?json=1');
$wsCase('loner_members_accept_json', 'user_c', 'GET', '/workspace/members', null, $jsonAccept);
$wsCase('loner_settings', 'user_c', 'GET', '/workspace/settings');
$wsCase('loner_dashboard', 'user_c', 'GET', '/dashboard');
$wsCase('loner_unknown_url', 'user_c', 'GET', '/no-such-page');
$wsCase('loner_oauth_authorize', 'user_c', 'GET', '/oauth/authorize');
$wsCase('loner_onboarding', 'user_c', 'GET', '/onboarding');
$wsCase('loner_switch_unknown', 'user_c', 'POST', '/workspace/switch?workspace=alpha-lab');
$wsCase('loner_patch_alpha', 'user_c', 'PATCH', '/workspace/alpha-lab', ['name' => 'Hijack'], $jsonAccept);

// Creating a workspace.
$wsCase('store_no_name', 'user_c', 'POST', '/workspaces', [], $jsonAccept);
$wsCase('store_null_name', 'user_c', 'POST', '/workspaces', ['name' => null], $jsonAccept);
$wsCase('store_blank_name', 'user_c', 'POST', '/workspaces', ['name' => '   '], $jsonAccept);
$wsCase('store_long_name', 'user_c', 'POST', '/workspaces', ['name' => str_repeat('a', 61)], $jsonAccept);
$wsCase('store_name_60', 'user_c', 'POST', '/workspaces', ['name' => str_repeat('é', 60)], $jsonAccept + ['HTTP_X_INERTIA' => 'false']);
$wsCase('store_name_array', 'user_c', 'POST', '/workspaces', ['name' => ['x']], $jsonAccept);
$wsCase('store_bad_policy', 'user_c', 'POST', '/workspaces', ['name' => 'X', 'join_policy' => 'superadmin'], $jsonAccept);
$wsCase('store_null_policy', 'user_c', 'POST', '/workspaces', ['name' => 'X', 'join_policy' => null], $jsonAccept);
$wsCase('store_long_team_name', 'user_c', 'POST', '/workspaces', ['name' => 'X', 'team_name' => str_repeat('t', 81)], $jsonAccept);
$wsCase('store_null_team_name', 'user_c', 'POST', '/workspaces', ['name' => 'X', 'team_name' => null], $jsonAccept);
$wsCase('store_long_team_key', 'user_c', 'POST', '/workspaces', ['name' => 'X', 'team_key' => 'ABCDEFGHI'], $jsonAccept);
$wsCase('store_ui_payload_empty_optionals', 'user_c', 'POST', '/workspaces', ['name' => 'X', 'join_policy' => 'request', 'team_name' => '', 'team_key' => ''], $jsonAccept);
$wsCase('store_name_number', 'user_c', 'POST', '/workspaces', ['name' => 123], $jsonAccept);
$wsCase('store_team_name_array', 'user_c', 'POST', '/workspaces', ['name' => 'X', 'team_name' => ['x']], $jsonAccept);
$wsCase('store_team_name_number', 'user_c', 'POST', '/workspaces', ['name' => 'X', 'team_name' => 5], $jsonAccept);
$wsCase('store_team_key_array', 'user_c', 'POST', '/workspaces', ['name' => 'X', 'team_key' => ['x']], $jsonAccept);
$wsCase('store_minimal', 'user_c', 'POST', '/workspaces', ['name' => 'Cy Space'], $htmlFrom('/onboarding'));
$wsCase('store_same_name_again', 'user_c', 'POST', '/workspaces', ['name' => 'Cy Space', 'join_policy' => 'open', 'team_name' => 'Core', 'team_key' => 'c-o re!'], $htmlFrom('/onboarding'));
$wsCase('store_accented_name', 'user_a', 'POST', '/workspaces', ['name' => '  Ñandú & Co.  ', 'team_key' => ''], $htmlFrom('/onboarding'));
$wsCase('store_symbols_name', 'user_a', 'POST', '/workspaces', ['name' => '!!!', 'join_policy' => 'private'], $htmlFrom('/onboarding'));
for ($i = 0; $i < 9; $i++) {
    $wsCase('store_fill_'.$i, 'user_b', 'POST', '/workspaces', ['name' => 'Fill '.$i], $htmlFrom('/onboarding'));
}
$wsCase('store_limit_reached', 'user_b', 'POST', '/workspaces', ['name' => 'One too many'], $jsonAccept);

// Switching.
$wsCase('switch_foreign', 'user_a', 'POST', '/workspace/switch?workspace=beta-works');
$wsCase('switch_unknown', 'user_a', 'POST', '/workspace/switch?workspace=no-such-workspace');
$wsCase('switch_missing', 'user_a', 'POST', '/workspace/switch');
$wsCase('switch_blank', 'user_a', 'POST', '/workspace/switch?workspace=');
$wsCase('switch_blank_query_own_body', 'user_a', 'POST', '/workspace/switch?workspace=', ['workspace' => 'alpha-lab']);
$wsCase('switch_own_query', 'user_a', 'POST', '/workspace/switch?workspace=alpha-lab');
$wsCase('switch_own_body', 'user_a', 'POST', '/workspace/switch', ['workspace' => 'alpha-lab']);
$wsCase('switch_foreign_body', 'user_a', 'POST', '/workspace/switch', ['workspace' => 'beta-works']);
$wsCase('switch_get_not_allowed', 'user_a', 'GET', '/workspace/switch?workspace=alpha-lab');

// Editing. user_c is made a plain member of Alpha Lab first.
App\Modules\Workspaces\Models\WorkspaceMember::create([
    'workspace_id' => $a['workspace']->id,
    'user_id' => $userC->id,
    'role' => 'member',
    'joined_at' => Carbon::now(),
]);
$wsCase('update_as_member', 'user_c', 'PATCH', '/workspace/alpha-lab', ['name' => 'Hijack'], $jsonAccept);
$wsCase('update_as_member_invalid_body', 'user_c', 'PATCH', '/workspace/alpha-lab', ['name' => ''], $jsonAccept);
$wsCase('update_foreign_slug', 'user_a', 'PATCH', '/workspace/beta-works', ['name' => 'Hijack'], $jsonAccept);
$wsCase('update_foreign_slug_invalid_body', 'user_a', 'PATCH', '/workspace/beta-works', ['name' => ''], $jsonAccept);
$wsCase('update_unknown_slug', 'user_a', 'PATCH', '/workspace/no-such-workspace', ['name' => 'Hijack'], $jsonAccept);
$wsCase('update_bad_slug_chars', 'user_a', 'PATCH', '/workspace/bad_slug', ['name' => 'Hijack'], $jsonAccept);
$wsCase('update_empty_body', 'user_a', 'PATCH', '/workspace/alpha-lab', [], $htmlFrom('/workspace/settings'));
$wsCase('update_rename', 'user_a', 'PATCH', '/workspace/alpha-lab', ['name' => 'Alpha Renamed'], $htmlFrom('/workspace/settings'));
$wsCase('update_blank_name', 'user_a', 'PATCH', '/workspace/alpha-lab', ['name' => ''], $jsonAccept);
$wsCase('update_null_name', 'user_a', 'PATCH', '/workspace/alpha-lab', ['name' => null], $jsonAccept);
$wsCase('update_long_name', 'user_a', 'PATCH', '/workspace/alpha-lab', ['name' => str_repeat('a', 61)], $jsonAccept);
$wsCase('update_color', 'user_a', 'PATCH', '/workspace/alpha-lab', ['color' => 'abc'], $htmlFrom('/workspace/settings'));
$wsCase('update_color_hash', 'user_a', 'PATCH', '/workspace/alpha-lab', ['color' => '#AbCdEf12'], $htmlFrom('/workspace/settings'));
$wsCase('update_color_invalid', 'user_a', 'PATCH', '/workspace/alpha-lab', ['color' => 'zzz'], $jsonAccept);
$wsCase('update_color_too_long', 'user_a', 'PATCH', '/workspace/alpha-lab', ['color' => '#123456789'], $jsonAccept);
$wsCase('update_telegram', 'user_a', 'PATCH', '/workspace/alpha-lab', ['telegram_enabled' => true, 'telegram_chat_id' => '-100ABC'], $htmlFrom('/workspace/settings'));
$wsCase('update_telegram_keeps_color', 'user_a', 'PATCH', '/workspace/alpha-lab', ['telegram_chat_id' => '-200'], $htmlFrom('/workspace/settings'));
$wsCase('update_telegram_enabled_string_one', 'user_a', 'PATCH', '/workspace/alpha-lab', ['telegram_enabled' => '0'], $htmlFrom('/workspace/settings'));
$wsCase('update_telegram_enabled_invalid', 'user_a', 'PATCH', '/workspace/alpha-lab', ['telegram_enabled' => 'yes'], $jsonAccept);
$wsCase('update_telegram_enabled_null', 'user_a', 'PATCH', '/workspace/alpha-lab', ['telegram_enabled' => null], $jsonAccept);
$wsCase('update_chat_id_too_long', 'user_a', 'PATCH', '/workspace/alpha-lab', ['telegram_chat_id' => str_repeat('1', 65)], $jsonAccept);
$wsCase('update_chat_id_array', 'user_a', 'PATCH', '/workspace/alpha-lab', ['telegram_chat_id' => ['x']], $jsonAccept);
$wsCase('update_chat_id_number', 'user_a', 'PATCH', '/workspace/alpha-lab', ['telegram_chat_id' => 123], $jsonAccept);
$wsCase('update_name_array', 'user_a', 'PATCH', '/workspace/alpha-lab', ['name' => ['x']], $jsonAccept);
$wsCase('update_color_number', 'user_a', 'PATCH', '/workspace/alpha-lab', ['color' => 123], $jsonAccept);
$wsCase('update_chat_id_cleared', 'user_a', 'PATCH', '/workspace/alpha-lab', ['telegram_chat_id' => ''], $htmlFrom('/workspace/settings'));
$wsCase('update_color_cleared', 'user_a', 'PATCH', '/workspace/alpha-lab', ['color' => null], $htmlFrom('/workspace/settings'));
$wsCase('update_ignores_slug_and_owner', 'user_a', 'PATCH', '/workspace/alpha-lab', ['slug' => 'taken', 'owner_user_id' => 999, 'join_policy' => 'open', 'id' => 5, 'logo_url' => 'http://x'], $htmlFrom('/workspace/settings'));
// The requests stay as sent (an id-like key such as `telegram_chat_id` must keep its number); the answers are normalised.
$wsAnswers = normalize_document(array_map(static fn (array $case): array => array_diff_key($case, ['request' => true]), $wsCases), 'root');
$wsFixture = [];
foreach ($wsCases as $i => $case) {
    $answer = $wsAnswers[$i];
    $wsFixture[] = ['name' => $answer['name'], 'as' => $answer['as'], 'request' => $case['request']] + $answer;
}
write_fixture($outDir, 'workspaces-http.json', $wsFixture);

DB::rollBack();
unset($users['user_c']);
app('auth')->forgetGuards();

$checkpoint('10. Teams (Task 1.6): the write routes, the member routes and their pages');
// ---------------------------------------------------------------------------
// 10. Teams (Task 1.6): the write routes, the member routes and their pages
// ---------------------------------------------------------------------------
// It creates teams and workspace members inside its own transaction, rolled back at the end, so no
// other section sees them. Requests are JSON (`Accept: application/json`)
// so a failed validation is a 422 with its messages instead of a flash; a redirect is recorded as
// its status and `location` (the request's Referer). `snapshot` is the team the case is about, read
// back from the database after the request: its columns, its states and its members.
fwrite(STDERR, "Teams...\n");
$makeUser = static function (string $name, string $email): App\Models\User {
    $user = new App\Models\User(['name' => $name, 'email' => $email, 'password' => 'password']);
    $user->forceFill(['email_verified_at' => Carbon::now()])->save();

    return $user;
};
/** Four more users: cleo (member of Alpha Lab), dan (admin), eve (no workspace) and gus (guest). The invitations section builds the same cast. */
$seedAlphaCast = static function () use ($makeUser, $a): array {
    $cleo = $makeUser('Cleo Example', 'cleo@example.test');
    $dan = $makeUser('Dan Example', 'dan@example.test');
    $eve = $makeUser('Eve Example', 'eve@example.test');
    $gus = $makeUser('Gus Example', 'gus@example.test');
    foreach ([[$cleo, 'member'], [$dan, 'admin'], [$gus, 'guest']] as [$member, $role]) {
        App\Modules\Workspaces\Models\WorkspaceMember::create([
            'workspace_id' => $a['workspace']->id,
            'user_id' => $member->id,
            'role' => $role,
            'joined_at' => Carbon::now(),
        ]);
    }

    return [$cleo, $dan, $eve, $gus];
};
DB::beginTransaction(); // the cast, the teams and the memberships are rolled back
[$cleo, $dan, $eve, $gus] = $seedAlphaCast();
$teamUsers = ['ada' => $a['user'], 'ben' => $b['user'], 'cleo' => $cleo, 'dan' => $dan, 'eve' => $eve, 'gus' => $gus];

// The in-process session store keeps its attributes from one request to the next (a new id does not
// empty it), so the workspace one user resolved would stick to the next user: empty it first.
$teamsAs = static function (string $who, string $method, string $uri, ?array $json) use ($kernel, $teamUsers): HttpResponse {
    app('session.store')->flush();
    $auth = app('auth');
    $auth->shouldUse('web');
    $auth->guard('web')->setUser(App\Models\User::findOrFail($teamUsers[$who]->id));
    $server = ['HTTP_ACCEPT' => 'application/json', 'HTTP_REFERER' => BASE_URL.'/workspace/teams'];
    $body = null;
    if ($json !== null) {
        $server['CONTENT_TYPE'] = 'application/json';
        $body = json_encode($json, JSON_THROW_ON_ERROR);
    }

    return http($kernel, $method, $uri, $server, $body);
};

$snapTeam = static function (int $workspaceId, string $key): ?array {
    $team = App\Modules\Teams\Models\Team::query()->withoutGlobalScopes()
        ->where('workspace_id', $workspaceId)->where('key', $key)->first();
    if ($team === null) {
        return null;
    }

    return [
        'name' => $team->name,
        'key' => $team->key,
        'description' => $team->description,
        'icon' => $team->icon,
        'color' => $team->color,
        'private' => (bool) $team->private,
        'github_repo_full_name' => $team->github_repo_full_name,
        'issue_counter' => (int) $team->issue_counter,
        'states' => App\Modules\Teams\Models\WorkflowState::query()->where('team_id', $team->id)
            ->orderBy('position')->orderBy('id')->get()
            ->map(fn ($s): array => ['name' => $s->name, 'type' => $s->type, 'color' => $s->color, 'position' => (int) $s->position, 'description' => $s->description])->all(),
        'members' => App\Modules\Teams\Models\TeamMember::query()->where('team_id', $team->id)
            ->orderBy('user_id')->get()
            ->map(fn ($m): array => ['email' => App\Models\User::find($m->user_id)->email, 'role' => $m->role])->all(),
    ];
};

$teamCases = [];
$teamCase = static function (string $name, string $who, string $method, string $uri, ?array $json, ?array $snapshot = null) use (&$teamCases, $teamsAs, $snapTeam, $a, $b, $teamUsers): void {
    $response = $teamsAs($who, $method, $uri, $json);
    $raw = (string) $response->getContent();
    // Users are recorded by name (`@cleo`): their ids differ from one database to the next.
    $label = static function (mixed $id) use ($teamUsers): mixed {
        foreach ($teamUsers as $key => $user) {
            if ($user->id === $id) {
                return '@'.$key;
            }
        }

        return $id;
    };
    $recordedUri = preg_replace_callback('#/members/(\d+)$#', static fn (array $m): string => '/members/'.$label((int) $m[1]), $uri);
    $recordedBody = $json;
    if (is_array($recordedBody) && array_key_exists('user_id', $recordedBody)) {
        $recordedBody['user_id'] = $label($recordedBody['user_id']);
    }
    $entry = ['name' => $name, 'as' => $who, 'method' => $method, 'uri' => $recordedUri, 'body' => $recordedBody, 'status' => $response->getStatusCode()];
    if ($response->isRedirection()) {
        $entry['location'] = $response->headers->get('Location');
    } else {
        $entry['response'] = $raw === '' ? '' : json_decode($raw, true);
    }
    if ($snapshot !== null) {
        $entry['snapshot_of'] = $snapshot;
        $entry['snapshot'] = $snapTeam(($snapshot[0] === 'a' ? $a['workspace'] : $b['workspace'])->id, $snapshot[1]);
    }
    $teamCases[] = $entry;
};

$teamCase('store_name_only', 'ada', 'POST', '/teams', ['name' => 'Design'], ['a', 'DES']);
$teamCase('store_multiword_name', 'ada', 'POST', '/teams', ['name' => 'Patient Care Platform'], ['a', 'PCP']);
$teamCase('store_colliding_generated_key', 'ada', 'POST', '/teams', ['name' => 'Engineering'], ['a', 'ENG2']);
$teamCase('store_explicit_key_is_normalized', 'ada', 'POST', '/teams', ['name' => 'Whatever', 'key' => 'my-key!'], ['a', 'MYKEY']);
$teamCase('store_symbols_only_name', 'ada', 'POST', '/teams', ['name' => '!!!'], ['a', 'TEAM']);
$teamCase('store_name_zero', 'ada', 'POST', '/teams', ['name' => '0'], ['a', 'TEAM2']);
$teamCase('store_color_and_icon', 'ada', 'POST', '/teams', ['name' => 'Zed', 'color' => 'abc', 'icon' => 'rocket'], ['a', 'ZED']);
$teamCase('store_lowercase_key', 'ada', 'POST', '/teams', ['name' => 'Lower', 'key' => 'low'], ['a', 'LOW']);
$teamCase('store_blank_key_is_generated', 'ada', 'POST', '/teams', ['name' => 'Blank Key', 'key' => ''], ['a', 'BK']);
$teamCase('store_duplicate_key', 'ada', 'POST', '/teams', ['name' => 'Another', 'key' => 'eng'], ['a', 'ENG']);
$teamCase('store_same_key_in_another_workspace', 'ben', 'POST', '/teams', ['name' => 'Engineering', 'key' => 'ENG'], ['b', 'ENG']);
$teamCase('store_every_field_invalid', 'ada', 'POST', '/teams', ['name' => '', 'key' => 'TOOLONGKEY', 'color' => 'nothex!', 'icon' => str_repeat('x', 33)]);
$teamCase('store_name_too_long', 'ada', 'POST', '/teams', ['name' => str_repeat('n', 81)]);
$teamCase('store_missing_name', 'ada', 'POST', '/teams', []);
$teamCase('store_as_admin', 'dan', 'POST', '/teams', ['name' => 'Quality'], ['a', 'QUA']);
$teamCase('store_as_member_forbidden', 'cleo', 'POST', '/teams', ['name' => 'Nope']);
$teamCase('store_as_guest_forbidden', 'gus', 'POST', '/teams', ['name' => 'Nope']);

$teamCase('update_name', 'ada', 'PATCH', '/teams/ENG', ['name' => 'Engineering Renamed'], ['a', 'ENG']);
$teamCase('update_color_gets_a_hash', 'ada', 'PATCH', '/teams/ENG', ['color' => 'ff0000'], ['a', 'ENG']);
$teamCase('update_icon', 'ada', 'PATCH', '/teams/ENG', ['icon' => 'rocket'], ['a', 'ENG']);
$teamCase('update_key_is_ignored', 'ada', 'PATCH', '/teams/ENG', ['key' => 'NEW', 'name' => 'still works'], ['a', 'ENG']);
$teamCase('update_description_and_repo', 'ada', 'PATCH', '/teams/ENG', ['description' => 'The platform team', 'github_repo_full_name' => 'acme/platform'], ['a', 'ENG']);
$teamCase('update_blank_repo_clears_it', 'ada', 'PATCH', '/teams/ENG', ['github_repo_full_name' => ''], ['a', 'ENG']);
$teamCase('update_bad_repo', 'ada', 'PATCH', '/teams/ENG', ['github_repo_full_name' => 'not a repo'], ['a', 'ENG']);
$teamCase('update_description_too_long', 'ada', 'PATCH', '/teams/ENG', ['description' => str_repeat('d', 501)], ['a', 'ENG']);
$teamCase('update_every_field_invalid', 'ada', 'PATCH', '/teams/ENG', ['name' => str_repeat('n', 81), 'color' => 'zz', 'icon' => str_repeat('x', 33)], ['a', 'ENG']);
$teamCase('update_blank_name', 'ada', 'PATCH', '/teams/ENG', ['name' => ''], ['a', 'ENG']);
$teamCase('update_null_color_fails', 'ada', 'PATCH', '/teams/ENG', ['color' => null], ['a', 'ENG']);
$teamCase('update_empty_body', 'ada', 'PATCH', '/teams/ENG', [], ['a', 'ENG']);
$teamCase('update_lowercase_url_key', 'ada', 'PATCH', '/teams/eng', ['icon' => 'bolt'], ['a', 'ENG']);
$teamCase('update_as_plain_member', 'cleo', 'PATCH', '/teams/ENG', ['name' => 'Renamed By Member'], ['a', 'ENG']);
$teamCase('update_unknown_team', 'ada', 'PATCH', '/teams/XXX', ['name' => 'doomed']);
$teamCase('update_team_of_another_workspace', 'ada', 'PATCH', '/teams/OPS', ['name' => 'doomed'], ['b', 'OPS']);
$teamCase('update_key_with_a_dash_is_no_route', 'ada', 'PATCH', '/teams/E-NG', ['name' => 'doomed']);

$teamCase('members_add_lead', 'ada', 'POST', '/teams/ENG/members', ['user_id' => $cleo->id, 'role' => 'lead'], ['a', 'ENG']);
$teamCase('members_add_again_keeps_the_first_role', 'ada', 'POST', '/teams/ENG/members', ['user_id' => $cleo->id, 'role' => 'member'], ['a', 'ENG']);
$teamCase('members_add_as_admin', 'dan', 'POST', '/teams/eng/members', ['user_id' => $dan->id, 'role' => 'member'], ['a', 'ENG']);
$teamCase('members_add_user_outside_the_workspace', 'ada', 'POST', '/teams/ENG/members', ['user_id' => $eve->id, 'role' => 'member'], ['a', 'ENG']);
$teamCase('members_add_user_of_another_workspace', 'ada', 'POST', '/teams/ENG/members', ['user_id' => $b['user']->id, 'role' => 'member'], ['a', 'ENG']);
$teamCase('members_add_unknown_user', 'ada', 'POST', '/teams/ENG/members', ['user_id' => 999999, 'role' => 'member']);
$teamCase('members_add_bad_role', 'ada', 'POST', '/teams/ENG/members', ['user_id' => $gus->id, 'role' => 'owner']);
$teamCase('members_add_nothing', 'ada', 'POST', '/teams/ENG/members', []);
$teamCase('members_add_zero_user', 'ada', 'POST', '/teams/ENG/members', ['user_id' => 0, 'role' => 'member']);
$teamCase('members_add_text_user', 'ada', 'POST', '/teams/ENG/members', ['user_id' => 'abc', 'role' => 'member']);
$teamCase('members_add_as_plain_member', 'cleo', 'POST', '/teams/ENG/members', ['user_id' => $gus->id, 'role' => 'member']);
$teamCase('members_add_as_guest', 'gus', 'POST', '/teams/ENG/members', ['user_id' => $gus->id, 'role' => 'member']);
$teamCase('members_add_unknown_team', 'ada', 'POST', '/teams/XXX/members', ['user_id' => $gus->id, 'role' => 'member']);
$teamCase('members_add_to_team_of_another_workspace', 'ada', 'POST', '/teams/OPS/members', ['user_id' => $gus->id, 'role' => 'member'], ['b', 'OPS']);
$teamCase('members_add_unknown_team_as_plain_member', 'cleo', 'POST', '/teams/XXX/members', ['user_id' => $gus->id, 'role' => 'member']);
$teamCase('members_remove', 'ada', 'DELETE', '/teams/ENG/members/'.$dan->id, null, ['a', 'ENG']);
$teamCase('members_remove_someone_who_is_not_a_member', 'ada', 'DELETE', '/teams/ENG/members/'.$gus->id, null, ['a', 'ENG']);
$teamCase('members_remove_the_last_lead', 'ada', 'DELETE', '/teams/ENG/members/'.$cleo->id, null, ['a', 'ENG']);
$teamCase('members_remove_as_plain_member', 'cleo', 'DELETE', '/teams/ENG/members/'.$dan->id, null);
$teamCase('members_remove_non_numeric_user', 'ada', 'DELETE', '/teams/ENG/members/abc', null);
$teamCase('members_remove_from_team_of_another_workspace', 'ada', 'DELETE', '/teams/OPS/members/'.$b['user']->id, null, ['b', 'OPS']);
$teamCase('members_remove_unknown_team', 'ada', 'DELETE', '/teams/XXX/members/'.$cleo->id, null);

write_fixture($outDir, 'teams-write.json', $teamCases);

// The pages, once more members exist: ENG gets Cleo as lead, Dan as member and Ada as member, and
// is marked private (no route sets that); workspace B's OPS stays as seeded.
$teamCases = [];
$teamCase('members_add_lead_again', 'ada', 'POST', '/teams/ENG/members', ['user_id' => $cleo->id, 'role' => 'lead']);
$teamCase('members_add_dan', 'ada', 'POST', '/teams/ENG/members', ['user_id' => $dan->id, 'role' => 'member']);
$teamCase('members_add_ada', 'ada', 'POST', '/teams/ENG/members', ['user_id' => $a['user']->id, 'role' => 'member']);
App\Modules\Teams\Models\Team::query()->withoutGlobalScopes()
    ->where('workspace_id', $a['workspace']->id)->where('key', 'ENG')->update(['private' => true]);
$teamCases = [];
$teamCase('workspace_teams_json_as_owner', 'ada', 'GET', '/workspace/teams?json=1', null);
$teamCase('workspace_teams_json_by_accept_header', 'cleo', 'GET', '/workspace/teams', null);
$teamCase('workspace_teams_json_of_workspace_b', 'ben', 'GET', '/workspace/teams?json=1', null);
write_fixture($outDir, 'teams-json.json', $teamCases);

foreach ([
    'inertia-teams-settings.json' => ['/teams/ENG/settings', 'ada'],
    'inertia-teams-members.json' => ['/teams/ENG/members', 'ada'],
    'inertia-teams-members-as-member.json' => ['/teams/ENG/members', 'cleo'],
    'inertia-workspace-teams.json' => ['/workspace/teams', 'ada'],
    'inertia-workspace-teams-as-guest.json' => ['/workspace/teams', 'gus'],
] as $file => [$uri, $who]) {
    app('session.store')->flush();
    write_fixture($outDir, $file, normalize_document($inertia($uri, $teamUsers[$who]), 'root'));
}
DB::rollBack();
app('cache')->flush();
app('auth')->forgetGuards();

$checkpoint('10b. Invitations, join requests, discovery and user search (Task 1.5)');
// ---------------------------------------------------------------------------
// 10b. Invitations, join requests, discovery and user search (Task 1.5)
// ---------------------------------------------------------------------------
// Runs after the teams section and before GitHub sign-in: it adds users, workspaces and memberships,
// which the shared props of earlier pages would show. One stateful run of cases on a cast built here
// (the Rust replay builds the same cast and runs the cases in order). Every request is JSON
// (`Accept: application/json`, Referer `/workspace/members`): a failed validation is a 422 with its
// messages, a redirect is recorded as its `location` and the errors it flashed. After each case the
// relevant state is read back (`state`), with the mails the request sent and what the session holds.
fwrite(STDERR, "Workspace invitations, join requests, discovery...\n");
DB::beginTransaction(); // everything below, including the cast, is rolled back
[$cleo, $dan, $eve, $gus] = $seedAlphaCast();
Carbon::setTestNow(Carbon::parse('2026-01-15 14:00:00', 'UTC'));
$InvWorkspace = App\Modules\Workspaces\Models\Workspace::class;
$InvMember = App\Modules\Workspaces\Models\WorkspaceMember::class;
$InvInvitation = App\Modules\Workspaces\Models\WorkspaceInvitation::class;
$InvRequest = App\Modules\Workspaces\Models\WorkspaceJoinRequest::class;

$cast = ['ada' => $a['user'], 'ben' => $b['user'], 'cleo' => $cleo, 'dan' => $dan, 'eve' => $eve, 'gus' => $gus];
$newCast = static function (string $key, bool $verified = true) use (&$cast): App\Models\User {
    $user = new App\Models\User(['name' => ucfirst($key).' Example', 'email' => $key.'@example.test', 'password' => 'password']);
    if ($verified) {
        $user->forceFill(['email_verified_at' => Carbon::now()]);
    }
    $user->save();

    return $cast[$key] = $user;
};
$newWorkspace = static function (string $name, string $slug, string $policy, string $ownerKey) use ($newCast, $InvWorkspace, $InvMember): App\Modules\Workspaces\Models\Workspace {
    $owner = $newCast($ownerKey);
    $workspace = $InvWorkspace::create(['name' => $name, 'slug' => $slug, 'owner_user_id' => $owner->id, 'join_policy' => $policy]);
    $InvMember::create(['workspace_id' => $workspace->id, 'user_id' => $owner->id, 'role' => 'owner', 'joined_at' => Carbon::now()]);

    return $workspace;
};
$wsOpen = $newWorkspace('Door Open', 'door-open', 'open', 'omar');
$wsRequest = $newWorkspace('Door Request', 'door-request', 'request', 'olga');
$wsPrivate = $newWorkspace('Door Private', 'door-private', 'private', 'pia');
foreach ([['ned', 'admin'], ['rae', 'member']] as [$key, $role]) {
    $InvMember::create(['workspace_id' => $wsRequest->id, 'user_id' => $newCast($key)->id, 'role' => $role, 'joined_at' => Carbon::now()]);
}
foreach (['fay', 'gil', 'hal', 'jon', 'kay', 'lou', 'mia'] as $key) {
    $newCast($key);
}
$newCast('ivy', false); // an unverified address

// A rejected request that lou will make again.
$InvRequest::create(['workspace_id' => $wsRequest->id, 'user_id' => $cast['lou']->id, 'status' => 'rejected', 'responded_by_user_id' => $cast['ned']->id, 'responded_at' => Carbon::now()]);

// Invitations with known tokens (the one `invite` writes gets a random one).
$invIds = [];
$mkInvite = static function (string $key, App\Modules\Workspaces\Models\Workspace $workspace, string $email, string $role, string $char, string $by, array $over = []) use (&$invIds, $InvInvitation, &$cast): void {
    $invIds[$key] = $InvInvitation::create(array_merge([
        'workspace_id' => $workspace->id,
        'email' => $email,
        'role' => $role,
        'token' => str_repeat($char, 64),
        'invited_by_user_id' => $cast[$by]->id,
        'expires_at' => Carbon::now()->addDays(3),
    ], $over))->id;
};
$mkInvite('tok_a', $a['workspace'], 'newbie@example.test', 'member', 'a', 'ada');
$mkInvite('tok_b', $a['workspace'], 'newbie2@example.test', 'admin', 'b', 'ada');
$mkInvite('tok_c', $a['workspace'], 'newbie3@example.test', 'member', 'c', 'ada', ['accepted_at' => Carbon::now()]);
$mkInvite('tok_d', $a['workspace'], 'newbie4@example.test', 'member', 'd', 'ada', ['expires_at' => Carbon::now()->subDay()]);
$mkInvite('tok_e', $a['workspace'], 'newbie5@example.test', 'member', 'e', 'ada', ['declined_at' => Carbon::now()]);
$mkInvite('fay', $a['workspace'], 'fay@example.test', 'admin', 'f', 'ada');
$mkInvite('gil_a', $a['workspace'], 'gil@example.test', 'admin', 'g', 'ada');
$mkInvite('gil_b', $b['workspace'], 'gil@example.test', 'member', 'h', 'ben');
$mkInvite('gil_open', $wsOpen, 'gil@example.test', 'member', 'i', 'omar', ['declined_at' => Carbon::now()]);
$mkInvite('gil_private', $wsPrivate, 'gil@example.test', 'member', 'j', 'pia', ['expires_at' => Carbon::now()->subDay()]);
$mkInvite('gil_request', $wsRequest, 'gil@example.test', 'member', 'k', 'olga', ['accepted_at' => Carbon::now()]);
$mkInvite('ivy_b', $b['workspace'], 'ivy@example.test', 'member', 'l', 'ben');
$mkInvite('lou_declined', $a['workspace'], 'lou@example.test', 'member', 'm', 'ada', ['declined_at' => Carbon::now()]);

$invMailsPlaceholders = static function (array $mail) use ($mailPlaceholders): array {
    $mail = $mailPlaceholders($mail, 0);
    array_walk_recursive($mail, static function (mixed &$value): void {
        if (is_string($value)) {
            $value = preg_replace('#/invite/[A-Za-z0-9]{64}#', '/invite/<token>', $value);
        }
    });

    return $mail;
};

/** What the cases are about, read back from the database: sorted, with emails and slugs instead of ids. */
$invState = static function () use ($InvWorkspace, $InvMember, $InvInvitation, $InvRequest): array {
    $email = static fn (?int $id): ?string => $id === null ? null : App\Models\User::query()->find($id)?->email;
    $slug = static fn (int $id): string => $InvWorkspace::query()->findOrFail($id)->slug;
    $members = $InvMember::query()->get()->map(fn ($m): string => $slug($m->workspace_id).': '.$email($m->user_id).':'.$m->role)->all();
    sort($members);
    $invitations = $InvInvitation::query()->get()->map(fn ($i): array => [
        'workspace' => $slug($i->workspace_id),
        'email' => $i->email,
        'role' => $i->role,
        'invited_by' => $email($i->invited_by_user_id),
        'expires_at' => $i->expires_at->format('Y-m-d H:i:s'),
        'accepted' => $i->accepted_at !== null,
        'declined' => $i->declined_at !== null,
    ])->all();
    usort($invitations, static fn (array $x, array $y): int => [$x['workspace'], $x['email']] <=> [$y['workspace'], $y['email']]);
    $requests = $InvRequest::query()->get()->map(fn ($r): array => [
        'workspace' => $slug($r->workspace_id),
        'email' => $email($r->user_id),
        'status' => $r->status,
        'responded_by' => $email($r->responded_by_user_id),
        'responded' => $r->responded_at !== null,
    ])->all();
    usort($requests, static fn (array $x, array $y): int => [$x['workspace'], $x['email']] <=> [$y['workspace'], $y['email']]);
    $users = App\Models\User::query()->get()->map(fn ($u): array => [
        'email' => $u->email,
        'name' => $u->name,
        'verified' => $u->email_verified_at !== null,
    ])->all();
    usort($users, static fn (array $x, array $y): int => $x['email'] <=> $y['email']);

    return compact('members', 'invitations', 'requests', 'users');
};

$invResolve = static function (string $uri) use (&$invIds, $cast, $InvRequest): string {
    return preg_replace_callback('/\{(inv|req):(\w+)\}/', static function (array $m) use (&$invIds, $cast, $InvRequest): string {
        if ($m[1] === 'inv') {
            return (string) $invIds[$m[2]];
        }

        return (string) $InvRequest::query()->where('user_id', $cast[$m[2]]->id)->firstOrFail()->id;
    }, $uri);
};

$invCases = [];
$capturedMails();
$invFirstMails = [];
$invPrevious = $invState();
$invCase = static function (string $name, ?string $who, string $method, string $uri, ?array $json = null, ?string $mailFixture = null) use (&$invCases, &$invFirstMails, &$invPrevious, $kernel, $cast, $invResolve, $invState, $flashErrors, $capturedMails, $invMailsPlaceholders, $InvWorkspace): HttpResponse {
    app('session.store')->flush();
    app('cache')->flush(); // the guest routes' `throttle:10,1` counts under the frozen clock
    $auth = app('auth');
    $auth->forgetGuards();
    $auth->shouldUse('web');
    if ($who !== null) {
        $auth->guard('web')->setUser(App\Models\User::findOrFail($cast[$who]->id));
    }
    $server = ['HTTP_ACCEPT' => 'application/json', 'HTTP_REFERER' => BASE_URL.'/workspace/members'];
    $body = null;
    if ($json !== null) {
        $server['CONTENT_TYPE'] = 'application/json';
        $body = json_encode($json, JSON_THROW_ON_ERROR);
    }
    $capturedMails();
    $response = http($kernel, $method, $invResolve($uri), $server, $body);
    $raw = (string) $response->getContent();
    $decoded = json_decode($raw, true);
    $flashed = app('session.store')->get('errors');
    $sessionWorkspace = app('session.store')->get('current_workspace_id');
    $mails = $capturedMails();
    $entry = [
        'name' => $name,
        'as' => $who,
        'method' => $method,
        'uri' => $uri,
        'body' => $json,
        'status' => $response->getStatusCode(),
    ];
    if ($response->isRedirection()) {
        $entry['location'] = $response->headers->get('Location');
        $entry['errors'] = $flashed !== null ? $flashErrors($flashed) : null;
    } else {
        $entry['response'] = $raw === '' ? '' : normalize_document($decoded ?? $raw, 'invitation');
    }
    $entry['session_workspace'] = $sessionWorkspace === null ? null : $InvWorkspace::query()->find($sessionWorkspace)?->slug;
    $entry['authenticated_as'] = $auth->guard('web')->user()?->email;
    $entry['mails'] = array_map(static fn (array $m): array => [
        'to' => array_column($m['to'], 'address'),
        'subject' => str_replace((string) config('app.name'), '<app_name>', $m['subject']),
    ], $mails);
    if ($mailFixture !== null && $mails !== []) {
        $invFirstMails[$mailFixture] = $invMailsPlaceholders($mails[0]);
    }
    // What the request changed: the rows that appeared and the ones that are gone, per kind.
    $now = $invState();
    $changes = [];
    foreach ($now as $kind => $items) {
        $added = array_values(array_filter($items, static fn (mixed $item): bool => ! in_array($item, $invPrevious[$kind], true)));
        $removed = array_values(array_filter($invPrevious[$kind], static fn (mixed $item): bool => ! in_array($item, $items, true)));
        if ($added !== [] || $removed !== []) {
            $changes[$kind] = ['added' => $added, 'removed' => $removed];
        }
    }
    $invPrevious = $now;
    $entry['changes'] = (object) $changes;
    $invCases[] = $entry;

    return $response;
};
$ok = 'Sup3r-secret-pw!';

// --- Sending an invitation (and who may search users to invite) -----------------------------------
$invCase('invite_as_owner', 'ada', 'POST', '/workspace/invitations', ['email' => '  Newbie.Mixed@Example.TEST ', 'role' => 'member'], 'workspace-invitation');
$invCase('invite_as_admin', 'dan', 'POST', '/workspace/invitations', ['email' => 'second@example.test', 'role' => 'admin']);
$invCase('invite_again_reissues', 'ada', 'POST', '/workspace/invitations', ['email' => 'second@example.test', 'role' => 'guest']);
$invCase('invite_again_after_decline', 'ada', 'POST', '/workspace/invitations', ['email' => 'lou@example.test', 'role' => 'member']);
$invCase('invite_an_existing_member', 'ada', 'POST', '/workspace/invitations', ['email' => 'cleo@example.test', 'role' => 'member']);
$invCase('invite_as_member', 'cleo', 'POST', '/workspace/invitations', ['email' => 'x@example.test', 'role' => 'member']);
$invCase('invite_as_guest', 'gus', 'POST', '/workspace/invitations', ['email' => 'x@example.test', 'role' => 'member']);
$invCase('invite_as_member_with_an_invalid_body_is_still_forbidden', 'cleo', 'POST', '/workspace/invitations', []);
$invCase('invite_without_a_workspace', 'eve', 'POST', '/workspace/invitations', ['email' => 'x@example.test', 'role' => 'member']);
$invCase('invite_missing_fields', 'ada', 'POST', '/workspace/invitations', []);
$invCase('invite_invalid_email', 'ada', 'POST', '/workspace/invitations', ['email' => 'not-an-email', 'role' => 'member']);
$invCase('invite_role_owner', 'ada', 'POST', '/workspace/invitations', ['email' => 'x@example.test', 'role' => 'owner']);
$invCase('invite_email_too_long', 'ada', 'POST', '/workspace/invitations', ['email' => str_repeat('a', 64).'@'.str_repeat(str_repeat('b', 60).'.', 3).'example.test', 'role' => 'member']);

$invCase('users_search_finds_an_invited_user', 'ada', 'GET', '/workspace/users/search?q=gil');
$invCase('users_search_other_workspace_sees_its_own_invitations', 'ben', 'GET', '/workspace/users/search?q=gil');
$invCase('users_search_not_invited', 'ada', 'GET', '/workspace/users/search?q=hal');
$invCase('users_search_excludes_members', 'ada', 'GET', '/workspace/users/search?q=cleo');
$invCase('users_search_limits_to_ten_by_name', 'dan', 'GET', '/workspace/users/search?q=exa');
$invCase('users_search_wildcards_are_not_escaped', 'ada', 'GET', '/workspace/users/search?q=%25%25');
$invCase('users_search_short_query', 'ada', 'GET', '/workspace/users/search?q=a');
$invCase('users_search_trimmed_short_query', 'ada', 'GET', '/workspace/users/search?q=%20g%20');
$invCase('users_search_no_query', 'ada', 'GET', '/workspace/users/search');
$invCase('users_search_as_member', 'cleo', 'GET', '/workspace/users/search?q=gil');
$invCase('users_search_as_guest', 'gus', 'GET', '/workspace/users/search?q=gil');
$invCase('users_search_without_a_workspace', 'eve', 'GET', '/workspace/users/search?q=gil');

// --- Accepting through the link (guests and signed-in users) ---------------------------------------
$tokA = str_repeat('a', 64);
$tokB = str_repeat('b', 64);
$invCase('accept_new_account_empty_body', null, 'POST', '/invite/'.$tokB, []);
$invCase('accept_new_account_weak_password', null, 'POST', '/invite/'.$tokB, ['name' => 'N', 'password' => 'short', 'password_confirmation' => 'short']);
$invCase('accept_new_account_password_mismatch', null, 'POST', '/invite/'.$tokB, ['name' => 'N', 'password' => $ok, 'password_confirmation' => $ok.'x']);
$invCase('accept_new_account_name_too_long', null, 'POST', '/invite/'.$tokB, ['name' => str_repeat('n', 256), 'password' => $ok, 'password_confirmation' => $ok]);
$invCase('accept_new_account_ignores_a_posted_email', null, 'POST', '/invite/'.$tokB, ['name' => 'Newbie Two', 'email' => 'attacker@example.test', 'password' => $ok, 'password_confirmation' => $ok]);
$invCase('accept_new_account', null, 'POST', '/invite/'.$tokA, ['name' => 'Newbie One', 'password' => $ok, 'password_confirmation' => $ok]);
$invCase('accept_a_used_token', null, 'POST', '/invite/'.$tokB, ['name' => 'Again', 'password' => $ok, 'password_confirmation' => $ok]);
$invCase('accept_an_already_accepted_token', null, 'POST', '/invite/'.str_repeat('c', 64), ['name' => 'X', 'password' => $ok, 'password_confirmation' => $ok]);
$invCase('accept_an_expired_token', null, 'POST', '/invite/'.str_repeat('d', 64), ['name' => 'X', 'password' => $ok, 'password_confirmation' => $ok]);
$invCase('accept_a_declined_token', null, 'POST', '/invite/'.str_repeat('e', 64), ['name' => 'X', 'password' => $ok, 'password_confirmation' => $ok]);
$invCase('accept_an_unknown_token', null, 'POST', '/invite/'.str_repeat('z', 64), ['name' => 'X', 'password' => $ok, 'password_confirmation' => $ok]);
$invCase('accept_a_short_token_is_no_route', null, 'POST', '/invite/short', ['name' => 'X']);
$invCase('accept_an_existing_account_as_a_guest', null, 'POST', '/invite/'.str_repeat('f', 64), ['name' => 'Fay', 'password' => 'Hijack-attempt-1!', 'password_confirmation' => 'Hijack-attempt-1!']);
$invCase('accept_an_existing_account_as_another_user', 'hal', 'POST', '/invite/'.str_repeat('f', 64));
$invCase('accept_as_the_invited_user', 'fay', 'POST', '/invite/'.str_repeat('f', 64));
$invCase('accept_as_the_invited_user_twice', 'fay', 'POST', '/invite/'.str_repeat('f', 64));

// --- The inbox ------------------------------------------------------------------------------------
$invCase('inbox_lists_my_pending_invitations_newest_first', 'gil', 'GET', '/invitations/pending');
$invCase('inbox_of_a_user_with_none', 'eve', 'GET', '/invitations/pending');
$invCase('inbox_of_an_unverified_user_in_php', 'ivy', 'GET', '/invitations/pending');
$invCase('inbox_decline', 'gil', 'POST', '/invitations/{inv:gil_b}/decline');
$invCase('inbox_after_declining', 'gil', 'GET', '/invitations/pending');
$invCase('inbox_accept_addressed_to_someone_else', 'hal', 'POST', '/invitations/{inv:gil_a}/accept');
$invCase('inbox_decline_addressed_to_someone_else', 'hal', 'POST', '/invitations/{inv:gil_a}/decline');
$invCase('inbox_accept', 'gil', 'POST', '/invitations/{inv:gil_a}/accept');
$invCase('inbox_accept_twice', 'gil', 'POST', '/invitations/{inv:gil_a}/accept');
$invCase('inbox_accept_an_expired_one', 'gil', 'POST', '/invitations/{inv:gil_private}/accept');
$invCase('inbox_accept_a_declined_one', 'gil', 'POST', '/invitations/{inv:gil_open}/accept');
$invCase('inbox_accept_an_unknown_id', 'gil', 'POST', '/invitations/999999/accept');
$invCase('inbox_accept_a_non_numeric_id', 'gil', 'POST', '/invitations/abc/accept');
$invCase('inbox_decline_a_non_numeric_id', 'gil', 'POST', '/invitations/abc/decline');

// --- Discovery and joining --------------------------------------------------------------------------
$invCase('search_open_and_request_workspaces', 'hal', 'GET', '/workspaces/search?q=door');
$invCase('search_by_slug', 'hal', 'GET', '/workspaces/search?q=door-req');
$invCase('search_blank', 'hal', 'GET', '/workspaces/search?q=');
$invCase('search_whitespace_only', 'hal', 'GET', '/workspaces/search?q=%20%20');
$invCase('search_without_a_query', 'hal', 'GET', '/workspaces/search');
$invCase('search_wildcards_are_not_escaped', 'hal', 'GET', '/workspaces/search?q=%25');
$invCase('search_marks_my_workspace', 'ada', 'GET', '/workspaces/search?q=alpha');
$invCase('join_an_open_workspace', 'mia', 'POST', '/workspaces/door-open/join');
$invCase('join_an_open_workspace_again', 'mia', 'POST', '/workspaces/door-open/join');
$invCase('join_a_request_workspace', 'jon', 'POST', '/workspaces/door-request/join', null, 'workspace-join-request');
$invCase('search_marks_a_pending_request', 'jon', 'GET', '/workspaces/search?q=door');
$invCase('join_a_request_workspace_again', 'jon', 'POST', '/workspaces/door-request/join');
$invCase('join_a_request_workspace_as_kay', 'kay', 'POST', '/workspaces/door-request/join');
$invCase('join_again_after_a_rejection', 'lou', 'POST', '/workspaces/door-request/join');
$invCase('join_a_private_workspace', 'hal', 'POST', '/workspaces/door-private/join');
$invCase('join_an_unknown_workspace', 'hal', 'POST', '/workspaces/nowhere/join');
$invCase('join_a_slug_with_other_characters_is_no_route', 'hal', 'POST', '/workspaces/bad_slug/join');
$invCase('join_as_a_member', 'olga', 'POST', '/workspaces/door-request/join');

// --- Join requests ----------------------------------------------------------------------------------
$invCase('requests_as_owner', 'olga', 'GET', '/workspace/requests');
$invCase('requests_as_admin', 'ned', 'GET', '/workspace/requests');
$invCase('requests_as_member', 'rae', 'GET', '/workspace/requests');
$invCase('requests_without_a_workspace', 'eve', 'GET', '/workspace/requests');
$invCase('requests_of_another_workspace', 'ada', 'GET', '/workspace/requests');
$invCase('approve_as_member', 'rae', 'POST', '/workspace/requests/{req:jon}/approve');
$invCase('approve_as_the_owner_of_another_workspace', 'ben', 'POST', '/workspace/requests/{req:jon}/approve');
$invCase('approve', 'olga', 'POST', '/workspace/requests/{req:jon}/approve', null, 'workspace-join-approved');
$invCase('approve_again', 'olga', 'POST', '/workspace/requests/{req:jon}/approve');
$invCase('reject_as_admin', 'ned', 'POST', '/workspace/requests/{req:kay}/reject', null, 'workspace-join-rejected');
$invCase('approve_after_rejecting', 'olga', 'POST', '/workspace/requests/{req:kay}/approve');
$invCase('approve_a_reset_request', 'olga', 'POST', '/workspace/requests/{req:lou}/approve');
$invCase('approve_an_unknown_id', 'olga', 'POST', '/workspace/requests/999999/approve');
$invCase('approve_a_non_numeric_id', 'olga', 'POST', '/workspace/requests/abc/approve');
$invCase('reject_a_non_numeric_id', 'olga', 'POST', '/workspace/requests/abc/reject');
$invCase('requests_once_decided', 'olga', 'GET', '/workspace/requests');

// Last: PHP lets an unverified user use the inbox (the Rust door does not), so its effect on later
// cases would differ.
$invCase('inbox_accept_as_an_unverified_user_in_php', 'ivy', 'POST', '/invitations/{inv:ivy_b}/accept');

// The limiter of the link routes: `throttle:10,1` per address.
app('cache')->flush();
$throttle = [];
for ($i = 1; $i <= 11; $i++) {
    app('session.store')->flush();
    app('auth')->forgetGuards();
    $throttle[] = http($kernel, 'GET', '/invite/'.str_repeat('z', 64), ['HTTP_ACCEPT' => 'text/html'])->getStatusCode();
}
$invCases[] = ['name' => 'link_routes_are_throttled_after_ten_requests', 'statuses' => $throttle];
write_fixture($outDir, 'invitations-calls.json', $invCases);
foreach ($invFirstMails as $name => $mail) {
    write_fixture($outDir, 'mail-'.$name.'.json', $mail);
}

// The guest page, as an Inertia visit (the fixtures never see the state the cases changed: the
// invitations used here are made now).
app('cache')->flush();
$mkInvite('page_new', $a['workspace'], 'pagenew@example.test', 'member', 'p', 'ada');
$mkInvite('page_existing', $a['workspace'], 'cleo@example.test', 'member', 'q', 'ada', ['email' => 'Dan@Example.test']);
write_fixture($outDir, 'inertia-accept-invitation.json', normalize_document($inertia('/invite/'.str_repeat('p', 64), null), 'root'));
write_fixture($outDir, 'inertia-accept-invitation-existing-account.json', normalize_document($inertia('/invite/'.str_repeat('q', 64), null), 'root'));
write_fixture($outDir, 'inertia-accept-invitation-invalid.json', normalize_document($inertia('/invite/'.str_repeat('d', 64), null), 'root'));
DB::rollBack();
app('cache')->flush();
app('auth')->forgetGuards();
Carbon::setTestNow(Carbon::parse('2026-01-15 12:00:00', 'UTC'));


$checkpoint('11. GitHub sign-in (Socialite): the authorize redirect and the failure page');
// ---------------------------------------------------------------------------
// 11. GitHub sign-in (Socialite): the authorize redirect and the failure page
// ---------------------------------------------------------------------------
// Appended last. A fresh cookie jar; the OAuth App credentials are fake (nothing leaves the
// machine: the redirect only builds a URL, and an error callback never reaches GitHub).
config(['services.github.client_id' => 'fake-client-id', 'services.github.client_secret' => 'fake-secret', 'services.github.redirect' => '/gh/callback']);
$jar = [];
app('session.store')->flush(); // the array driver keeps the earlier requests' attributes on the shared store
$htmlHeaders = ['HTTP_ACCEPT' => 'text/html, application/xhtml+xml'];
$authorize = $browser('GET', '/gh/redirect?intent=login', $htmlHeaders);
parse_str((string) parse_url((string) $authorize->headers->get('Location'), PHP_URL_QUERY), $authorizeQuery);
$authorizeUrl = parse_url((string) $authorize->headers->get('Location'));
$authorizeQuery['state'] = strlen((string) ($authorizeQuery['state'] ?? '')) === 40 ? '<state:40>' : (string) ($authorizeQuery['state'] ?? '');
$authorizeQuery['redirect_uri'] = str_replace(BASE_URL, '<app_url>', (string) $authorizeQuery['redirect_uri']);
write_fixture($outDir, 'github-oauth-redirect.json', [
    'status' => $authorize->getStatusCode(),
    'location' => ($authorizeUrl['scheme'] ?? '').'://'.($authorizeUrl['host'] ?? '').($authorizeUrl['path'] ?? ''),
    'query' => $authorizeQuery,
]);

$callback = $browser('GET', '/gh/callback?error=access_denied&error_description='.rawurlencode('User canceled.'), $htmlHeaders);
$loginAfterError = $browser('GET', '/login', $htmlHeaders + [
    'HTTP_X_INERTIA' => 'true',
    'HTTP_X_INERTIA_VERSION' => $inertiaVersion,
    'HTTP_X_REQUESTED_WITH' => 'XMLHttpRequest',
]);
if ($callback->getStatusCode() !== 302 || $loginAfterError->getStatusCode() !== 200) {
    throw new RuntimeException(sprintf('GitHub failure flow: callback HTTP %d (%s), login HTTP %d (%s)', $callback->getStatusCode(), $callback->headers->get('Location'), $loginAfterError->getStatusCode(), $loginAfterError->headers->get('Location')));
}
$page = json_decode((string) $loginAfterError->getContent());
write_fixture($outDir, 'inertia-login-github-error.json', normalize_document(
    (object) ['component' => $page->component, 'props' => $page->props, 'url' => $page->url],
    'root',
));
app('auth')->forgetGuards();

// ---------------------------------------------------------------------------
// 12. Sections: tools/reference/sections/*.php, in name order (contract: sections/README.md)
// ---------------------------------------------------------------------------
// Appended last and once. Each section file is `require`d in this scope, so it shares the kernel,
// `$outDir`, the helpers and the dataset objects, and writes only fixtures of its own. The loader
// checks after every section that it left no transaction open and that no fixture written before it
// (by this script or by an earlier section) changed by a single byte, so adding a section can never
// move an existing fixture. Every section starts from the same AUTO_INCREMENT counters (read before
// the first section, put back after each one), so its ids do not depend on which sections ran first.
$__written = [];
foreach (array_keys($GLOBALS['dump_written_fixtures'] ?? []) as $__name) {
    $__written[$__name] = ['core script', md5_file($outDir.'/'.$__name)];
}
$__counters = $autoIncrements();
$__sections = glob(__DIR__.'/sections/*.php') ?: [];
sort($__sections, SORT_STRING);
foreach ($__sections as $__section) {
    fwrite(STDERR, 'Section '.basename($__section)."\n");
    $__level = app('db')->transactionLevel();
    $__before = $GLOBALS['dump_written_fixtures'] ?? [];
    require $__section;
    if (app('db')->transactionLevel() !== $__level) {
        throw new RuntimeException(basename($__section).' left a database transaction open: it must DB::rollBack() what it began.');
    }
    foreach ($__written as $__name => [$__owner, $__hash]) {
        if (md5_file($outDir.'/'.$__name) !== $__hash) {
            throw new RuntimeException(basename($__section)." changed {$__name}, written by the {$__owner}: a section writes only its own files.");
        }
    }
    foreach (array_keys(array_diff_key($GLOBALS['dump_written_fixtures'] ?? [], $__before)) as $__name) {
        $__written[$__name] = ['section '.basename($__section), md5_file($outDir.'/'.$__name)];
    }
    // Outside any transaction: each ALTER commits on its own, so an open transaction here would be
    // committed by it. Laravel's level must be 0 (not only back to what it was), and the server must
    // see no transaction on this connection: a section that ran `START TRANSACTION` as raw SQL is
    // invisible to `transactionLevel()` but not to `INNODB_TRX`.
    if (app('db')->transactionLevel() !== 0) {
        throw new RuntimeException('A transaction is open before the AUTO_INCREMENT reset after '.basename($__section).'.');
    }
    if (app('db')->selectOne('SELECT COUNT(*) AS open FROM information_schema.INNODB_TRX WHERE trx_mysql_thread_id = CONNECTION_ID()')->open > 0) {
        throw new RuntimeException(basename($__section).' left a raw-SQL transaction open: sections use DB::beginTransaction()/DB::rollBack() only.');
    }
    foreach ($__counters as $__table => $__next) {
        Illuminate\Support\Facades\DB::statement("ALTER TABLE `{$__table}` AUTO_INCREMENT = {$__next}");
    }
    // Phase 1's hygiene guard: no table changed (the section rolled its writes back), the cache holds
    // no limiter or claim keys, the clock is the core's frozen instant again, and the counters are back.
    $checkpoint('the section after '.basename($__section), $__counters);
}
unset($__written, $__counters, $__sections, $__section, $__name, $__hash, $__owner, $__level, $__before, $__table, $__next);

$checkpoint('the end of the script (after the sections: each one rolls its writes back)');
fwrite(STDERR, sprintf("Done: %d tools, %d calls.\n", count($toolsList->result->tools), count($calls)));
$GLOBALS['dump_completed'] = true;
