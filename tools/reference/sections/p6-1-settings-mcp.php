<?php

declare(strict_types=1);

/*
 * Phase 6: the settings pages, the trash page, the MCP guides and prompts, and the tools
 * `workspaces-list` and `workspaces-create`, as PHP answers them. Output:
 *   mcp-guides-and-prompts.json      `resources/read` of the four guides, `prompts/get` of the three
 *                                    prompts with every argument and with only the required ones
 *   mcp-calls-workspaces.json        cases that leave no row (`assert_case` replays them)
 *   mcp-workspaces-create.json       two created workspaces, their random slug as `<slug>`
 *   inertia-settings-*.json          profile, security, appearance, developer (nobody connected)
 *   inertia-trash.json, -empty.json  Alpha Lab's trash, and Beta Works' empty one
 *
 * The trash world (tests/trash.rs rebuilds it; keep the two in step): Alpha Lab has `platform` live,
 * `old-site` trashed at 10:30 (lead ada, two trashed issues and a live one) and `scrapped` trashed
 * at 11:15 (no lead, no issue).
 */

use App\Modules\Issues\Models\Issue;
use App\Modules\Projects\Models\Project;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;

DB::beginTransaction();
$p61_savedTick = $tick;
$tick = 0;
Carbon::setTestNow(Carbon::parse('2026-01-15 09:00:00', 'UTC'));

$p61_a = $seedWorkspace('Ada Example', 'p61-ada@example.test', 'Alpha Lab', 'p61-alpha-lab', 'Engineering', 'ENG', 'backend', 'Platform', 'platform', [
    'Set up CI pipeline', 'Write onboarding guide', 'Fix login redirect',
]);
$p61_b = $seedWorkspace('Ben Example', 'p61-ben@example.test', 'Beta Works', 'p61-beta-works', 'Operations', 'OPS', 'infra', 'Rollout', 'rollout', [
    'Provision staging cluster', 'Document runbooks', 'Rotate API credentials',
]);
$p61_reset = static function (): void {
    app()->forgetInstance('current.workspace');
    app('auth')->forgetGuards();
    app('cache')->store()->flush();
    app('session.store')->flush();
};

// --- Guides and prompts ------------------------------------------------------------------------
$p61_documents = ['resources' => [], 'prompts' => []];
foreach (['documentation', 'planning', 'diagrams', 'graphs'] as $p61_guide) {
    $p61_uri = "aims://guides/{$p61_guide}";
    $p61_documents['resources'][] = [
        'uri' => $p61_uri,
        'result' => mcp($kernel, $p61_a['user'], 'resources/read', ['uri' => $p61_uri])->result,
    ];
}
$p61_prompts = [
    ['plan-sprint', ['team_key' => 'LAM', 'goal' => 'Users recover their account unaided']],
    ['plan-sprint', ['team_key' => 'LAM', 'goal' => 'Ship {it}', 'starts_at' => '2026-01-19', 'ends_at' => '2026-01-30', 'capacity' => '21', 'project_slug' => 'platform', 'workspace_slug' => 'alpha-lab']],
    ['plan-sprint', ['team_key' => 'LAM', 'goal' => 'Half a window', 'starts_at' => '2026-01-19']],
    ['breakdown-epic', ['project_slug' => 'account-recovery']],
    ['breakdown-epic', ['project_slug' => 'account-recovery', 'team_key' => 'LAM', 'focus' => 'the reset mail', 'workspace_slug' => 'alpha-lab']],
    ['write-issue', ['request' => 'let people reset their password']],
    ['write-issue', ['request' => 'let people reset their password', 'team_key' => 'LAM', 'project_slug' => 'account-recovery', 'parent' => 'LAM-7', 'workspace_slug' => 'alpha-lab']],
];
foreach ($p61_prompts as [$p61_name, $p61_arguments]) {
    $p61_documents['prompts'][] = [
        'name' => $p61_name,
        'arguments' => $p61_arguments,
        'result' => mcp($kernel, $p61_a['user'], 'prompts/get', ['name' => $p61_name, 'arguments' => $p61_arguments])->result,
    ];
}
write_fixture($outDir, 'mcp-guides-and-prompts.json', $p61_documents);

// --- Workspace tools ---------------------------------------------------------------------------
$p61_reset();
write_fixture($outDir, 'mcp-calls-workspaces.json', mcp_cases($kernel, $users, [
    ['workspaces_list_user_b', 'workspaces-list', 'user_b', []],
    ['workspaces_create_without_a_name', 'workspaces-create', 'user_a', []],
    ['workspaces_create_blank_name', 'workspaces-create', 'user_a', ['name' => '   ']],
    ['workspaces_create_name_61', 'workspaces-create', 'user_a', ['name' => str_repeat('ñ', 61)]],
    ['workspaces_create_unknown_join_policy', 'workspaces-create', 'user_a', ['name' => 'Bad Corp', 'join_policy' => 'superadmin']],
]));

// --- Settings pages ----------------------------------------------------------------------------
foreach (['profile', 'appearance', 'developer'] as $p61_page) {
    $p61_reset();
    write_fixture($outDir, "inertia-settings-{$p61_page}.json", normalize_document($inertia("/settings/{$p61_page}", $p61_b['user']), 'root'));
}
$p61_reset();
app('session.store')->put('auth.password_confirmed_at', time());
write_fixture($outDir, 'inertia-settings-security.json', normalize_document($inertia('/settings/security', $p61_b['user']), 'root'));

// --- Trash -------------------------------------------------------------------------------------
$p61_reset();
app()->instance('current.workspace', $p61_a['workspace']);
$p61_project = static function (string $name, string $slug, array $extra) use ($p61_a): Project {
    return Project::create($extra + [
        'workspace_id' => $p61_a['workspace']->id, 'name' => $name, 'slug' => $slug,
        'creator_user_id' => $p61_a['user']->id, 'state' => 'started',
    ]);
};
$p61_old = $p61_project('Old site', 'old-site', ['lead_user_id' => $p61_a['user']->id, 'color' => '#22c55e', 'icon' => ':ship:']);
$p61_scrapped = $p61_project('Scrapped', 'scrapped', []);
$p61_ids = Issue::withoutGlobalScopes()->where('workspace_id', $p61_a['workspace']->id)->orderBy('number')->pluck('id');
DB::table('issues')->whereIn('id', $p61_ids)->update(['project_id' => $p61_old->id]);
DB::table('issues')->whereIn('id', $p61_ids->take(2))->update(['deleted_at' => '2026-01-15 10:30:00']);
DB::table('projects')->where('id', $p61_old->id)->update(['deleted_at' => '2026-01-15 10:30:00']);
DB::table('projects')->where('id', $p61_scrapped->id)->update(['deleted_at' => '2026-01-15 11:15:00']);
$p61_reset();
write_fixture($outDir, 'inertia-trash.json', normalize_document($inertia('/trash', $p61_a['user']), 'root'));
$p61_reset();
write_fixture($outDir, 'inertia-trash-empty.json', normalize_document($inertia('/trash', $p61_b['user']), 'root'));

// Last: the created workspaces, with their random slugs, would show in ada's pages.
$p61_reset();
$p61_created = [];
foreach ([
    ['name' => 'Acme Labs'],
    ['name' => '  Open Corp ', 'join_policy' => 'open', 'team_name' => 'Engineering', 'team_key' => 'ENG'],
    ['name' => 'Odd Inputs', 'join_policy' => '', 'team_name' => '  ', 'team_key' => 7],
] as $p61_arguments) {
    $p61_result = mcp($kernel, $p61_a['user'], 'tools/call', ['name' => 'workspaces-create', 'arguments' => (object) $p61_arguments])->result;
    $p61_payload = json_decode($p61_result->content[0]->text, false, 512, JSON_THROW_ON_ERROR);
    $p61_payload->next = str_replace($p61_payload->slug, '<slug>', $p61_payload->next);
    $p61_payload->slug = preg_replace('/-[a-z0-9]{6}$/', '-<suffix>', $p61_payload->slug);
    $p61_payload->id = '<id>';
    $p61_created[] = ['arguments' => $p61_arguments, 'payload' => $p61_payload];
}
write_fixture($outDir, 'mcp-workspaces-create.json', $p61_created);

DB::rollBack();
$tick = $p61_savedTick;
$p61_reset();
Carbon::setTestNow('2026-01-15 12:00:00');
