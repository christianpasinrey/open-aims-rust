<?php

declare(strict_types=1);

/*
 * Phase 4, Task 4.4: the MCP tools `graphs-list`, `graphs-get` and `graphs-delete`, as PHP answers
 * them. Output: mcp-calls-graphs-read.json, one entry per case with the JSON-RPC result, the frozen
 * clock of the call (`at`) and the database effects the case left (`effects.counts`: the row counts
 * of the four graph tables per workspace).
 *
 * Included by dump-contract.php (see sections/README.md). Every case runs in order on one world,
 * the same world as `p4-3-ingest.php` (`tests/support/graphs_world.rs::graphs_world` rebuilds it;
 * keep the three in step): two workspaces seeded by `$seedWorkspace` with `p43-` emails and slugs,
 * a member (cleo) and a guest (dan) of Alpha Lab, a project `zeta` with milestones `Beta`, `beta`
 * and `Gamma`, a trashed project `old`, a trashed ENG-4 and an archived ENG-5. The graphs the cases
 * read are written by the section's first cases (`graphs-attach`).
 *
 * A milestone id is the database's: arguments name it `@milestone:<project>/<name>` and answers
 * write it `<milestone:<project>/<name>>`. A graph id is named `@graph:<title>` in arguments (the id
 * the attach of that title answered) and written `<graph:<title>>` in error texts; JSON answers carry
 * the dump's usual `<id:graph:N>`. PHP leaves the order of equal titles open: the titles of one owner
 * differ under the column's collation, so the order is defined.
 */

use App\Modules\Issues\Models\Issue;
use App\Modules\Projects\Models\Project;
use App\Modules\Projects\Models\ProjectMilestone;
use App\Modules\Teams\Models\WorkflowState;
use App\Modules\Workspaces\Models\WorkspaceMember;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;

DB::beginTransaction();
$p44_savedTick = $tick;
$tick = 0;
Carbon::setTestNow(Carbon::parse('2026-01-15 09:00:00', 'UTC'));

// --- The world of p4-3-ingest.php, built the same way. ---
$p44_a = $seedWorkspace('Ada Example', 'p43-ada@example.test', 'Alpha Lab', 'p43-alpha-lab', 'Engineering', 'ENG', 'backend', 'Platform', 'platform', [
    'Set up CI pipeline', 'Write onboarding guide', 'Fix login redirect',
]);
$p44_b = $seedWorkspace('Ben Example', 'p43-ben@example.test', 'Beta Works', 'p43-beta-works', 'Operations', 'OPS', 'infra', 'Rollout', 'rollout', [
    'Provision staging cluster', 'Document runbooks', 'Rotate API credentials',
]);
app()->forgetInstance('current.workspace');
$tick = $p44_savedTick;

$p44_at = static function (string $time): void {
    Carbon::setTestNow(Carbon::parse("2026-01-15 {$time}", 'UTC'));
};
$p44_workspace = $p44_a['workspace'];
$p44_team = $p44_a['team'];
$p44_user = static function (string $name, string $email, string $role) use ($p44_workspace): App\Models\User {
    $user = new App\Models\User(['name' => $name, 'email' => $email, 'password' => 'password']);
    $user->forceFill(['email_verified_at' => Carbon::now()])->save();
    WorkspaceMember::create(['workspace_id' => $p44_workspace->id, 'user_id' => $user->id, 'role' => $role, 'joined_at' => Carbon::now()]);

    return $user;
};

$p44_at('10:00:00');
$p44_cleo = $p44_user('Cleo Example', 'p43-cleo@example.test', 'member');
$p44_at('10:01:00');
$p44_dan = $p44_user('Dan Example', 'p43-dan@example.test', 'guest');

$p44_at('10:02:00');
$p44_zeta = Project::create([
    'workspace_id' => $p44_workspace->id, 'name' => 'Zeta', 'slug' => 'zeta', 'creator_user_id' => $p44_a['user']->id, 'color' => '#a855f7',
]);
foreach (['Beta', 'beta', 'Gamma'] as $p44_i => $p44_name) {
    ProjectMilestone::create(['project_id' => $p44_zeta->id, 'name' => $p44_name, 'sort_order' => $p44_i]);
}
$p44_at('10:03:00');
$p44_old = Project::create([
    'workspace_id' => $p44_workspace->id, 'name' => 'Old', 'slug' => 'old', 'creator_user_id' => $p44_a['user']->id, 'color' => '#a855f7',
]);
ProjectMilestone::create(['project_id' => $p44_old->id, 'name' => 'Ancient', 'sort_order' => 0]);
$p44_old->delete();

$p44_at('10:04:00');
$p44_todo = WorkflowState::query()->withoutGlobalScopes()->where('team_id', $p44_team->id)->where('name', 'Todo')->firstOrFail();
Issue::create([
    'workspace_id' => $p44_workspace->id, 'team_id' => $p44_team->id, 'number' => 4, 'title' => 'Trashed issue',
    'workflow_state_id' => $p44_todo->id, 'creator_user_id' => $p44_a['user']->id,
])->delete();
Issue::create([
    'workspace_id' => $p44_workspace->id, 'team_id' => $p44_team->id, 'number' => 5, 'title' => 'Archived issue',
    'workflow_state_id' => $p44_todo->id, 'creator_user_id' => $p44_a['user']->id, 'archived_at' => Carbon::now(),
]);
$p44_team->update(['issue_counter' => 5]);

app()->forgetInstance('current.workspace');
$p44_at('12:00:00');

$p44_users = ['user_a' => $p44_a['user'], 'user_b' => $p44_b['user'], 'user_c' => $p44_cleo, 'user_d' => $p44_dan];
$p44_workspaces = ['A' => $p44_a['workspace']->id, 'B' => $p44_b['workspace']->id];

// --- Placeholders. ---
$p44_milestones = []; // label => id
foreach (DB::table('project_milestones')->join('projects', 'projects.id', '=', 'project_milestones.project_id')
    ->whereIn('projects.workspace_id', array_values($p44_workspaces))
    ->orderBy('project_milestones.id')
    ->get(['project_milestones.id', 'project_milestones.name', 'projects.slug', 'projects.workspace_id']) as $p44_row) {
    $p44_label = ($p44_row->workspace_id === $p44_workspaces['B'] ? 'B:' : '').$p44_row->slug.'/'.$p44_row->name;
    $p44_milestones[$p44_label] = (int) $p44_row->id;
}
$p44_graphs = []; // title => id, as the attach answered it
$p44_resolve = static function (mixed $value) use (&$p44_resolve, $p44_milestones, &$p44_graphs): mixed {
    if (is_array($value)) {
        return array_map($p44_resolve, $value);
    }
    if (is_string($value) && preg_match('/^@milestone(0?):(.+)$/', $value, $m) === 1) {
        return $m[1].$p44_milestones[$m[2]];
    }
    if (is_string($value) && preg_match('/^@graph:(.+)$/', $value, $m) === 1) {
        return $p44_graphs[$m[1]];
    }

    return $value;
};
$p44_swapText = static function (string $text) use ($p44_milestones, &$p44_graphs): string {
    foreach ($p44_milestones as $label => $id) {
        $text = str_replace(
            ['"identifier":"'.$id.'"', '/milestones/'.$id.'"', 'Milestone '.$id.' not found'],
            ['"identifier":"<milestone:'.$label.'>"', '/milestones/<milestone:'.$label.'>"', 'Milestone <milestone:'.$label.'> not found'],
            $text,
        );
    }
    foreach ($p44_graphs as $title => $id) {
        $text = str_replace(
            ['Graph '.$id.' not found', 'delete graph '.$id.' ('],
            ['Graph <graph:'.$title.'> not found', 'delete graph <graph:'.$title.'> ('],
            $text,
        );
    }

    return $text;
};
$p44_counts = static function () use ($p44_workspaces): array {
    $counts = [];
    foreach ($p44_workspaces as $label => $workspaceId) {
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

// --- Payloads. ---
$p44_function = static fn (array $overrides = []): array => array_merge([
    'name' => 'handle',
    'signature' => 'handle(Request $request): Response',
    'visibility' => 'public',
    'summary' => 'Applies the partial update.',
], $overrides);
$p44_reference = static fn (array $overrides = []): array => array_merge([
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
    'functions' => [$p44_function()],
], $overrides);
$p44_payload = static fn (array $overrides = []): array => array_merge([
    'title' => 'alpha',
    'summary' => 'Link issues to milestones.',
    'stage' => 'planned',
    'repo' => 'open-aims',
    'ref' => 'feat/issue-milestones',
    'references' => [$p44_reference()],
    'resources' => [[
        'id' => 'column', 'type' => 'column', 'name' => 'issues.project_milestone_id',
        'description' => 'Milestone an issue belongs to.', 'change' => 'added',
    ]],
    'edges' => [['from' => 'update#handle', 'to' => 'column', 'relation' => 'writes', 'label' => 'stores']],
], $overrides);
$p44_on = static fn (array $payload, string $type, string $owner, ?string $project = null): array => ['owner_type' => $type, 'owner' => $owner]
    + ($project === null ? [] : ['project_slug' => $project]) + $payload;

// --- Running cases. ---
$p44_entries = [];
$p44_run = static function (array $cases) use (&$p44_entries, &$p44_graphs, $kernel, $p44_users, $p44_resolve, $p44_swapText, $p44_counts): void {
    foreach ($cases as $case) {
        [$name, $tool, $as, $arguments] = $case;
        $options = $case[4] ?? [];
        if (isset($options['at'])) {
            Carbon::setTestNow(Carbon::parse("2026-01-15 {$options['at']}", 'UTC'));
        }
        $reply = mcp($kernel, $p44_users[$as], 'tools/call', ['name' => $tool, 'arguments' => (object) $p44_resolve($arguments)], 100 + count($p44_entries));
        if ($tool === 'graphs-attach' && isset($reply->result) && empty($reply->result->isError)) {
            $p44_graphs[$arguments['title']] = (int) json_decode((string) $reply->result->content[0]->text, true)['id'];
        }
        // PHP reads `$graph->edges` without an order (MySQL answers in the order of whatever index it
        // picks); the port orders them by id (D83), so the dump sorts PHP's edges by id the same way.
        if ($tool === 'graphs-get' && isset($reply->result) && empty($reply->result->isError)) {
            $document = json_decode((string) $reply->result->content[0]->text, true);
            $byId = DB::table('graph_edges')
                ->join('graph_nodes as s', 's.id', '=', 'graph_edges.source_node_id')
                ->join('graph_nodes as t', 't.id', '=', 'graph_edges.target_node_id')
                ->where('graph_edges.graph_id', $document['id'])
                ->orderBy('graph_edges.id')
                ->get(['s.key as from', 't.key as to', 'graph_edges.relation'])
                ->map(fn ($e): string => $e->from."\0".$e->to."\0".$e->relation)
                ->flip()
                ->all();
            usort($document['edges'], fn (array $x, array $y): int => $byId[$x['from']."\0".$x['to']."\0".$x['relation']] <=> $byId[$y['from']."\0".$y['to']."\0".$y['relation']]);
            $reply->result->content[0]->text = json_encode($document, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE);
        }
        $response = isset($reply->result)
            ? normalize_mcp_result($reply->result, 'graph')
            : (object) ['error' => normalize_document($reply->error, 'root')];
        if (isset($response->content[0]->text)) {
            $response->content[0]->text = $p44_swapText($response->content[0]->text);
        }
        $p44_entries[] = [
            'name' => $name, 'tool' => $tool, 'as' => $as,
            'arguments' => $arguments === [] ? new stdClass : $arguments,
            'at' => Carbon::now()->utc()->format('Y-m-d\TH:i:s\Z'),
            'response' => $response,
            'effects' => ['counts' => $p44_counts()],
        ];
    }
};

// 1. The graphs the reads look at. ENG-1 gets three titles whose collation order (alpha, Ánimo, Beta)
//    is not their byte order; Beta has references in two contexts.
$p44_run([
    ['graphs_read_setup_alpha', 'graphs-attach', 'user_a', $p44_on($p44_payload(), 'issue', 'ENG-1')],
    ['graphs_read_setup_beta', 'graphs-attach', 'user_a', $p44_on($p44_payload([
        'title' => 'Beta',
        'summary' => 'Two contexts.',
        'references' => [
            $p44_reference(['id' => 'page', 'file' => 'resources/js/pages/Graphs.vue', 'context' => 'frontend', 'role' => 'page', 'class' => null, 'namespace' => null, 'class_type' => null, 'functions' => []]),
            $p44_reference(['id' => 'test', 'file' => 'tests/Feature/GraphsTest.php', 'context' => 'tests', 'role' => 'test', 'class' => null, 'namespace' => null, 'class_type' => null, 'functions' => []]),
            $p44_reference(),
        ],
        'resources' => [],
        'edges' => [['from' => 'test', 'to' => 'page', 'relation' => 'tests']],
    ]), 'issue', 'ENG-1'), ['at' => '12:01:00']],
    ['graphs_read_setup_animo', 'graphs-attach', 'user_a', $p44_on($p44_payload(['title' => 'Ánimo', 'stage' => 'implemented', 'resources' => [], 'edges' => []]), 'issue', 'ENG-1'), ['at' => '12:02:00']],
    // A project graph whose edges reach nodes of the graphs above by canonical key, and a function
    // reference with lines, side effects and throws in its meta.
    ['graphs_read_setup_zeta', 'graphs-attach', 'user_c', $p44_on($p44_payload([
        'title' => 'Zeta graph',
        'stage' => 'observed',
        'ref' => 'main',
        'references' => [$p44_reference([
            'id' => 'resolver', 'file' => 'app/Modules/Issues/Mcp/Tools/ResolvesIssueRefs.php', 'class' => 'ResolvesIssueRefs', 'class_type' => 'trait',
            'extends' => 'BaseResolver', 'implements' => ['Resolver'],
            'functions' => [$p44_function([
                'name' => 'resolveProjectMilestone', 'signature' => 'resolveProjectMilestone(?int $projectId, string $reference): array', 'visibility' => 'private',
                'lines' => [10, 42], 'side_effects' => ['db_read'], 'throws' => ['ModelNotFoundException'], 'change' => 'added',
            ])],
        ])],
        'resources' => [['id' => 'table', 'type' => 'table', 'name' => 'project_milestones', 'description' => 'Milestones of a project.', 'change' => 'read']],
        'edges' => [
            ['from' => 'open-aims:app/Modules/Issues/Mcp/Tools/IssuesUpdate.php#IssuesUpdate::handle', 'to' => 'resolver#resolveProjectMilestone', 'relation' => 'calls'],
            ['from' => 'resolver#resolveProjectMilestone', 'to' => 'table', 'relation' => 'reads'],
            ['from' => 'open-aims:app/Modules/Issues/Mcp/Tools/IssuesUpdate.php', 'to' => 'open-aims:resources/js/pages/Graphs.vue', 'relation' => 'renders', 'label' => 'page'],
        ],
    ]), 'project', 'zeta'), ['at' => '12:03:00']],
    ['graphs_read_setup_milestone', 'graphs-attach', 'user_a', $p44_on($p44_payload(['title' => 'Milestone graph', 'resources' => [], 'edges' => []]), 'milestone', 'Gamma', 'zeta'), ['at' => '12:04:00']],
    ['graphs_read_setup_b', 'graphs-attach', 'user_b', $p44_on($p44_payload(['title' => 'B graph', 'resources' => [], 'edges' => []]), 'issue', 'OPS-1')],
]);

// 2. graphs-list.
$p44_at('12:10:00');
$p44_run([
    ['graphs_list_issue_with_three_graphs', 'graphs-list', 'user_a', ['owner_type' => 'issue', 'owner' => 'ENG-1']],
    ['graphs_list_issue_lower_case_key', 'graphs-list', 'user_a', ['owner_type' => 'issue', 'owner' => ' eng-1 ']],
    ['graphs_list_issue_without_graphs', 'graphs-list', 'user_a', ['owner_type' => 'issue', 'owner' => 'ENG-2']],
    ['graphs_list_project_with_one_graph', 'graphs-list', 'user_a', ['owner_type' => 'project', 'owner' => 'zeta']],
    ['graphs_list_milestone_by_name', 'graphs-list', 'user_a', ['owner_type' => 'milestone', 'owner' => 'gamma', 'project_slug' => 'zeta']],
    ['graphs_list_milestone_by_id', 'graphs-list', 'user_a', ['owner_type' => 'milestone', 'owner' => '@milestone:zeta/Gamma']],
    ['graphs_list_milestone_name_without_project', 'graphs-list', 'user_a', ['owner_type' => 'milestone', 'owner' => 'Gamma']],
    ['graphs_list_issue_trashed', 'graphs-list', 'user_a', ['owner_type' => 'issue', 'owner' => 'ENG-4']],
    ['graphs_list_issue_of_another_workspace', 'graphs-list', 'user_a', ['owner_type' => 'issue', 'owner' => 'OPS-1']],
    ['graphs_list_project_of_another_workspace', 'graphs-list', 'user_a', ['owner_type' => 'project', 'owner' => 'rollout']],
    ['graphs_list_milestone_of_another_workspace', 'graphs-list', 'user_a', ['owner_type' => 'milestone', 'owner' => '@milestone:B:rollout/Alpha']],
    ['graphs_list_owner_type_invalid', 'graphs-list', 'user_a', ['owner_type' => 'cycle', 'owner' => 'ENG-1']],
    ['graphs_list_owner_missing', 'graphs-list', 'user_a', ['owner_type' => 'issue']],
    ['graphs_list_as_a_guest', 'graphs-list', 'user_d', ['owner_type' => 'issue', 'owner' => 'ENG-1']],
    ['graphs_list_in_workspace_b', 'graphs-list', 'user_b', ['owner_type' => 'issue', 'owner' => 'OPS-1']],
]);

// 3. graphs-get.
$p44_run([
    ['graphs_get_project_graph', 'graphs-get', 'user_a', ['id' => '@graph:Zeta graph']],
    ['graphs_get_issue_graph', 'graphs-get', 'user_a', ['id' => '@graph:Beta']],
    ['graphs_get_milestone_graph', 'graphs-get', 'user_a', ['id' => '@graph:Milestone graph']],
    ['graphs_get_as_a_guest', 'graphs-get', 'user_d', ['id' => '@graph:alpha']],
    ['graphs_get_of_another_workspace', 'graphs-get', 'user_a', ['id' => '@graph:B graph']],
    ['graphs_get_unknown_id', 'graphs-get', 'user_a', ['id' => 99999999]],
    ['graphs_get_id_zero', 'graphs-get', 'user_a', ['id' => 0]],
    ['graphs_get_id_negative', 'graphs-get', 'user_a', ['id' => -1]],
    ['graphs_get_id_not_a_number', 'graphs-get', 'user_a', ['id' => 'abc']],
    ['graphs_get_id_numeric_string', 'graphs-get', 'user_a', ['id' => '99999999']],
    ['graphs_get_id_past_php_int_max', 'graphs-get', 'user_a', ['id' => '9223372036854775808']],
    ['graphs_get_id_missing', 'graphs-get', 'user_a', []],
]);

// 4. graphs-delete: `confirm` must be exactly true (D74).
$p44_at('12:20:00');
$p44_run([
    ['graphs_delete_without_confirm', 'graphs-delete', 'user_a', ['id' => '@graph:alpha']],
    ['graphs_delete_confirm_false', 'graphs-delete', 'user_a', ['id' => '@graph:alpha', 'confirm' => false]],
    ['graphs_delete_confirm_null', 'graphs-delete', 'user_a', ['id' => '@graph:alpha', 'confirm' => null]],
    ['graphs_delete_confirm_one', 'graphs-delete', 'user_a', ['id' => '@graph:alpha', 'confirm' => 1]],
    ['graphs_delete_confirm_string_one', 'graphs-delete', 'user_a', ['id' => '@graph:alpha', 'confirm' => '1']],
    ['graphs_delete_confirm_string_true', 'graphs-delete', 'user_a', ['id' => '@graph:alpha', 'confirm' => 'true']],
    ['graphs_delete_of_another_workspace', 'graphs-delete', 'user_a', ['id' => '@graph:B graph', 'confirm' => true]],
    ['graphs_delete_unknown_id', 'graphs-delete', 'user_a', ['id' => 99999999, 'confirm' => true]],
    ['graphs_delete_id_zero', 'graphs-delete', 'user_a', ['id' => 0, 'confirm' => true]],
    ['graphs_delete_id_negative', 'graphs-delete', 'user_a', ['id' => -1, 'confirm' => true]],
    ['graphs_delete_id_not_a_number', 'graphs-delete', 'user_a', ['id' => 'abc', 'confirm' => true]],
    ['graphs_delete_id_past_php_int_max', 'graphs-delete', 'user_a', ['id' => '9223372036854775808', 'confirm' => true]],
    ['graphs_delete_confirm_true', 'graphs-delete', 'user_a', ['id' => '@graph:alpha', 'confirm' => true]],
    // Read back: the graph is gone, its nodes stay (the zeta graph's edges still name them).
    ['graphs_delete_again', 'graphs-delete', 'user_a', ['id' => '@graph:alpha', 'confirm' => true]],
    ['graphs_get_after_delete', 'graphs-get', 'user_a', ['id' => '@graph:alpha']],
    ['graphs_list_after_delete', 'graphs-list', 'user_a', ['owner_type' => 'issue', 'owner' => 'ENG-1']],
    ['graphs_get_project_graph_after_delete', 'graphs-get', 'user_a', ['id' => '@graph:Zeta graph']],
    ['graphs_delete_as_a_guest', 'graphs-delete', 'user_d', ['id' => '@graph:Beta', 'confirm' => true]],
    ['graphs_list_after_the_guests_delete', 'graphs-list', 'user_a', ['owner_type' => 'issue', 'owner' => 'ENG-1']],
    ['graphs_list_b_after_the_deletes', 'graphs-list', 'user_b', ['owner_type' => 'issue', 'owner' => 'OPS-1']],
]);

write_fixture($outDir, 'mcp-calls-graphs-read.json', $p44_entries);

DB::rollBack();
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow(Carbon::parse('2026-01-15 12:00:00', 'UTC'));
app()->forgetInstance('current.workspace');
