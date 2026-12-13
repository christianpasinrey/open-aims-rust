<?php

declare(strict_types=1);

/*
 * Phase 3, Task 3.1 (decision D56): how PHP writes a stored `estimate` (a `double`, cast `float`)
 * on the issue page (`GET /issues/{identifier}`, Inertia) and in `issues-get`, for the values where
 * the two Rust copies of `php_number` used different cut-offs. Output: p3-1-core-numbers.json, one
 * entry per estimate with the raw JSON token each answer carried (the token, not a decoded value,
 * because `3` and `3.0` decode alike in PHP).
 *
 * PHP stores the estimate rounded to 14 significant digits (PDO's emulated prepares write a float
 * with `precision`), so `9007199254740993` comes back as `9007199254741000` and `99999999999999984`
 * as `1.0e+17`: the tokens are of the stored value, and tests/issues_core.rs replays them by storing
 * the token's own value.
 *
 * Also p3-1-core-create-numbers.json: the estimate token `issues-create` answers with.
 *
 * Included by dump-contract.php (see sections/README.md). Its own workspace (`p31-` email and
 * slug), seeded the core's way; everything rolls back.
 */

use App\Modules\Issues\Models\Issue;
use Illuminate\Http\Request;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;

DB::beginTransaction();
$p31_savedTick = $tick;
$tick = 0;
Carbon::setTestNow(Carbon::parse('2026-03-01 09:00:00', 'UTC'));

$p31 = $seedWorkspace('Ada Example', 'p31-ada@example.test', 'Numbers Lab', 'p31-numbers-lab', 'Engineering', 'NUM', 'backend', 'Platform', 'p31-platform', ['Seeded one', 'Seeded two', 'Seeded three']);
app()->forgetInstance('current.workspace');
$tick = $p31_savedTick;
Carbon::setTestNow(Carbon::parse('2026-03-01 10:00:00', 'UTC'));

$p31_state = App\Modules\Teams\Models\WorkflowState::query()->withoutGlobalScopes()
    ->where('team_id', $p31['team']->id)->orderBy('position')->firstOrFail();

// [label, value]: the label is how the case is named in the fixture and in tests/issues_core.rs.
$p31_estimates = [
    ['3', 3.0],
    ['999999999999999', 999999999999999.0],
    ['1e15', 1e15],
    ['2e15', 2e15],
    ['9007199254740993', 9007199254740993.0],
    ['99999999999999984', 99999999999999984.0],
    ['1e17', 1e17],
    ['2.5', 2.5],
];

$p31_token = static function (string $json, string $what): string {
    if (preg_match('/"estimate":\s*([^,}\s]+)/', $json, $match) !== 1) {
        throw new RuntimeException("{$what}: no estimate in the answer");
    }

    return $match[1];
};

$p31_cases = [];
foreach ($p31_estimates as $p31_i => [$p31_label, $p31_value]) {
    $p31_number = 10 + $p31_i;
    Issue::create([
        'workspace_id' => $p31['workspace']->id, 'team_id' => $p31['team']->id, 'number' => $p31_number,
        'title' => "Estimate {$p31_label}", 'workflow_state_id' => $p31_state->id,
        'creator_user_id' => $p31['user']->id, 'estimate' => $p31_value,
    ]);
    $p31_identifier = "NUM-{$p31_number}";

    // The page, as the Inertia client asks for it.
    app('session.store')->flush();
    app('auth')->shouldUse('web');
    app('auth')->guard('web')->setUser(App\Models\User::findOrFail($p31['user']->id));
    app()->forgetInstance('current.workspace');
    $p31_response = $kernel->handle(Request::create(BASE_URL.'/issues/'.$p31_identifier, 'GET', [], [], [], [
        'HTTP_ACCEPT' => 'text/html, application/xhtml+xml',
        'HTTP_X_INERTIA' => 'true',
        'HTTP_X_INERTIA_VERSION' => $inertiaVersion,
        'HTTP_X_REQUESTED_WITH' => 'XMLHttpRequest',
    ]));
    if ($p31_response->getStatusCode() !== 200) {
        throw new RuntimeException("GET /issues/{$p31_identifier} answered HTTP {$p31_response->getStatusCode()}");
    }
    $p31_page = (string) $p31_response->getContent();
    $p31_pageToken = $p31_token(substr($p31_page, (int) strpos($p31_page, '"issue":')), "page {$p31_identifier}");

    // `issues-get`: the tool's text is the JSON PHP encoded.
    $p31_reply = mcp($kernel, $p31['user'], 'tools/call', [
        'name' => 'issues-get',
        'arguments' => (object) ['identifier' => $p31_identifier, 'workspace_slug' => 'p31-numbers-lab'],
    ], 300 + $p31_i);
    if (! isset($p31_reply->result->content[0]->text) || ($p31_reply->result->isError ?? false)) {
        throw new RuntimeException("issues-get {$p31_identifier} failed: ".json_encode($p31_reply));
    }
    $p31_toolToken = $p31_token($p31_reply->result->content[0]->text, "issues-get {$p31_identifier}");

    $p31_cases[] = ['estimate' => $p31_label, 'page' => $p31_pageToken, 'issues_get' => $p31_toolToken];
}

write_fixture($outDir, 'p3-1-core-numbers.json', $p31_cases);

// `issues-create` answers with the estimate it was given (review 3.1, M6): p3-1-core-create-numbers.json.
$p31_created = [];
foreach ([['3', 3], ['2.5', 2.5], ['2e15', 2e15], ['"4"', '4']] as $p31_i => [$p31_label, $p31_value]) {
    $p31_reply = mcp($kernel, $p31['user'], 'tools/call', [
        'name' => 'issues-create',
        'arguments' => (object) [
            'team_key' => 'NUM', 'title' => "Created with {$p31_label}", 'estimate' => $p31_value,
            'skip_plan' => true, 'skip_scrum' => true, 'workspace_slug' => 'p31-numbers-lab',
        ],
    ], 400 + $p31_i);
    if (! isset($p31_reply->result->content[0]->text) || ($p31_reply->result->isError ?? false)) {
        throw new RuntimeException("issues-create {$p31_label} failed: ".json_encode($p31_reply));
    }
    $p31_created[] = ['estimate' => $p31_label, 'issues_create' => $p31_token($p31_reply->result->content[0]->text, "issues-create {$p31_label}")];
}
write_fixture($outDir, 'p3-1-core-create-numbers.json', $p31_created);

DB::rollBack();
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow(Carbon::parse('2026-01-15 12:00:00', 'UTC'));
app()->forgetInstance('current.workspace');
