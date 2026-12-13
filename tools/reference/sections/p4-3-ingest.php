<?php

declare(strict_types=1);

/*
 * Phase 4, Task 4.3: the MCP tools `graphs-schema` and `graphs-attach` (the graph ingest), as PHP
 * answers them. Output: mcp-calls-graphs-ingest.json, one entry per case with the JSON-RPC result,
 * the frozen clock of the call (`at`) and the database effects the case left (`effects`: the row
 * counts of the four graph tables per workspace and, after a write, the graph the case wrote with
 * its references, edges and nodes).
 *
 * Included by dump-contract.php (see sections/README.md). Every case runs in order on one world:
 * the core dataset's shape (two workspaces seeded by `$seedWorkspace`, `p43-` emails and slugs)
 * plus a member (cleo) and a guest (dan) of Alpha Lab, a project `zeta` with milestones `Beta`,
 * `beta` and `Gamma`, a trashed project `old` with a milestone, a trashed issue ENG-4 and an
 * archived issue ENG-5. `tests/support/graphs_world.rs` rebuilds the same world; keep the two in
 * step.
 *
 * A milestone id is the database's: arguments name it `@milestone:<project>/<name>` (or
 * `@milestone0:` for the id with a leading zero) and answers write it `<milestone:<project>/<name>>`.
 * Cases where PHP wrote what this port refuses (decision D62) run inside a savepoint that is rolled
 * back after their effects are read (`php_rolled_back: true`), so later cases see the same world in
 * both implementations.
 */

use App\Modules\Issues\Models\Issue;
use App\Modules\Projects\Models\Project;
use App\Modules\Projects\Models\ProjectMilestone;
use App\Modules\Teams\Models\Team;
use App\Modules\Teams\Models\WorkflowState;
use App\Modules\Workspaces\Models\WorkspaceMember;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;

DB::beginTransaction();
$p43_savedTick = $tick;
$tick = 0;
Carbon::setTestNow(Carbon::parse('2026-01-15 09:00:00', 'UTC'));

$p43_a = $seedWorkspace('Ada Example', 'p43-ada@example.test', 'Alpha Lab', 'p43-alpha-lab', 'Engineering', 'ENG', 'backend', 'Platform', 'platform', [
    'Set up CI pipeline', 'Write onboarding guide', 'Fix login redirect',
]);
$p43_b = $seedWorkspace('Ben Example', 'p43-ben@example.test', 'Beta Works', 'p43-beta-works', 'Operations', 'OPS', 'infra', 'Rollout', 'rollout', [
    'Provision staging cluster', 'Document runbooks', 'Rotate API credentials',
]);
app()->forgetInstance('current.workspace');
$tick = $p43_savedTick;

$p43_at = static function (string $time): void {
    Carbon::setTestNow(Carbon::parse("2026-01-15 {$time}", 'UTC'));
};
$p43_workspace = $p43_a['workspace'];
$p43_team = $p43_a['team'];
$p43_user = static function (string $name, string $email, string $role) use ($p43_workspace): App\Models\User {
    $user = new App\Models\User(['name' => $name, 'email' => $email, 'password' => 'password']);
    $user->forceFill(['email_verified_at' => Carbon::now()])->save();
    WorkspaceMember::create(['workspace_id' => $p43_workspace->id, 'user_id' => $user->id, 'role' => $role, 'joined_at' => Carbon::now()]);

    return $user;
};

$p43_at('10:00:00');
$p43_cleo = $p43_user('Cleo Example', 'p43-cleo@example.test', 'member');
$p43_at('10:01:00');
$p43_dan = $p43_user('Dan Example', 'p43-dan@example.test', 'guest');

$p43_at('10:02:00');
$p43_zeta = Project::create([
    'workspace_id' => $p43_workspace->id, 'name' => 'Zeta', 'slug' => 'zeta', 'creator_user_id' => $p43_a['user']->id, 'color' => '#a855f7',
]);
foreach (['Beta', 'beta', 'Gamma'] as $p43_i => $p43_name) {
    ProjectMilestone::create(['project_id' => $p43_zeta->id, 'name' => $p43_name, 'sort_order' => $p43_i]);
}
$p43_at('10:03:00');
$p43_old = Project::create([
    'workspace_id' => $p43_workspace->id, 'name' => 'Old', 'slug' => 'old', 'creator_user_id' => $p43_a['user']->id, 'color' => '#a855f7',
]);
ProjectMilestone::create(['project_id' => $p43_old->id, 'name' => 'Ancient', 'sort_order' => 0]);
$p43_old->delete();

$p43_at('10:04:00');
$p43_todo = WorkflowState::query()->withoutGlobalScopes()->where('team_id', $p43_team->id)->where('name', 'Todo')->firstOrFail();
Issue::create([
    'workspace_id' => $p43_workspace->id, 'team_id' => $p43_team->id, 'number' => 4, 'title' => 'Trashed issue',
    'workflow_state_id' => $p43_todo->id, 'creator_user_id' => $p43_a['user']->id,
])->delete();
Issue::create([
    'workspace_id' => $p43_workspace->id, 'team_id' => $p43_team->id, 'number' => 5, 'title' => 'Archived issue',
    'workflow_state_id' => $p43_todo->id, 'creator_user_id' => $p43_a['user']->id, 'archived_at' => Carbon::now(),
]);
$p43_team->update(['issue_counter' => 5]);

app()->forgetInstance('current.workspace');
$p43_at('12:00:00');

$p43_users = ['user_a' => $p43_a['user'], 'user_b' => $p43_b['user'], 'user_c' => $p43_cleo, 'user_d' => $p43_dan];
$p43_workspaces = ['A' => $p43_a['workspace']->id, 'B' => $p43_b['workspace']->id];

// --- Milestone placeholders. ---
$p43_milestones = []; // label => id
foreach (DB::table('project_milestones')->join('projects', 'projects.id', '=', 'project_milestones.project_id')
    ->whereIn('projects.workspace_id', array_values($p43_workspaces))
    ->orderBy('project_milestones.id')
    ->get(['project_milestones.id', 'project_milestones.name', 'projects.slug', 'projects.workspace_id']) as $p43_row) {
    $p43_label = ($p43_row->workspace_id === $p43_workspaces['B'] ? 'B:' : '').$p43_row->slug.'/'.$p43_row->name;
    $p43_milestones[$p43_label] = (int) $p43_row->id;
}
$p43_resolve = static function (mixed $value) use (&$p43_resolve, $p43_milestones): mixed {
    if (is_array($value)) {
        return array_map($p43_resolve, $value);
    }
    if (is_string($value) && preg_match('/^@milestone(0?):(.+)$/', $value, $m) === 1) {
        return $m[1].$p43_milestones[$m[2]];
    }

    return $value;
};
$p43_swapText = static function (string $text) use ($p43_milestones): string {
    foreach ($p43_milestones as $label => $id) {
        $text = str_replace(
            ['"identifier":"'.$id.'"', '/milestones/'.$id.'"', 'Milestone '.$id.' not found', 'Milestone 0'.$id.' not found'],
            ['"identifier":"<milestone:'.$label.'>"', '/milestones/<milestone:'.$label.'>"', 'Milestone <milestone:'.$label.'> not found', 'Milestone 0<milestone:'.$label.'> not found'],
            $text,
        );
    }

    return $text;
};

// --- Reading the effects back. ---
$p43_owner = static function (string $type, int $id): string {
    if ($type === (new Issue)->getMorphClass()) {
        $issue = DB::table('issues')->join('teams', 'teams.id', '=', 'issues.team_id')->where('issues.id', $id)->first(['teams.key', 'issues.number']);

        return $issue === null ? "issue:#{$id}" : "issue:{$issue->key}-{$issue->number}";
    }
    if ($type === (new Project)->getMorphClass()) {
        return 'project:'.(DB::table('projects')->where('id', $id)->value('slug') ?? "#{$id}");
    }
    $milestone = DB::table('project_milestones')->join('projects', 'projects.id', '=', 'project_milestones.project_id')
        ->where('project_milestones.id', $id)->first(['projects.slug', 'project_milestones.name']);

    return $milestone === null ? "milestone:#{$id}" : "milestone:{$milestone->slug}/{$milestone->name}";
};
$p43_email = static fn (?int $id): ?string => $id === null ? null : DB::table('users')->where('id', $id)->value('email');
$p43_iso = static fn ($date): ?string => $date === null ? null : Carbon::parse($date, 'UTC')->utc()->format('Y-m-d\TH:i:s\Z');
$p43_json = static fn (?string $json): mixed => $json === null ? null : json_decode($json, true);
$p43_counts = static function () use ($p43_workspaces): array {
    $counts = [];
    foreach ($p43_workspaces as $label => $workspaceId) {
        $graphIds = DB::table('graphs')->where('workspace_id', $workspaceId)->pluck('id');
        $counts[$label] = [
            'graphs' => $graphIds->count(),
            'graph_nodes' => DB::table('graph_nodes')->where('workspace_id', $workspaceId)->count(),
            'graph_references' => DB::table('graph_references')->whereIn('graph_id', $graphIds)->count(),
            'graph_edges' => DB::table('graph_edges')->whereIn('graph_id', $graphIds)->count(),
        ];
    }

    return $counts;
};
// The graph a write left, with what it references and the nodes as they are now. A graph of more than
// 40 references keeps its counts and the first and last three node keys only.
$p43_graph = static function (int $graphId) use ($p43_owner, $p43_email, $p43_iso, $p43_json): array {
    $graph = DB::table('graphs')->where('id', $graphId)->first();
    $key = static fn (int $nodeId): string => (string) DB::table('graph_nodes')->where('id', $nodeId)->value('key');
    $references = DB::table('graph_references')->join('graph_nodes', 'graph_nodes.id', '=', 'graph_references.graph_node_id')
        ->where('graph_references.graph_id', $graphId)
        ->orderBy('graph_nodes.key_hash')
        ->get(['graph_references.*', 'graph_nodes.key as node_key']);
    $out = [
        'owner' => $p43_owner($graph->owner_type, (int) $graph->owner_id),
        'title' => $graph->title,
        'summary' => $graph->summary,
        'stage' => $graph->stage,
        'repo' => $graph->repo,
        'ref' => $graph->ref,
        'version' => (int) $graph->version,
        'by' => $p43_email($graph->created_by_user_id === null ? null : (int) $graph->created_by_user_id),
        'created_at' => $p43_iso($graph->created_at),
        'updated_at' => $p43_iso($graph->updated_at),
    ];
    if ($references->count() > 40) {
        $keys = $references->pluck('node_key')->sort(SORT_STRING)->values()->all();

        return $out + [
            'references' => count($keys),
            'first_keys' => array_slice($keys, 0, 3),
            'last_keys' => array_slice($keys, -3),
            'edges' => DB::table('graph_edges')->where('graph_id', $graphId)->count(),
        ];
    }
    $out['references'] = $references->map(fn ($r): array => [
        'key' => $r->node_key,
        'context' => $r->context,
        'role' => $r->role,
        'change' => $r->change,
        'description' => $r->description,
        'purpose' => $r->purpose,
        'summary' => $r->summary,
        'meta' => $p43_json($r->meta),
        'created_at' => $p43_iso($r->created_at),
    ])->sortBy('key', SORT_STRING)->values()->all();
    $out['edges'] = DB::table('graph_edges')->where('graph_id', $graphId)->get()
        ->map(fn ($e): array => [$key((int) $e->source_node_id), $key((int) $e->target_node_id), $e->relation, $e->label, $p43_iso($e->created_at)])
        ->sort(fn (array $x, array $y): int => [$x[0], $x[1], $x[2]] <=> [$y[0], $y[1], $y[2]])
        ->values()->all();
    $nodeIds = DB::table('graph_references')->where('graph_id', $graphId)->pluck('graph_node_id');
    $out['nodes'] = DB::table('graph_nodes')->whereIn('id', $nodeIds)->get()
        ->map(fn ($n): array => [
            'key' => $n->key,
            'kind' => $n->kind,
            'repo' => $n->repo,
            'parent' => $n->parent_node_id === null ? null : $key((int) $n->parent_node_id),
            'file_path' => $n->file_path,
            'language' => $n->language,
            'namespace' => $n->namespace,
            'class_name' => $n->class_name,
            'class_type' => $n->class_type,
            'function_name' => $n->function_name,
            'signature' => $n->signature,
            'visibility' => $n->visibility,
            'resource_type' => $n->resource_type,
            'resource_name' => $n->resource_name,
            'context' => $n->context,
            'role' => $n->role,
            'description' => $n->description,
            'purpose' => $n->purpose,
            'summary' => $n->summary,
            'meta' => $p43_json($n->meta),
            'last_referenced_at' => $p43_iso($n->last_referenced_at),
            'created_at' => $p43_iso($n->created_at),
            'updated_at' => $p43_iso($n->updated_at),
        ])->sortBy('key', SORT_STRING)->values()->all();

    return $out;
};

// --- Payloads. ---
$p43_function = static fn (array $overrides = []): array => array_merge([
    'name' => 'handle',
    'signature' => 'handle(Request $request): Response',
    'visibility' => 'public',
    'summary' => 'Applies the partial update.',
], $overrides);
$p43_reference = static fn (array $overrides = []): array => array_merge([
    'id' => 'update',
    'file' => 'app/Modules/Issues/Mcp/Tools/IssuesUpdate.php',
    'context' => 'backend',
    'role' => 'mcp_tool',
    'change' => 'modified',
    'namespace' => 'App\\Modules\\Issues\\Mcp\\Tools',
    'class' => 'IssuesUpdate',
    'class_type' => 'class',
    'description' => 'MCP tool that partially updates an issue.',
    'purpose' => 'Entry point for Claude to change an issue.',
    'summary' => 'Resolves and stores the milestone.',
    'functions' => [$p43_function()],
], $overrides);
$p43_resource = static fn (array $overrides = []): array => array_merge([
    'id' => 'column',
    'type' => 'column',
    'name' => 'issues.project_milestone_id',
    'description' => 'Milestone an issue belongs to.',
    'change' => 'added',
], $overrides);
$p43_payload = static fn (array $overrides = []): array => array_merge([
    'title' => 'Milestones',
    'summary' => 'Link issues to milestones.',
    'stage' => 'planned',
    'repo' => 'open-aims',
    'ref' => 'feat/issue-milestones',
    'references' => [$p43_reference()],
    'resources' => [$p43_resource()],
    'edges' => [['from' => 'update#handle', 'to' => 'column', 'relation' => 'writes']],
], $overrides);
// Payloads that change only the graph's own fields: owner checks and validation run on ENG-2.
$p43_on = static fn (array $payload, string $owner = 'ENG-2'): array => ['owner_type' => 'issue', 'owner' => $owner] + $payload;
$p43_without = static function (array $array, string ...$keys): array {
    foreach ($keys as $key) {
        unset($array[$key]);
    }

    return $array;
};
// `count` small functions, spread over references of at most 100 functions each.
$p43_many = static function (int $count, string $prefix = 'f') use ($p43_reference): array {
    $references = [];
    for ($r = 0; $count > 0; $r++) {
        $functions = [];
        for ($f = 0; $f < 100 && $count > 0; $f++, $count--) {
            $functions[] = ['name' => "{$prefix}{$r}_{$f}", 'signature' => 's', 'visibility' => 'public', 'summary' => 's'];
        }
        $references[] = $p43_reference(['id' => "r{$r}", 'file' => "src/many/R{$r}.php", 'class' => null, 'namespace' => null, 'class_type' => null, 'functions' => $functions]);
    }

    return $references;
};

// --- Running cases. ---
$p43_entries = [];
$p43_run = static function (array $cases) use (&$p43_entries, $kernel, $p43_users, $p43_resolve, $p43_swapText, $p43_counts, $p43_graph): void {
    foreach ($cases as $case) {
        [$name, $tool, $as, $arguments] = $case;
        $options = $case[4] ?? [];
        if (isset($options['at'])) {
            Carbon::setTestNow(Carbon::parse("2026-01-15 {$options['at']}", 'UTC'));
        }
        $rollBack = $options['php_rolled_back'] ?? false;
        if ($rollBack) {
            DB::beginTransaction();
        }
        $reply = mcp($kernel, $p43_users[$as], 'tools/call', ['name' => $tool, 'arguments' => (object) $p43_resolve($arguments)], 100 + count($p43_entries));
        $response = isset($reply->result)
            ? normalize_mcp_result($reply->result, 'graph')
            : (object) ['error' => normalize_document($reply->error, 'root')];
        if (isset($response->content[0]->text)) {
            $response->content[0]->text = $p43_swapText($response->content[0]->text);
        }
        $effects = ['counts' => $p43_counts()];
        if ($tool === 'graphs-attach' && isset($reply->result) && empty($reply->result->isError)) {
            $graphId = json_decode((string) $reply->result->content[0]->text, true)['id'];
            $effects['graph'] = $p43_graph((int) $graphId);
        }
        if ($rollBack) {
            DB::rollBack();
        }
        // A generated list of small functions (`$p43_many`) is written as `<functions:R:N>`: the replay
        // builds the same N functions `fR_0`..`fR_{N-1}` (signature, summary `s`, visibility `public`).
        if ($options['compact'] ?? false) {
            foreach ($arguments['references'] as $r => $reference) {
                $arguments['references'][$r]['functions'] = "<functions:{$r}:".count($reference['functions']).'>';
            }
        }
        $entry = [
            'name' => $name, 'tool' => $tool, 'as' => $as,
            'arguments' => $arguments === [] ? new stdClass : $arguments,
            'at' => Carbon::now()->utc()->format('Y-m-d\TH:i:s\Z'),
            'response' => $response,
            'effects' => $effects,
        ];
        if ($rollBack) {
            $entry['php_rolled_back'] = true;
        }
        $p43_entries[] = $entry;
    }
};

$p43_long = static fn (int $length, string $char = 'a'): string => str_repeat($char, $length);
$p43_P = $p43_payload();

// 1. graphs-schema.
$p43_cases = [
    ['graphs_schema_all', 'graphs-schema', 'user_a', []],
];
foreach (['all', 'graph', 'reference', 'function', 'resource', 'edge', 'keys', 'vocabulary', 'relations', 'example'] as $p43_topic) {
    $p43_cases[] = ["graphs_schema_topic_{$p43_topic}", 'graphs-schema', 'user_a', ['topic' => $p43_topic]];
}
$p43_cases = array_merge($p43_cases, [
    ['graphs_schema_topic_unknown', 'graphs-schema', 'user_a', ['topic' => 'everything']],
    ['graphs_schema_topic_upper_case', 'graphs-schema', 'user_a', ['topic' => 'GRAPH']],
    ['graphs_schema_topic_null', 'graphs-schema', 'user_a', ['topic' => null]],
    ['graphs_schema_topic_empty', 'graphs-schema', 'user_a', ['topic' => '']],
    ['graphs_schema_topic_number', 'graphs-schema', 'user_a', ['topic' => 5]],
    ['graphs_schema_as_a_guest', 'graphs-schema', 'user_d', ['topic' => 'keys']],
]);
$p43_run($p43_cases);

// 2. Owners.
$p43_run([
    ['graphs_attach_issue', 'graphs-attach', 'user_a', $p43_on($p43_P, 'ENG-1')],
    ['graphs_attach_issue_again_lower_case_key_replaces', 'graphs-attach', 'user_a', $p43_on($p43_P, 'eng-1'), ['at' => '12:01:00']],
    ['graphs_attach_issue_trailing_newline', 'graphs-attach', 'user_a', $p43_on($p43_P, "ENG-1\n")],
    ['graphs_attach_issue_surrounding_spaces', 'graphs-attach', 'user_a', $p43_on($p43_P, '  ENG-1  ')],
    ['graphs_attach_issue_leading_zeros', 'graphs-attach', 'user_a', $p43_on($p43_P, 'ENG-0001')],
    ['graphs_attach_issue_past_php_int_max', 'graphs-attach', 'user_a', $p43_on($p43_P, 'ENG-99999999999999999999')],
    ['graphs_attach_issue_number_zero', 'graphs-attach', 'user_a', $p43_on($p43_P, 'ENG-0')],
    ['graphs_attach_issue_unknown_number', 'graphs-attach', 'user_a', $p43_on($p43_P, 'ENG-999')],
    ['graphs_attach_issue_unknown_team', 'graphs-attach', 'user_a', $p43_on($p43_P, 'ZZZ-1')],
    ['graphs_attach_issue_invalid_identifier', 'graphs-attach', 'user_a', $p43_on($p43_P, 'ENG1')],
    ['graphs_attach_issue_identifier_with_digits_in_the_key', 'graphs-attach', 'user_a', $p43_on($p43_P, 'EN2-1')],
    ['graphs_attach_issue_identifier_with_an_accent', 'graphs-attach', 'user_a', $p43_on($p43_P, 'ÉNG-1')],
    ['graphs_attach_issue_trashed', 'graphs-attach', 'user_a', $p43_on($p43_P, 'ENG-4')],
    ['graphs_attach_issue_archived', 'graphs-attach', 'user_a', $p43_on($p43_P, 'ENG-5')],
    ['graphs_attach_issue_of_another_workspace', 'graphs-attach', 'user_a', $p43_on($p43_P, 'OPS-1')],
    ['graphs_attach_project_by_slug', 'graphs-attach', 'user_a', ['owner_type' => 'project', 'owner' => 'platform'] + $p43_P],
    ['graphs_attach_project_slug_in_upper_case', 'graphs-attach', 'user_a', ['owner_type' => 'project', 'owner' => 'PLATFORM', 'title' => 'Upper'] + $p43_P],
    ['graphs_attach_project_trashed', 'graphs-attach', 'user_a', ['owner_type' => 'project', 'owner' => 'old'] + $p43_P],
    ['graphs_attach_project_of_another_workspace', 'graphs-attach', 'user_a', ['owner_type' => 'project', 'owner' => 'rollout'] + $p43_P],
    ['graphs_attach_project_unknown', 'graphs-attach', 'user_a', ['owner_type' => 'project', 'owner' => 'nope'] + $p43_P],
    ['graphs_attach_milestone_by_id', 'graphs-attach', 'user_a', ['owner_type' => 'milestone', 'owner' => '@milestone:platform/Alpha'] + $p43_P],
    ['graphs_attach_milestone_by_id_with_a_leading_zero', 'graphs-attach', 'user_a', ['owner_type' => 'milestone', 'owner' => '@milestone0:platform/Alpha', 'title' => 'Zero'] + $p43_P],
    ['graphs_attach_milestone_by_id_zero', 'graphs-attach', 'user_a', ['owner_type' => 'milestone', 'owner' => '0'] + $p43_P],
    ['graphs_attach_milestone_by_id_in_its_project', 'graphs-attach', 'user_a', ['owner_type' => 'milestone', 'owner' => '@milestone:zeta/Gamma', 'project_slug' => 'zeta'] + $p43_P],
    ['graphs_attach_milestone_by_id_in_another_project', 'graphs-attach', 'user_a', ['owner_type' => 'milestone', 'owner' => '@milestone:zeta/Gamma', 'project_slug' => 'platform'] + $p43_P],
    ['graphs_attach_milestone_by_id_of_another_workspace', 'graphs-attach', 'user_a', ['owner_type' => 'milestone', 'owner' => '@milestone:B:rollout/Alpha'] + $p43_P],
    ['graphs_attach_milestone_by_id_of_a_trashed_project', 'graphs-attach', 'user_a', ['owner_type' => 'milestone', 'owner' => '@milestone:old/Ancient'] + $p43_P],
    ['graphs_attach_milestone_by_name', 'graphs-attach', 'user_a', ['owner_type' => 'milestone', 'owner' => 'GAMMA', 'project_slug' => 'zeta', 'title' => 'By name'] + $p43_P],
    ['graphs_attach_milestone_by_name_without_project', 'graphs-attach', 'user_a', ['owner_type' => 'milestone', 'owner' => 'Alpha'] + $p43_P],
    ['graphs_attach_milestone_by_name_blank_project', 'graphs-attach', 'user_a', ['owner_type' => 'milestone', 'owner' => 'Alpha', 'project_slug' => '   '] + $p43_P],
    ['graphs_attach_milestone_by_name_null_project', 'graphs-attach', 'user_a', ['owner_type' => 'milestone', 'owner' => 'Alpha', 'project_slug' => null] + $p43_P],
    ['graphs_attach_milestone_by_name_ambiguous', 'graphs-attach', 'user_a', ['owner_type' => 'milestone', 'owner' => 'BETA', 'project_slug' => 'zeta'] + $p43_P],
    ['graphs_attach_milestone_by_name_missing', 'graphs-attach', 'user_a', ['owner_type' => 'milestone', 'owner' => 'Nope', 'project_slug' => 'zeta'] + $p43_P],
    ['graphs_attach_milestone_by_name_project_slug_spaced', 'graphs-attach', 'user_a', ['owner_type' => 'milestone', 'owner' => ' Gamma ', 'project_slug' => ' zeta ', 'title' => 'By name'] + $p43_P],
    ['graphs_attach_milestone_unknown_project', 'graphs-attach', 'user_a', ['owner_type' => 'milestone', 'owner' => 'Alpha', 'project_slug' => 'nope'] + $p43_P],
    ['graphs_attach_milestone_project_of_another_workspace', 'graphs-attach', 'user_a', ['owner_type' => 'milestone', 'owner' => 'Alpha', 'project_slug' => 'rollout'] + $p43_P],
    ['graphs_attach_milestone_of_a_trashed_project_by_name', 'graphs-attach', 'user_a', ['owner_type' => 'milestone', 'owner' => 'Ancient', 'project_slug' => 'old'] + $p43_P],
    ['graphs_attach_owner_type_invalid', 'graphs-attach', 'user_a', ['owner_type' => 'cycle', 'owner' => 'x'] + $p43_P],
    ['graphs_attach_owner_missing', 'graphs-attach', 'user_a', ['owner_type' => 'issue'] + $p43_P],
    ['graphs_attach_owner_not_a_string', 'graphs-attach', 'user_a', ['owner_type' => 'issue', 'owner' => 5] + $p43_P],
    ['graphs_attach_owner_too_long', 'graphs-attach', 'user_a', ['owner_type' => 'project', 'owner' => $p43_long(256)] + $p43_P],
    ['graphs_attach_project_slug_too_long', 'graphs-attach', 'user_a', ['owner_type' => 'milestone', 'owner' => 'Alpha', 'project_slug' => $p43_long(201)] + $p43_P],
    ['graphs_attach_owner_validation_errors', 'graphs-attach', 'user_a', ['owner_type' => 7, 'project_slug' => []] + $p43_P],
    ['graphs_attach_unknown_workspace', 'graphs-attach', 'user_a', $p43_on($p43_P) + ['workspace_slug' => 'nope']],
    ['graphs_attach_workspace_of_another_member', 'graphs-attach', 'user_a', $p43_on($p43_P) + ['workspace_slug' => 'p43-beta-works']],
    ['graphs_attach_as_a_member_keeps_the_creator', 'graphs-attach', 'user_c', $p43_on($p43_P, 'ENG-1'), ['at' => '12:02:00']],
    ['graphs_attach_as_a_guest', 'graphs-attach', 'user_d', $p43_on($p43_payload(['title' => 'Guest graph']), 'ENG-3')],
    ['graphs_attach_title_in_another_letter_case_replaces', 'graphs-attach', 'user_a', $p43_on($p43_payload(['title' => 'MILESTONES', 'stage' => 'implemented']), 'ENG-1'), ['at' => '12:03:00']],
    ['graphs_attach_same_title_on_another_owner_is_another_graph', 'graphs-attach', 'user_a', $p43_on($p43_P, 'ENG-3')],
    ['graphs_attach_in_workspace_b', 'graphs-attach', 'user_b', ['owner_type' => 'issue', 'owner' => 'OPS-1'] + $p43_payload([
        'title' => 'B only',
        'references' => [$p43_reference(['id' => 'b', 'file' => 'app/OnlyInB.php', 'class' => null, 'namespace' => null, 'class_type' => null])],
        'resources' => [],
        'edges' => [],
    ])],
]);

// 3. The payload: graph fields.
$p43_run([
    ['graphs_attach_empty_payload', 'graphs-attach', 'user_a', $p43_on([])],
    ['graphs_attach_graph_fields_invalid', 'graphs-attach', 'user_a', $p43_on($p43_payload([
        'title' => $p43_long(201), 'summary' => $p43_long(2001, 'é'), 'stage' => 'done', 'repo' => 'Open-AIMS', 'ref' => $p43_long(192),
    ]))],
    ['graphs_attach_graph_fields_wrong_types', 'graphs-attach', 'user_a', $p43_on($p43_payload([
        'title' => 5, 'summary' => ['a'], 'stage' => ['planned'], 'repo' => true, 'ref' => 1.5,
    ]))],
    ['graphs_attach_graph_fields_blank', 'graphs-attach', 'user_a', $p43_on($p43_payload([
        'title' => '  ', 'summary' => '', 'stage' => null, 'repo' => '', 'ref' => null,
    ]))],
    ['graphs_attach_summary_2000_multibyte', 'graphs-attach', 'user_a', $p43_on($p43_payload(['title' => 'Long summary', 'summary' => $p43_long(2000, 'é')]))],
    ['graphs_attach_repo_too_long', 'graphs-attach', 'user_a', $p43_on($p43_payload(['repo' => $p43_long(101)]))],
    ['graphs_attach_repo_leading_dot', 'graphs-attach', 'user_a', $p43_on($p43_payload(['repo' => '.aims']))],
    ['graphs_attach_repo_trailing_newline', 'graphs-attach', 'user_a', $p43_on($p43_payload(['title' => 'Newline repo', 'repo' => "open-aims\n", 'edges' => []]))],
    ['graphs_attach_references_not_an_array_is_a_500_in_php', 'graphs-attach', 'user_a', $p43_on($p43_payload(['references' => 'x']))],
    ['graphs_attach_references_a_number_is_a_500_in_php', 'graphs-attach', 'user_a', $p43_on($p43_payload(['references' => 5]))],
    ['graphs_attach_references_empty', 'graphs-attach', 'user_a', $p43_on($p43_payload(['references' => [], 'edges' => []]))],
    ['graphs_attach_references_301', 'graphs-attach', 'user_a', $p43_on($p43_payload(['references' => array_fill(0, 301, []), 'edges' => []]))],
    ['graphs_attach_resources_not_an_array_is_a_500_in_php', 'graphs-attach', 'user_a', $p43_on($p43_payload(['resources' => 'x', 'edges' => []]))],
    ['graphs_attach_resources_301', 'graphs-attach', 'user_a', $p43_on($p43_payload(['resources' => array_fill(0, 301, 'x'), 'edges' => []]))],
    ['graphs_attach_edges_not_an_array', 'graphs-attach', 'user_a', $p43_on($p43_payload(['edges' => 'x']))],
    ['graphs_attach_edges_2001', 'graphs-attach', 'user_a', $p43_on($p43_payload(['edges' => array_fill(0, 2001, null)]))],
    ['graphs_attach_resources_and_edges_null', 'graphs-attach', 'user_a', $p43_on($p43_payload(['title' => 'Nulls', 'resources' => null, 'edges' => null]))],
    ['graphs_attach_resources_and_edges_missing', 'graphs-attach', 'user_a', $p43_on($p43_without($p43_payload(['title' => 'Missing']), 'resources', 'edges'))],
]);

// 4. References.
$p43_run([
    ['graphs_attach_reference_not_an_array', 'graphs-attach', 'user_a', $p43_on($p43_payload(['references' => ['x', 5, null], 'edges' => []]))],
    ['graphs_attach_reference_empty_object', 'graphs-attach', 'user_a', $p43_on($p43_payload(['references' => [new stdClass], 'edges' => []]))],
    ['graphs_attach_reference_missing_everything_but_its_id', 'graphs-attach', 'user_a', $p43_on($p43_payload(['references' => [['id' => 'bare']], 'edges' => []]))],
    ['graphs_attach_reference_ids', 'graphs-attach', 'user_a', $p43_on($p43_payload(['references' => [
        $p43_reference(['id' => '', 'context' => 'web']),
        $p43_reference(['id' => 5, 'context' => 'web']),
        $p43_reference(['id' => 'a:b', 'context' => 'web']),
        $p43_reference(['id' => $p43_long(101), 'context' => 'web']),
        $p43_reference(['id' => ['x'], 'context' => 'web']),
        $p43_without($p43_reference(['context' => 'web']), 'id'),
        $p43_reference(['id' => null, 'context' => 'web']),
    ], 'edges' => []]))],
    ['graphs_attach_reference_ids_distinct', 'graphs-attach', 'user_a', $p43_on($p43_payload(['references' => [
        $p43_reference(),
        $p43_reference(['file' => 'app/Other.php']),
        $p43_reference(['id' => '1', 'file' => 'app/One.php']),
        $p43_reference(['id' => '01', 'file' => 'app/OneAgain.php']),
        $p43_reference(['id' => '1e1', 'file' => 'app/Ten.php']),
        $p43_reference(['id' => '10', 'file' => 'app/TenAgain.php']),
        $p43_reference(['id' => 'Case', 'file' => 'app/Case.php']),
        $p43_reference(['id' => 'case', 'file' => 'app/LowerCase.php']),
    ], 'edges' => []]))],
    ['graphs_attach_reference_id_distinct_with_a_number', 'graphs-attach', 'user_a', $p43_on($p43_payload(['references' => [
        $p43_reference(['id' => '7']),
        $p43_reference(['id' => 7, 'file' => 'app/Seven.php']),
    ], 'edges' => []]))],
    ['graphs_attach_references_as_an_object', 'graphs-attach', 'user_a', $p43_on($p43_payload(['references' => [
        'first' => $p43_reference(['context' => 'web']),
        'Second Ref' => $p43_reference(['id' => '', 'role' => 'helper']),
        'has.dot' => $p43_reference(['id' => 'dotted', 'change' => 'gone']),
        '5' => $p43_reference(['id' => 'five', 'class_type' => 'blob']),
        '07' => $p43_reference(['id' => 'seven', 'class_type' => 'blob']),
        '1a' => $p43_reference(['id' => 'onea', 'class_type' => 'blob']),
    ], 'edges' => []]))],
    ['graphs_attach_references_as_an_object_valid', 'graphs-attach', 'user_a', $p43_on($p43_payload(['title' => 'Object', 'references' => [
        'first' => $p43_reference(),
    ]]))],
    ['graphs_attach_reference_files_unsafe', 'graphs-attach', 'user_a', $p43_on($p43_payload(['references' => array_map(
        static fn (array $pair): array => $p43_reference(['id' => $pair[0], 'file' => $pair[1]]),
        [
            ['parent', '../etc/passwd'], ['absolute', '/app/Models/Issue.php'], ['inner', 'app/Models/../Issue.php'],
            ['backslash', 'app\\Models\\Issue.php'], ['hash', 'app/Models/Issue.php#Issue'], ['colon', 'c:/app.php'],
            ['double', 'app//Issue.php'], ['trailing', 'app/'], ['dot', './app.php'], ['dots3', 'app/.../x.php'],
            ['long', $p43_long(513)], ['number', 5], ['empty', ''], ['spaces', '   '],
        ],
    ), 'edges' => []]))],
    ['graphs_attach_reference_vocabularies', 'graphs-attach', 'user_a', $p43_on($p43_payload(['references' => [
        $p43_reference(['context' => 'web', 'role' => 'helper', 'change' => 'gone', 'class_type' => 'blob']),
        $p43_reference(['id' => 'b', 'context' => ['backend'], 'role' => 5, 'change' => true, 'class_type' => null]),
        $p43_reference(['id' => 'c', 'context' => 'BACKEND', 'role' => ' model', 'change' => 'read ']),
    ], 'edges' => []]))],
    ['graphs_attach_reference_texts', 'graphs-attach', 'user_a', $p43_on($p43_payload(['references' => [
        $p43_reference(['description' => $p43_long(2001), 'purpose' => '', 'summary' => 5]),
        $p43_without($p43_reference(['id' => 'b']), 'description', 'purpose', 'summary'),
    ], 'edges' => []]))],
    ['graphs_attach_reference_class_fields', 'graphs-attach', 'user_a', $p43_on($p43_payload(['references' => [
        $p43_reference(['class' => '1Abc', 'namespace' => $p43_long(256), 'extends' => $p43_long(256), 'language' => $p43_long(33), 'implements' => 'x']),
        $p43_without($p43_reference(['id' => 'b']), 'namespace', 'class_type'),
        $p43_reference(['id' => 'c', 'namespace' => null, 'class_type' => null]),
        $p43_reference(['id' => 'd', 'namespace' => '', 'class_type' => '']),
        $p43_without($p43_reference(['id' => 'e', 'class' => '']), 'namespace', 'class_type'),
        $p43_without($p43_reference(['id' => 'f', 'class' => null]), 'namespace', 'class_type'),
        $p43_reference(['id' => 'g', 'class' => 5, 'language' => 5, 'extends' => 5, 'implements' => [5, 'Ok', $p43_long(256)]]),
        $p43_reference(['id' => 'h', 'class' => 'Bad-Name', 'namespace' => 5]),
        $p43_reference(['id' => 'i', 'class' => "Trailing\n"]),
    ], 'edges' => []]))],
    ['graphs_attach_reference_functions_missing_or_wrong', 'graphs-attach', 'user_a', $p43_on($p43_payload(['references' => [
        $p43_without($p43_reference(), 'functions'),
        $p43_reference(['id' => 'b', 'functions' => null]),
        $p43_reference(['id' => 'c', 'functions' => 'x']),
        $p43_reference(['id' => 'd', 'functions' => array_fill(0, 101, null)]),
        $p43_reference(['id' => 'e', 'functions' => []]),
    ], 'edges' => []]))],
]);

// 5. Functions, resources and edges.
$p43_run([
    ['graphs_attach_function_fields', 'graphs-attach', 'user_a', $p43_on($p43_payload(['references' => [$p43_reference(['functions' => [
        'x',
        [],
        $p43_function(['name' => '1bad', 'signature' => $p43_long(1025), 'visibility' => 'open', 'summary' => '', 'change' => 'gone']),
        $p43_function(['name' => $p43_long(256), 'lines' => [1], 'side_effects' => ['db_read', 'teleport', 5, null], 'throws' => [5, $p43_long(256)]]),
        $p43_function(['lines' => [0, 'x'], 'side_effects' => 'db_read', 'throws' => 'Exception']),
        $p43_function(['lines' => ['3', 4.0], 'change' => null, 'side_effects' => null, 'throws' => null]),
        $p43_function(['lines' => [1, 2, 3]]),
        $p43_function(['lines' => 'x']),
        $p43_function(['lines' => ['a' => 1, 'b' => -2]]),
        $p43_function(['name' => 'dollar$', 'visibility' => ['public']]),
    ]])], 'edges' => []]))],
    ['graphs_attach_resource_fields', 'graphs-attach', 'user_a', $p43_on($p43_payload(['resources' => [
        'x',
        [],
        $p43_resource(['id' => 'update', 'type' => 'thing', 'name' => $p43_long(256), 'description' => '', 'change' => 'gone']),
        $p43_resource(['id' => 'a:b', 'name' => 5]),
        $p43_resource(['id' => 'r1']),
        $p43_resource(['id' => 'r1', 'type' => 'table']),
        $p43_resource(['id' => 'update']),
        $p43_without($p43_resource(['id' => 'r2']), 'description', 'change', 'type', 'name'),
    ], 'edges' => []]))],
    ['graphs_attach_resource_id_matches_a_non_string_reference_id', 'graphs-attach', 'user_a', $p43_on($p43_payload([
        'references' => [$p43_reference(['id' => 7]), $p43_reference(['id' => null, 'file' => 'app/Null.php']), $p43_reference(['id' => true, 'file' => 'app/True.php'])],
        'resources' => [$p43_resource(['id' => 7]), $p43_resource(['id' => '7']), $p43_resource(['id' => null]), $p43_resource(['id' => 7.0]), $p43_resource(['id' => true])],
        'edges' => [],
    ]))],
    ['graphs_attach_resource_without_id_matches_a_null_reference_id_is_a_500_in_php', 'graphs-attach', 'user_a', $p43_on($p43_payload([
        'references' => [$p43_reference(['id' => null])],
        'resources' => [$p43_without($p43_resource(), 'id')],
        'edges' => [],
    ]))],
    ['graphs_attach_reference_lists', 'graphs-attach', 'user_a', $p43_on($p43_payload(['references' => [
        $p43_reference(['implements' => [['a'], 5, [], null, ['b' => 1], 'ok'], 'functions' => [
            $p43_function(['side_effects' => [null, 'DB_READ', ['x'], [], 'mail'], 'throws' => [null, [], ['a'], 7, 'ok'], 'lines' => [['1'], '2x']]),
            $p43_function(['side_effects' => ['a' => 'db_read', 'b' => 'nope'], 'throws' => ['x' => 5], 'lines' => [1.5, true]]),
            $p43_function(['lines' => ['9', ' 3'], 'change' => 'read']),
            $p43_function(['lines' => [1, 2], 'side_effects' => [], 'throws' => []]),
        ]]),
    ], 'edges' => []]))],
    ['graphs_attach_function_texts', 'graphs-attach', 'user_a', $p43_on($p43_payload(['references' => [$p43_reference(['functions' => [
        $p43_function(['name' => '', 'signature' => '  ', 'summary' => $p43_long(2001), 'visibility' => '']),
        $p43_function(['name' => 5, 'signature' => 5, 'summary' => ['x'], 'visibility' => 5, 'change' => 5]),
        $p43_function(['name' => "ok\n", 'change' => '']),
        $p43_function(['name' => 'é']),
    ]])], 'edges' => []]))],
    ['graphs_attach_resource_id_array_matches_a_reference_id_array_is_a_500_in_php', 'graphs-attach', 'user_a', $p43_on($p43_payload([
        'references' => [$p43_reference(['id' => ['a']])],
        'resources' => [$p43_resource(['id' => ['a']])],
        'edges' => [],
    ]))],
    ['graphs_attach_edge_fields', 'graphs-attach', 'user_a', $p43_on($p43_payload(['edges' => [
        'x',
        [],
        ['from' => 5, 'to' => $p43_long(1101), 'relation' => 'owns', 'label' => $p43_long(256)],
        ['from' => '', 'to' => null, 'relation' => null, 'label' => 5],
    ]]))],
    ['graphs_attach_edge_endpoint_unknown', 'graphs-attach', 'user_a', $p43_on($p43_payload(['edges' => [
        ['from' => 'update#handle', 'to' => 'ghost#run', 'relation' => 'calls'],
        ['from' => 'nowhere', 'to' => 'column', 'relation' => 'calls'],
        ['from' => 'open-aims:app/Nowhere.php', 'to' => 'update#missing', 'relation' => 'calls'],
        ['from' => 'Update', 'to' => 'COLUMN', 'relation' => 'calls'],
    ]]))],
    ['graphs_attach_edge_endpoints_cut_at_25', 'graphs-attach', 'user_a', $p43_on($p43_payload(['edges' => array_map(
        static fn (int $i): array => ['from' => "ghost{$i}", 'to' => "open-aims:ghost/{$i}.php", 'relation' => 'calls'],
        range(0, 13),
    )]))],
    ['graphs_attach_edges_as_an_object', 'graphs-attach', 'user_a', $p43_on($p43_payload(['edges' => [
        'first' => ['from' => 'update#handle', 'to' => 'ghost', 'relation' => 'calls'],
        'bad' => ['from' => 'update', 'to' => 'column', 'relation' => 'owns'],
    ]]))],
    ['graphs_attach_edges_as_an_object_endpoints', 'graphs-attach', 'user_a', $p43_on($p43_payload(['edges' => [
        'first' => ['from' => 'update#handle', 'to' => 'ghost', 'relation' => 'calls'],
        '7' => ['from' => 'nowhere', 'to' => 'column', 'relation' => 'calls'],
    ]]))],
    ['graphs_attach_edge_to_the_file_of_a_class_reference_in_the_same_payload', 'graphs-attach', 'user_a', $p43_on($p43_payload(['title' => 'Own file', 'repo' => 'fresh', 'edges' => [
        ['from' => 'update', 'to' => 'fresh:app/Modules/Issues/Mcp/Tools/IssuesUpdate.php', 'relation' => 'uses'],
    ]]))],
    ['graphs_attach_edge_to_a_key_of_the_same_payload', 'graphs-attach', 'user_a', $p43_on($p43_payload(['title' => 'Own key', 'repo' => 'fresh2', 'edges' => [
        ['from' => 'fresh2:app/Modules/Issues/Mcp/Tools/IssuesUpdate.php#IssuesUpdate::handle', 'to' => 'fresh2:resource:column:issues.project_milestone_id', 'relation' => 'writes', 'label' => 'by key'],
    ]]))],
    ['graphs_attach_edge_to_an_existing_canonical_key', 'graphs-attach', 'user_a', $p43_on($p43_payload(['title' => 'Existing key', 'references' => [$p43_reference([
        'id' => 'resolver', 'file' => 'app/Modules/Issues/Mcp/Tools/ResolvesIssueRefs.php', 'class' => 'ResolvesIssueRefs', 'class_type' => 'trait',
        'functions' => [$p43_function(['name' => 'resolveProjectMilestone', 'signature' => 'resolveProjectMilestone(?int $projectId, string $reference): array', 'visibility' => 'private'])],
    ])], 'resources' => [], 'edges' => [
        ['from' => 'open-aims:app/Modules/Issues/Mcp/Tools/IssuesUpdate.php#IssuesUpdate::handle', 'to' => 'resolver#resolveProjectMilestone', 'relation' => 'calls'],
        ['from' => 'open-aims:app/Modules/Issues/Mcp/Tools/IssuesUpdate.php', 'to' => 'resolver', 'relation' => 'uses'],
    ]]))],
    ['graphs_attach_edge_to_a_key_only_in_another_workspace', 'graphs-attach', 'user_a', $p43_on($p43_payload(['edges' => [
        ['from' => 'update', 'to' => 'open-aims:app/OnlyInB.php', 'relation' => 'uses'],
    ]]))],
    ['graphs_attach_edges_deduplicated_first_label_wins', 'graphs-attach', 'user_a', $p43_on($p43_payload(['title' => 'Duplicates', 'edges' => [
        ['from' => 'update#handle', 'to' => 'column', 'relation' => 'writes', 'label' => 'first'],
        ['from' => 'update#handle', 'to' => 'column', 'relation' => 'writes', 'label' => 'second'],
        ['from' => 'open-aims:app/Modules/Issues/Mcp/Tools/IssuesUpdate.php#IssuesUpdate::handle', 'to' => 'column', 'relation' => 'writes', 'label' => 'third'],
        ['from' => 'update#handle', 'to' => 'column', 'relation' => 'reads'],
        ['from' => 'update', 'to' => 'update', 'relation' => 'uses', 'label' => null],
    ]]))],
    ['graphs_attach_problems_cut_at_25', 'graphs-attach', 'user_a', $p43_on($p43_payload(['references' => array_map(
        static fn (int $i): array => $p43_reference(['id' => "r{$i}", 'context' => 'web', 'role' => 'helper']),
        range(0, 13),
    ), 'edges' => []]))],
    ['graphs_attach_schema_problems_hide_edge_problems', 'graphs-attach', 'user_a', $p43_on($p43_payload(['stage' => 'done', 'edges' => [
        ['from' => 'ghost', 'to' => 'column', 'relation' => 'calls'],
    ]]))],
]);

// 6. What a write stores.
$p43_run([
    ['graphs_attach_writes_nodes_texts_and_meta', 'graphs-attach', 'user_a', ['owner_type' => 'project', 'owner' => 'zeta'] + $p43_payload([
        'title' => 'Everything', 'repo' => 'meta',
        'references' => [
            $p43_reference(['id' => 'tool', 'file' => 'app/Tool.PHP', 'extends' => 'Tool', 'implements' => ['A', 'B'], 'functions' => [
                $p43_function(['lines' => [10, 20], 'side_effects' => ['db_read', 'db_write'], 'throws' => ['App\\Exceptions\\Gone'], 'change' => 'added']),
                $p43_function(['name' => 'zero', 'signature' => '0', 'visibility' => 'private', 'summary' => '0', 'side_effects' => [], 'throws' => ['0']]),
            ]]),
            $p43_reference(['id' => 'blade', 'file' => 'resources/views/page.blade.php', 'class' => null, 'namespace' => null, 'class_type' => null, 'functions' => [], 'change' => 'read']),
            $p43_reference(['id' => 'nolang', 'file' => 'Makefile', 'class' => null, 'functions' => [], 'change' => 'removed', 'language' => null]),
            $p43_reference(['id' => 'given', 'file' => 'src/thing.ts', 'class' => 'Thing', 'namespace' => 'src', 'class_type' => 'component', 'language' => 'TS!', 'extends' => '0', 'implements' => [], 'functions' => []]),
            $p43_reference(['id' => 'samefile', 'file' => 'app/Tool.PHP', 'class' => null, 'namespace' => null, 'class_type' => null, 'change' => 'read', 'summary' => 'Second mention of the file.', 'functions' => [
                $p43_function(['name' => 'helper', 'summary' => 'A free function.']),
            ]]),
            $p43_reference(['id' => 'env', 'file' => '.env.example', 'class' => null, 'functions' => [], 'change' => 'read']),
        ],
        'resources' => [
            $p43_resource(),
            $p43_resource(['id' => 'route', 'type' => 'route', 'name' => 'GET /x/{id}', 'change' => 'read']),
        ],
        'edges' => [
            ['from' => 'tool#handle', 'to' => 'column', 'relation' => 'writes', 'label' => 'stores'],
            ['from' => 'route', 'to' => 'tool', 'relation' => 'routes_to'],
            ['from' => 'samefile#helper', 'to' => 'tool#zero', 'relation' => 'calls'],
            ['from' => 'blade', 'to' => 'nolang', 'relation' => 'uses'],
        ],
    ]), ['at' => '12:10:00']],
    ['graphs_attach_shared_node_latest_values_win', 'graphs-attach', 'user_a', ['owner_type' => 'project', 'owner' => 'platform'] + $p43_payload([
        'title' => 'Shared', 'repo' => 'meta',
        'references' => [
            $p43_reference(['id' => 'tool', 'file' => 'app/Tool.PHP', 'context' => 'tests', 'description' => 'Seen again.', 'functions' => [
                $p43_function(['summary' => 'Handled the second way.', 'visibility' => 'protected']),
            ]]),
        ],
        'resources' => [],
        'edges' => [],
    ]), ['at' => '12:11:00']],
    ['graphs_attach_identical_second_attach_keeps_updated_at', 'graphs-attach', 'user_a', ['owner_type' => 'project', 'owner' => 'platform'] + $p43_payload([
        'title' => 'Shared', 'repo' => 'meta',
        'references' => [
            $p43_reference(['id' => 'tool', 'file' => 'app/Tool.PHP', 'context' => 'tests', 'description' => 'Seen again.', 'functions' => [
                $p43_function(['summary' => 'Handled the second way.', 'visibility' => 'protected']),
            ]]),
        ],
        'resources' => [],
        'edges' => [],
    ])],
    ['graphs_attach_class_key_becomes_a_function_without_class', 'graphs-attach', 'user_a', ['owner_type' => 'milestone', 'owner' => '@milestone:zeta/Gamma'] + $p43_payload([
        'title' => 'Flip', 'repo' => 'meta',
        'references' => [
            $p43_reference(['id' => 'free', 'file' => 'app/Tool.PHP', 'class' => null, 'namespace' => null, 'class_type' => null, 'functions' => [
                $p43_function(['name' => 'IssuesUpdate', 'signature' => 'IssuesUpdate()', 'lines' => [1, 2]]),
            ]]),
        ],
        'resources' => [],
        'edges' => [],
    ]), ['at' => '12:12:00']],
    ['graphs_attach_function_key_becomes_a_class_again', 'graphs-attach', 'user_a', ['owner_type' => 'issue', 'owner' => 'ENG-5'] + $p43_payload([
        'title' => 'Flop', 'repo' => 'meta',
        'references' => [
            $p43_reference(['id' => 'tool', 'file' => 'app/Tool.PHP', 'functions' => []]),
        ],
        'resources' => [],
        'edges' => [],
    ]), ['at' => '12:13:00']],
    ['graphs_attach_empty_class_with_null_namespace_and_type_is_a_class', 'graphs-attach', 'user_a', ['owner_type' => 'issue', 'owner' => 'ENG-5'] + $p43_payload([
        'title' => 'Empty class', 'repo' => 'meta',
        'references' => [$p43_reference(['id' => 'empty', 'file' => 'app/Empty.php', 'class' => '', 'namespace' => null, 'class_type' => null])],
        'resources' => [],
        'edges' => [['from' => 'empty#handle', 'to' => 'empty', 'relation' => 'uses']],
    ])],
    ['graphs_attach_empty_class_without_namespace_is_a_500_in_php', 'graphs-attach', 'user_a', ['owner_type' => 'issue', 'owner' => 'ENG-5'] + $p43_payload([
        'title' => 'Empty class missing', 'repo' => 'meta',
        'references' => [$p43_without($p43_reference(['id' => 'empty', 'file' => 'app/Empty.php', 'class' => '']), 'namespace', 'class_type')],
        'resources' => [],
        'edges' => [],
    ])],
    ['graphs_attach_the_schema_example', 'graphs-attach', 'user_a', ['owner_type' => 'issue', 'owner' => 'ENG-3'] + App\Modules\Graphs\Support\GraphSchema::example()],
    ['graphs_attach_the_schema_example_again', 'graphs-attach', 'user_a', ['owner_type' => 'issue', 'owner' => 'ENG-3'] + App\Modules\Graphs\Support\GraphSchema::example(), ['at' => '12:14:00']],
]);

// 7. Sizes: PHP's limits and the port's added caps (D61, D62).
$p43_longKey = $p43_payload([
    'title' => 'Long key',
    'repo' => 'r'.$p43_long(99),
    'references' => [$p43_reference([
        'id' => 'long',
        'file' => $p43_long(512),
        'class' => 'C'.$p43_long(254),
        'functions' => [$p43_function(['name' => 'f'.$p43_long(254)])],
    ])],
    'resources' => [],
    'edges' => [],
]);
$p43_fits = $p43_payload([
    'title' => 'Key of 1024',
    'repo' => 'r'.$p43_long(99),
    'references' => [$p43_reference([
        'id' => 'fits',
        'file' => $p43_long(512),
        'class' => 'C'.$p43_long(254),
        'functions' => [$p43_function(['name' => 'f'.$p43_long(152)])],
    ])],
    'resources' => [],
    'edges' => [],
]);
$p43_arrays = static fn (int $size, string $title): array => $p43_payload([
    'title' => $title,
    'references' => [$p43_reference([
        'implements' => array_map(static fn (int $i): string => "I{$i}", range(1, $size)),
        'functions' => [$p43_function([
            'throws' => array_map(static fn (int $i): string => "E{$i}", range(1, $size)),
            'side_effects' => array_fill(0, $size, 'db_read'),
        ])],
    ])],
]);
$p43_run([
    ['graphs_attach_function_key_of_1024', 'graphs-attach', 'user_a', $p43_on($p43_fits)],
    ['graphs_attach_function_key_longer_than_1024_is_a_500_in_php', 'graphs-attach', 'user_a', $p43_on($p43_longKey)],
    ['graphs_attach_arrays_of_100', 'graphs-attach', 'user_a', $p43_on($p43_arrays(100, 'Arrays of 100'))],
    ['graphs_attach_arrays_of_101', 'graphs-attach', 'user_a', $p43_on($p43_arrays(101, 'Arrays of 101')), ['php_rolled_back' => true]],
    ['graphs_attach_2000_functions', 'graphs-attach', 'user_a', $p43_on($p43_payload(['title' => '2000 functions', 'references' => $p43_many(2000), 'resources' => [], 'edges' => []])), ['compact' => true]],
    ['graphs_attach_2001_functions', 'graphs-attach', 'user_a', $p43_on($p43_payload(['title' => '2001 functions', 'references' => $p43_many(2001), 'resources' => [], 'edges' => []])), ['php_rolled_back' => true, 'compact' => true]],
    ['graphs_attach_2001_functions_with_other_problems', 'graphs-attach', 'user_a', $p43_on($p43_payload(['title' => '2001 functions', 'stage' => 'done', 'references' => $p43_many(2001), 'resources' => [], 'edges' => []])), ['compact' => true]],
]);

write_fixture($outDir, 'mcp-calls-graphs-ingest.json', $p43_entries);

DB::rollBack();
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow(Carbon::parse('2026-01-15 12:00:00', 'UTC'));
app()->forgetInstance('current.workspace');
