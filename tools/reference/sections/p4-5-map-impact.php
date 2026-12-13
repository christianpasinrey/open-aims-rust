<?php

declare(strict_types=1);

/*
 * Phase 4, Task 4.5: the MCP tools `graphs-map` and `graphs-impact`, as PHP answers them. Output:
 * mcp-calls-graphs-map.json, one entry per case with the JSON-RPC result, the frozen clock of the
 * call (`at`) and the row counts of the four graph tables per workspace (`effects.counts`).
 *
 * Included by dump-contract.php (see sections/README.md). Every case runs in order on one world:
 * the world of `p4-3-ingest.php` (`tests/support/graphs_world.rs::graphs_world`), plus a completed
 * milestone `zeta/Shipped` and an issue ENG-6 of project `platform` (milestone `Alpha`), built at
 * 10:05 (`tests/support/graphs_world.rs::map_world` rebuilds both; keep the three in step). The
 * graphs the cases read are written by the section's first cases (`graphs-attach`); ENG-2 is moved
 * to Done, ENG-6 trashed and project `zeta` completed by cases of other tools.
 *
 * Ids: milestones `@milestone:<project>/<name>` in arguments and `<milestone:..>` in answers, graphs
 * `@graph:<title>` in arguments and `<graph:<title>>` in error texts (as `p4-4-read.php`).
 *
 * Orders PHP leaves to the database (D83) are sorted here before the ids are normalised, the way
 * the port orders them: `referenced_by` by reference id; neighbours by distance then node id; edges
 * of `neighbors` and `subgraph` by source id, target id, relation; `subgraph` nodes by id; impact
 * seeds and signature changes by reference id; collisions by graph id, their shared nodes by
 * reference id. The data has one shortest path and one way to reach each affected node.
 */

use App\Modules\Issues\Models\Issue;
use App\Modules\Projects\Models\Project;
use App\Modules\Projects\Models\ProjectMilestone;
use App\Modules\Teams\Models\WorkflowState;
use App\Modules\Workspaces\Models\WorkspaceMember;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;

DB::beginTransaction();
$p45_savedTick = $tick;
$tick = 0;
Carbon::setTestNow(Carbon::parse('2026-01-15 09:00:00', 'UTC'));

// --- The world of p4-3-ingest.php, built the same way. ---
$p45_a = $seedWorkspace('Ada Example', 'p43-ada@example.test', 'Alpha Lab', 'p43-alpha-lab', 'Engineering', 'ENG', 'backend', 'Platform', 'platform', [
    'Set up CI pipeline', 'Write onboarding guide', 'Fix login redirect',
]);
$p45_b = $seedWorkspace('Ben Example', 'p43-ben@example.test', 'Beta Works', 'p43-beta-works', 'Operations', 'OPS', 'infra', 'Rollout', 'rollout', [
    'Provision staging cluster', 'Document runbooks', 'Rotate API credentials',
]);
app()->forgetInstance('current.workspace');
$tick = $p45_savedTick;

$p45_at = static function (string $time): void {
    Carbon::setTestNow(Carbon::parse("2026-01-15 {$time}", 'UTC'));
};
$p45_workspace = $p45_a['workspace'];
$p45_team = $p45_a['team'];
$p45_user = static function (string $name, string $email, string $role) use ($p45_workspace): App\Models\User {
    $user = new App\Models\User(['name' => $name, 'email' => $email, 'password' => 'password']);
    $user->forceFill(['email_verified_at' => Carbon::now()])->save();
    WorkspaceMember::create(['workspace_id' => $p45_workspace->id, 'user_id' => $user->id, 'role' => $role, 'joined_at' => Carbon::now()]);

    return $user;
};

$p45_at('10:00:00');
$p45_cleo = $p45_user('Cleo Example', 'p43-cleo@example.test', 'member');
$p45_at('10:01:00');
$p45_dan = $p45_user('Dan Example', 'p43-dan@example.test', 'guest');

$p45_at('10:02:00');
$p45_zeta = Project::create([
    'workspace_id' => $p45_workspace->id, 'name' => 'Zeta', 'slug' => 'zeta', 'creator_user_id' => $p45_a['user']->id, 'color' => '#a855f7',
]);
foreach (['Beta', 'beta', 'Gamma'] as $p45_i => $p45_name) {
    ProjectMilestone::create(['project_id' => $p45_zeta->id, 'name' => $p45_name, 'sort_order' => $p45_i]);
}
$p45_at('10:03:00');
$p45_old = Project::create([
    'workspace_id' => $p45_workspace->id, 'name' => 'Old', 'slug' => 'old', 'creator_user_id' => $p45_a['user']->id, 'color' => '#a855f7',
]);
ProjectMilestone::create(['project_id' => $p45_old->id, 'name' => 'Ancient', 'sort_order' => 0]);
$p45_old->delete();

$p45_at('10:04:00');
$p45_todo = WorkflowState::query()->withoutGlobalScopes()->where('team_id', $p45_team->id)->where('name', 'Todo')->firstOrFail();
Issue::create([
    'workspace_id' => $p45_workspace->id, 'team_id' => $p45_team->id, 'number' => 4, 'title' => 'Trashed issue',
    'workflow_state_id' => $p45_todo->id, 'creator_user_id' => $p45_a['user']->id,
])->delete();
Issue::create([
    'workspace_id' => $p45_workspace->id, 'team_id' => $p45_team->id, 'number' => 5, 'title' => 'Archived issue',
    'workflow_state_id' => $p45_todo->id, 'creator_user_id' => $p45_a['user']->id, 'archived_at' => Carbon::now(),
]);
$p45_team->update(['issue_counter' => 5]);

// --- This section's additions: a completed milestone and an issue of project `platform`. ---
$p45_at('10:05:00');
ProjectMilestone::create(['project_id' => $p45_zeta->id, 'name' => 'Shipped', 'sort_order' => 3, 'completed_at' => Carbon::now()]);
$p45_platform = Project::query()->withoutGlobalScopes()->where('workspace_id', $p45_workspace->id)->where('slug', 'platform')->firstOrFail();
$p45_alpha = ProjectMilestone::query()->where('project_id', $p45_platform->id)->where('name', 'Alpha')->firstOrFail();
Issue::create([
    'workspace_id' => $p45_workspace->id, 'team_id' => $p45_team->id, 'number' => 6, 'title' => 'Platform extra',
    'workflow_state_id' => $p45_todo->id, 'creator_user_id' => $p45_a['user']->id,
    'project_id' => $p45_platform->id, 'project_milestone_id' => $p45_alpha->id,
]);
$p45_team->update(['issue_counter' => 6]);

app()->forgetInstance('current.workspace');
$p45_at('12:00:00');

$p45_users = ['user_a' => $p45_a['user'], 'user_b' => $p45_b['user'], 'user_c' => $p45_cleo, 'user_d' => $p45_dan];
$p45_workspaces = ['A' => $p45_a['workspace']->id, 'B' => $p45_b['workspace']->id];

// --- Placeholders. ---
$p45_milestones = []; // label => id
foreach (DB::table('project_milestones')->join('projects', 'projects.id', '=', 'project_milestones.project_id')
    ->whereIn('projects.workspace_id', array_values($p45_workspaces))
    ->orderBy('project_milestones.id')
    ->get(['project_milestones.id', 'project_milestones.name', 'projects.slug', 'projects.workspace_id']) as $p45_row) {
    $p45_label = ($p45_row->workspace_id === $p45_workspaces['B'] ? 'B:' : '').$p45_row->slug.'/'.$p45_row->name;
    $p45_milestones[$p45_label] = (int) $p45_row->id;
}
$p45_graphs = []; // title => id, as the attach answered it
$p45_resolve = static function (mixed $value) use (&$p45_resolve, $p45_milestones, &$p45_graphs): mixed {
    if (is_array($value)) {
        return array_map($p45_resolve, $value);
    }
    if (is_string($value) && preg_match('/^@milestone(0?):(.+)$/', $value, $m) === 1) {
        return $m[1].$p45_milestones[$m[2]];
    }
    if (is_string($value) && preg_match('/^@graph:(.+)$/', $value, $m) === 1) {
        return $p45_graphs[$m[1]];
    }

    return $value;
};
$p45_swapText = static function (string $text) use ($p45_milestones, &$p45_graphs): string {
    foreach ($p45_milestones as $label => $id) {
        $text = str_replace(
            ['"identifier":"'.$id.'"', '/milestones/'.$id.'"', 'Milestone '.$id.' not found'],
            ['"identifier":"<milestone:'.$label.'>"', '/milestones/<milestone:'.$label.'>"', 'Milestone <milestone:'.$label.'> not found'],
            $text,
        );
    }
    foreach ($p45_graphs as $title => $id) {
        $text = str_replace('Graph '.$id.' not found', 'Graph <graph:'.$title.'> not found', $text);
    }

    return $text;
};
$p45_counts = static function () use ($p45_workspaces): array {
    $counts = [];
    foreach ($p45_workspaces as $label => $workspaceId) {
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

// --- Sorting what PHP leaves to the database (see the header), on raw ids. ---
// A node's id by its key, in the workspace of the caller (`$p45_sortIn`, set per case).
$p45_sortIn = 0;
$p45_nodeId = static function (?string $key) use (&$p45_sortIn): int {
    $id = $key === null ? null : DB::table('graph_nodes')->where('workspace_id', $p45_sortIn)->where('key_hash', hash('sha256', $key))->value('id');

    return $id === null ? PHP_INT_MAX : (int) $id;
};
$p45_referenceId = static fn (int $graphId, int $nodeId): int => (int) DB::table('graph_references')
    ->where('graph_id', $graphId)->where('graph_node_id', $nodeId)->value('id');
// Node ids are not comparable with the port's (its ingest inserts the new nodes of one attach level
// by level, PHP in payload order), so collections the port orders by node id are sorted here by key
// (`strcmp`), and the replay sorts the port's the same way (`graphs_world::by_keys`): neighbours by
// distance then key, edges by from, to, relation, subgraph nodes by key, and the equal counts of
// `hotspots` (PHP's order: count, then node id) by key. Reference and graph ids agree.
$p45_byEdge = static fn (array $x, array $y): int => [$x['from'], $x['to'], $x['relation']] <=> [$y['from'], $y['to'], $y['relation']];
$p45_sort = static function (string $tool, array $arguments, array $document) use ($p45_nodeId, $p45_referenceId, $p45_byEdge): array {
    if ($tool === 'graphs-map' && isset($document['referenced_by'])) {
        $node = $p45_nodeId($document['node']['key']);
        usort($document['referenced_by'], static fn (array $x, array $y): int => $p45_referenceId((int) $x['graph_id'], $node) <=> $p45_referenceId((int) $y['graph_id'], $node));
    }
    if ($tool === 'graphs-map' && isset($document['neighbors'])) {
        usort($document['neighbors'], static fn (array $x, array $y): int => [$x['distance'], $x['key']] <=> [$y['distance'], $y['key']]);
        usort($document['edges'], $p45_byEdge);
    }
    if ($tool === 'graphs-map' && isset($document['stats'])) {
        usort($document['nodes'], static fn (array $x, array $y): int => strcmp($x['key'], $y['key']));
        usort($document['edges'], $p45_byEdge);
    }
    if ($tool === 'graphs-map' && isset($document['hotspots'])) {
        usort($document['hotspots'], static fn (array $x, array $y): int => [$y['graphs'], $x['key']] <=> [$x['graphs'], $y['key']]);
    }
    if ($tool === 'graphs-impact' && isset($document['seeds'])) {
        $graph = (int) $document['graph']['id'];
        usort($document['seeds'], static fn (array $x, array $y): int => $p45_referenceId($graph, (int) $x['id']) <=> $p45_referenceId($graph, (int) $y['id']));
        usort($document['signature_changes'], static fn (array $x, array $y): int => $p45_referenceId($graph, $p45_nodeId($x['key'])) <=> $p45_referenceId($graph, $p45_nodeId($y['key'])));
        $seedOf = [];
        foreach ($document['seeds'] as $seed) {
            $seedOf[$seed['label']] = (int) $seed['id'];
        }
        usort($document['collisions'], static fn (array $x, array $y): int => $x['graph_id'] <=> $y['graph_id']);
        foreach ($document['collisions'] as &$collision) {
            $other = (int) $collision['graph_id'];
            usort($collision['shared'], static fn (array $x, array $y): int => $p45_referenceId($other, $seedOf[$x['label']]) <=> $p45_referenceId($other, $seedOf[$y['label']]));
        }
        unset($collision);
    }

    return $document;
};

// --- Payloads. ---
$p45_newSignature = 'charge(Money $amount): Charge';
$p45_reference = static fn (string $id, string $file, string $context, string $role, ?string $class, ?string $namespace, array $functions, string $change = 'modified'): array => array_filter([
    'id' => $id, 'file' => $file, 'context' => $context, 'role' => $role, 'change' => $change,
    'namespace' => $namespace, 'class' => $class, 'class_type' => $class !== null ? 'class' : null,
    'description' => "About {$id}", 'purpose' => "Why {$id}", 'summary' => "Work on {$id}",
    'functions' => array_map(static fn (array $function): array => $function + ['visibility' => 'public', 'summary' => 'Runs '.$function['name']], $functions),
], static fn ($value): bool => $value !== null);
$p45_billing = static fn (string $change = 'read', string $signature = 'charge(int $amount): void'): array => $p45_reference('svc', 'app/Billing/Billing.php', 'backend', 'service', 'Billing', 'App\\Billing', [['name' => 'charge', 'signature' => $signature]], $change);
$p45_graph = static fn (string $title, string $stage, array $references, array $edges = [], array $resources = []): array => [
    'title' => $title, 'summary' => 'Summary of '.$title, 'stage' => $stage, 'repo' => 'open-aims', 'ref' => 'main',
    'references' => $references, 'resources' => $resources, 'edges' => $edges,
];
$p45_on = static fn (array $payload, string $type, string $owner, ?string $project = null): array => ['owner_type' => $type, 'owner' => $owner]
    + ($project === null ? [] : ['project_slug' => $project]) + $payload;
$p45_total = ['id' => 'total', 'type' => 'column', 'name' => 'invoices.total', 'description' => 'Invoice total.', 'change' => 'read'];
$p45_charge = 'open-aims:app/Billing/Billing.php#Billing::charge';
$p45_build = 'open-aims:app/Reports/Report.php#Report::build';
$p45_submit = 'open-aims:resources/js/pages/Checkout.vue#submit';
$p45_create = 'open-aims:app/Billing/Invoices.php#Invoices::create';

// --- Running cases. ---
$p45_entries = [];
$p45_run = static function (array $cases) use (&$p45_entries, &$p45_graphs, &$p45_sortIn, $kernel, $p45_users, $p45_workspaces, $p45_resolve, $p45_swapText, $p45_counts, $p45_sort): void {
    foreach ($cases as $case) {
        [$name, $tool, $as, $arguments] = $case;
        $p45_sortIn = $as === 'user_b' ? $p45_workspaces['B'] : $p45_workspaces['A'];
        $options = $case[4] ?? [];
        if (isset($options['at'])) {
            Carbon::setTestNow(Carbon::parse("2026-01-15 {$options['at']}", 'UTC'));
        }
        $reply = mcp($kernel, $p45_users[$as], 'tools/call', ['name' => $tool, 'arguments' => (object) $p45_resolve($arguments)], 100 + count($p45_entries));
        if ($tool === 'graphs-attach' && isset($reply->result) && empty($reply->result->isError)) {
            $p45_graphs[$arguments['title']] = (int) json_decode((string) $reply->result->content[0]->text, true)['id'];
        }
        if (in_array($tool, ['graphs-map', 'graphs-impact'], true) && isset($reply->result) && empty($reply->result->isError)) {
            $document = json_decode((string) $reply->result->content[0]->text, true);
            $reply->result->content[0]->text = json_encode($p45_sort($tool, $arguments, $document), JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE);
        }
        $response = isset($reply->result)
            ? normalize_mcp_result($reply->result, 'graph')
            : (object) ['error' => normalize_document($reply->error, 'root')];
        if (isset($response->content[0]->text)) {
            $response->content[0]->text = $p45_swapText($response->content[0]->text);
        }
        $p45_entries[] = [
            'name' => $name, 'tool' => $tool, 'as' => $as,
            'arguments' => $arguments === [] ? new stdClass : $arguments,
            'at' => Carbon::now()->utc()->format('Y-m-d\TH:i:s\Z'),
            'response' => $response,
            'effects' => ['counts' => $p45_counts()],
        ];
    }
};

// 1. The graphs. Checkout (ENG-1, In Progress, platform/Alpha): page submit calls Billing::charge,
//    BillingTest tests Billing, charge writes invoices.total. Invoices (ENG-2): Invoices::create calls
//    charge. Reporting (project platform): Report::build reads invoices.total. Dashboard (milestone
//    Alpha): show calls Report::build. Capture (ENG-3, planned): charge modified with a new signature.
//    Five more graphs read charge from owners whose work is archived (ENG-5), completed (zeta, after
//    its update below; Shipped) or open (Gamma). Trashed work (ENG-6, trashed below) is isolated. Many
//    (ENG-3): twelve classes of one namespace. B's graph uses the same keys in B.
$p45_many = [];
for ($p45_i = 1; $p45_i <= 12; $p45_i++) {
    $p45_n = sprintf('%02d', $p45_i);
    $p45_many[] = $p45_reference("c{$p45_n}", "app/Many/C{$p45_n}.php", 'backend', 'service', "C{$p45_n}", 'App\\Many', [], 'read');
}
$p45_at('12:01:00');
$p45_run([
    ['graphs_map_setup_checkout', 'graphs-attach', 'user_a', $p45_on($p45_graph('Checkout', 'implemented', [
        $p45_billing('modified'),
        $p45_reference('page', 'resources/js/pages/Checkout.vue', 'frontend', 'page', null, null, [['name' => 'submit', 'signature' => 'submit(): void']]),
        $p45_reference('test', 'tests/Feature/BillingTest.php', 'tests', 'test', 'BillingTest', 'Tests\\Feature', []),
    ], [
        ['from' => 'page#submit', 'to' => 'svc#charge', 'relation' => 'calls'],
        ['from' => 'test', 'to' => 'svc', 'relation' => 'tests'],
        ['from' => 'svc#charge', 'to' => 'total', 'relation' => 'writes', 'label' => 'stores'],
    ], [$p45_total]), 'issue', 'ENG-1')],
    ['graphs_map_setup_invoices', 'graphs-attach', 'user_a', $p45_on($p45_graph('Invoices', 'implemented', [
        $p45_billing(),
        $p45_reference('inv', 'app/Billing/Invoices.php', 'backend', 'service', 'Invoices', 'App\\Billing', [['name' => 'create', 'signature' => 'create(): Invoice']]),
    ], [['from' => 'inv#create', 'to' => 'svc#charge', 'relation' => 'calls']]), 'issue', 'ENG-2'), ['at' => '12:02:00']],
    ['graphs_map_setup_reporting', 'graphs-attach', 'user_c', $p45_on($p45_graph('Reporting', 'observed', [
        $p45_reference('report', 'app/Reports/Report.php', 'backend', 'service', 'Report', 'App\\Reports', [['name' => 'build', 'signature' => 'build(): array']], 'read'),
    ], [['from' => 'report#build', 'to' => 'total', 'relation' => 'reads']], [$p45_total]), 'project', 'platform'), ['at' => '12:03:00']],
    ['graphs_map_setup_dashboard', 'graphs-attach', 'user_a', $p45_on($p45_graph('Dashboard', 'implemented', [
        $p45_reference('dash', 'resources/js/pages/Dashboard.vue', 'frontend', 'page', null, null, [['name' => 'show', 'signature' => 'show(): void']], 'added'),
    ], [['from' => 'dash#show', 'to' => $p45_build, 'relation' => 'calls']]), 'milestone', '@milestone:platform/Alpha'), ['at' => '12:04:00']],
    ['graphs_map_setup_archived', 'graphs-attach', 'user_a', $p45_on($p45_graph('Archived work', 'implemented', [$p45_billing()]), 'issue', 'ENG-5'), ['at' => '12:05:00']],
    ['graphs_map_setup_zeta', 'graphs-attach', 'user_a', $p45_on($p45_graph('Zeta work', 'implemented', [$p45_billing()]), 'project', 'zeta'), ['at' => '12:06:00']],
    ['graphs_map_setup_shipped', 'graphs-attach', 'user_a', $p45_on($p45_graph('Shipped work', 'implemented', [$p45_billing()]), 'milestone', '@milestone:zeta/Shipped'), ['at' => '12:07:00']],
    ['graphs_map_setup_gamma', 'graphs-attach', 'user_a', $p45_on($p45_graph('Gamma work', 'planned', [$p45_billing()]), 'milestone', 'Gamma', 'zeta'), ['at' => '12:08:00']],
    ['graphs_map_setup_trashed_work', 'graphs-attach', 'user_a', $p45_on($p45_graph('Trashed work', 'implemented', [
        $p45_reference('old', 'app/Legacy/Old.php', 'backend', 'service', 'Old', 'App\\Legacy', [['name' => 'run', 'signature' => 'run(): void']], 'removed'),
    ], [['from' => 'old#run', 'to' => 'old', 'relation' => 'uses']]), 'issue', 'ENG-6'), ['at' => '12:09:00']],
    ['graphs_map_setup_many', 'graphs-attach', 'user_a', $p45_on($p45_graph('Many', 'observed', $p45_many), 'issue', 'ENG-3'), ['at' => '12:10:00']],
    ['graphs_map_setup_capture', 'graphs-attach', 'user_a', $p45_on($p45_graph('Capture', 'planned', [$p45_billing('modified', $p45_newSignature)]), 'issue', 'ENG-3'), ['at' => '12:11:00']],
    ['graphs_map_setup_read_only', 'graphs-attach', 'user_a', $p45_on($p45_graph('Read only', 'observed', [$p45_billing()]), 'issue', 'ENG-1'), ['at' => '12:12:00']],
    ['graphs_map_setup_b', 'graphs-attach', 'user_b', $p45_on($p45_graph('B work', 'implemented', [
        $p45_billing('modified'),
        $p45_reference('vault', 'app/Secret/Vault.php', 'backend', 'service', 'Vault', 'App\\Secret', [['name' => 'open', 'signature' => 'open(): void']]),
    ], [['from' => 'vault#open', 'to' => 'svc#charge', 'relation' => 'calls']]), 'issue', 'OPS-1'), ['at' => '12:13:00']],
    ['graphs_map_setup_eng2_done', 'issues-transition', 'user_a', ['identifier' => 'ENG-2', 'to' => 'Done'], ['at' => '12:14:00']],
    ['graphs_map_setup_zeta_completed', 'projects-update', 'user_a', ['slug' => 'zeta', 'state' => 'completed', 'skip_plan' => true]],
    ['graphs_map_setup_trash_eng6', 'issues-delete', 'user_a', ['identifier' => 'ENG-6', 'confirm' => true]],
]);

// 2. mode=node.
$p45_at('12:20:00');
$p45_run([
    ['graphs_map_node_by_file', 'graphs-map', 'user_a', ['mode' => 'node', 'file' => 'app/Billing/Billing.php']],
    ['graphs_map_node_by_class', 'graphs-map', 'user_a', ['mode' => 'node', 'class' => 'Billing']],
    ['graphs_map_node_by_class_other_case', 'graphs-map', 'user_a', ['mode' => 'node', 'class' => 'billing']],
    ['graphs_map_node_by_namespace', 'graphs-map', 'user_a', ['mode' => 'node', 'namespace' => 'App\\Billing']],
    ['graphs_map_node_by_file_and_class', 'graphs-map', 'user_a', ['mode' => 'node', 'file' => 'app/Billing/Billing.php', 'class' => 'Billing']],
    ['graphs_map_node_by_function', 'graphs-map', 'user_a', ['mode' => 'node', 'function' => 'charge']],
    ['graphs_map_node_by_function_and_file', 'graphs-map', 'user_a', ['mode' => 'node', 'function' => 'submit', 'file' => 'resources/js/pages/Checkout.vue']],
    ['graphs_map_node_by_key', 'graphs-map', 'user_a', ['mode' => 'node', 'key' => $p45_charge]],
    ['graphs_map_node_resource_by_key', 'graphs-map', 'user_a', ['mode' => 'node', 'key' => 'open-aims:resource:column:invoices.total']],
    ['graphs_map_node_key_wins_over_file', 'graphs-map', 'user_a', ['mode' => 'node', 'key' => $p45_submit, 'file' => 'app/Billing/Billing.php']],
    ['graphs_map_node_of_a_trashed_owner', 'graphs-map', 'user_a', ['mode' => 'node', 'key' => 'open-aims:app/Legacy/Old.php#Old']],
    ['graphs_map_node_many_matches', 'graphs-map', 'user_a', ['mode' => 'node', 'namespace' => 'App\\Many']],
    ['graphs_map_node_without_criteria', 'graphs-map', 'user_a', ['mode' => 'node']],
    ['graphs_map_node_key_zero', 'graphs-map', 'user_a', ['mode' => 'node', 'key' => '0']],
    ['graphs_map_node_empty_criteria', 'graphs-map', 'user_a', ['mode' => 'node', 'key' => '', 'file' => '']],
    ['graphs_map_node_null_criteria', 'graphs-map', 'user_a', ['mode' => 'node', 'key' => null, 'class' => null]],
    ['graphs_map_node_class_zero_with_file', 'graphs-map', 'user_a', ['mode' => 'node', 'file' => 'app/Billing/Billing.php', 'class' => '0']],
    ['graphs_map_node_not_found_non_ascii', 'graphs-map', 'user_a', ['mode' => 'node', 'file' => 'app/Ánimo/Café "x".php', 'namespace' => 'App\\Ánimo', 'function' => 'süß']],
    ['graphs_map_node_missing_key', 'graphs-map', 'user_a', ['mode' => 'node', 'key' => 'open-aims:app/Nope.php']],
    ['graphs_map_node_key_only_in_b', 'graphs-map', 'user_a', ['mode' => 'node', 'key' => 'open-aims:app/Secret/Vault.php#Vault']],
    ['graphs_map_node_file_only_in_b', 'graphs-map', 'user_a', ['mode' => 'node', 'file' => 'app/Secret/Vault.php']],
    ['graphs_map_node_as_a_guest', 'graphs-map', 'user_d', ['mode' => 'node', 'key' => $p45_build]],
    ['graphs_map_node_in_b', 'graphs-map', 'user_b', ['mode' => 'node', 'file' => 'app/Billing/Billing.php']],
]);

// 3. neighbors and path.
$p45_run([
    ['graphs_map_neighbors_default_depth', 'graphs-map', 'user_a', ['mode' => 'neighbors', 'key' => $p45_submit]],
    ['graphs_map_neighbors_depth_2', 'graphs-map', 'user_a', ['mode' => 'neighbors', 'key' => $p45_submit, 'depth' => 2]],
    ['graphs_map_neighbors_depth_3', 'graphs-map', 'user_a', ['mode' => 'neighbors', 'key' => $p45_submit, 'depth' => 3]],
    ['graphs_map_neighbors_depth_string', 'graphs-map', 'user_a', ['mode' => 'neighbors', 'key' => $p45_charge, 'depth' => '2']],
    ['graphs_map_neighbors_context', 'graphs-map', 'user_a', ['mode' => 'neighbors', 'key' => $p45_charge, 'depth' => 3, 'context' => 'frontend']],
    ['graphs_map_neighbors_by_file', 'graphs-map', 'user_a', ['mode' => 'neighbors', 'file' => 'app/Reports/Report.php']],
    ['graphs_map_neighbors_isolated', 'graphs-map', 'user_a', ['mode' => 'neighbors', 'key' => 'open-aims:app/Many/C01.php#C01']],
    ['graphs_map_neighbors_several_matches', 'graphs-map', 'user_a', ['mode' => 'neighbors', 'namespace' => 'App\\Many']],
    ['graphs_map_neighbors_not_found', 'graphs-map', 'user_a', ['mode' => 'neighbors', 'key' => 'open-aims:app/Nope.php']],
    ['graphs_map_neighbors_depth_4', 'graphs-map', 'user_a', ['mode' => 'neighbors', 'key' => $p45_submit, 'depth' => 4]],
    ['graphs_map_path_two_steps', 'graphs-map', 'user_a', ['mode' => 'path', 'key' => $p45_submit, 'to' => $p45_create]],
    ['graphs_map_path_through_data', 'graphs-map', 'user_a', ['mode' => 'path', 'key' => $p45_submit, 'to' => $p45_build]],
    ['graphs_map_path_same_node', 'graphs-map', 'user_a', ['mode' => 'path', 'key' => $p45_submit, 'to' => $p45_submit]],
    ['graphs_map_path_no_path', 'graphs-map', 'user_a', ['mode' => 'path', 'key' => $p45_submit, 'to' => 'open-aims:app/Legacy/Old.php#Old::run']],
    ['graphs_map_path_without_to', 'graphs-map', 'user_a', ['mode' => 'path', 'key' => $p45_submit]],
    ['graphs_map_path_to_zero', 'graphs-map', 'user_a', ['mode' => 'path', 'key' => $p45_submit, 'to' => '0']],
    ['graphs_map_path_to_empty', 'graphs-map', 'user_a', ['mode' => 'path', 'key' => $p45_submit, 'to' => '']],
    ['graphs_map_path_to_missing', 'graphs-map', 'user_a', ['mode' => 'path', 'key' => $p45_submit, 'to' => 'open-aims:app/Nope.php']],
    ['graphs_map_path_to_only_in_b', 'graphs-map', 'user_a', ['mode' => 'path', 'key' => $p45_submit, 'to' => 'open-aims:app/Secret/Vault.php#Vault::open']],
    ['graphs_map_path_from_missing', 'graphs-map', 'user_a', ['mode' => 'path', 'key' => 'open-aims:app/Nope.php', 'to' => $p45_submit]],
    ['graphs_map_path_from_several', 'graphs-map', 'user_a', ['mode' => 'path', 'namespace' => 'App\\Many', 'to' => $p45_submit]],
]);

// 4. hotspots.
$p45_run([
    // The default limit (20) in B, whose 6 nodes it does not cut: in A it would cut a run of equal
    // counts, whose order is the order of node ids (see the sorting note above).
    ['graphs_map_hotspots_default_in_b', 'graphs-map', 'user_b', ['mode' => 'hotspots']],
    ['graphs_map_hotspots_limit_1', 'graphs-map', 'user_a', ['mode' => 'hotspots', 'limit' => 1]],
    ['graphs_map_hotspots_limit_100', 'graphs-map', 'user_a', ['mode' => 'hotspots', 'limit' => 100]],
    ['graphs_map_hotspots_context', 'graphs-map', 'user_a', ['mode' => 'hotspots', 'context' => 'frontend']],
    ['graphs_map_hotspots_kind', 'graphs-map', 'user_a', ['mode' => 'hotspots', 'kind' => 'resource']],
    ['graphs_map_hotspots_context_and_kind', 'graphs-map', 'user_a', ['mode' => 'hotspots', 'context' => 'backend', 'kind' => 'function', 'limit' => 3]],
    ['graphs_map_hotspots_limit_0', 'graphs-map', 'user_a', ['mode' => 'hotspots', 'limit' => 0]],
    ['graphs_map_hotspots_limit_101', 'graphs-map', 'user_a', ['mode' => 'hotspots', 'limit' => 101]],
    ['graphs_map_hotspots_kind_invalid', 'graphs-map', 'user_a', ['mode' => 'hotspots', 'kind' => 'table']],
    ['graphs_map_hotspots_context_invalid', 'graphs-map', 'user_a', ['mode' => 'hotspots', 'context' => 'nope']],
]);

// 5. subgraph (GraphScope).
$p45_run([
    ['graphs_map_subgraph_project', 'graphs-map', 'user_a', ['mode' => 'subgraph', 'project_slug' => 'platform']],
    ['graphs_map_subgraph_milestone', 'graphs-map', 'user_a', ['mode' => 'subgraph', 'milestone' => '@milestone:platform/Alpha']],
    ['graphs_map_subgraph_both', 'graphs-map', 'user_a', ['mode' => 'subgraph', 'project_slug' => 'platform', 'milestone' => '@milestone:platform/Alpha']],
    ['graphs_map_subgraph_both_disjoint', 'graphs-map', 'user_a', ['mode' => 'subgraph', 'project_slug' => 'zeta', 'milestone' => '@milestone:platform/Alpha']],
    ['graphs_map_subgraph_context', 'graphs-map', 'user_a', ['mode' => 'subgraph', 'project_slug' => 'platform', 'context' => 'frontend']],
    ['graphs_map_subgraph_completed_project', 'graphs-map', 'user_a', ['mode' => 'subgraph', 'project_slug' => 'zeta']],
    ['graphs_map_subgraph_milestone_of_a_trashed_project', 'graphs-map', 'user_a', ['mode' => 'subgraph', 'milestone' => '@milestone:old/Ancient']],
    ['graphs_map_subgraph_trashed_project', 'graphs-map', 'user_a', ['mode' => 'subgraph', 'project_slug' => 'old']],
    ['graphs_map_subgraph_unknown_project', 'graphs-map', 'user_a', ['mode' => 'subgraph', 'project_slug' => 'nope']],
    ['graphs_map_subgraph_project_of_b', 'graphs-map', 'user_a', ['mode' => 'subgraph', 'project_slug' => 'rollout']],
    ['graphs_map_subgraph_milestone_of_b', 'graphs-map', 'user_a', ['mode' => 'subgraph', 'milestone' => '@milestone:B:rollout/Alpha']],
    ['graphs_map_subgraph_unknown_milestone', 'graphs-map', 'user_a', ['mode' => 'subgraph', 'milestone' => 99999999]],
    ['graphs_map_subgraph_without_scope', 'graphs-map', 'user_a', ['mode' => 'subgraph']],
    ['graphs_map_subgraph_project_zero', 'graphs-map', 'user_a', ['mode' => 'subgraph', 'project_slug' => '0']],
    ['graphs_map_subgraph_milestone_zero', 'graphs-map', 'user_a', ['mode' => 'subgraph', 'milestone' => 0]],
    ['graphs_map_subgraph_in_b', 'graphs-map', 'user_b', ['mode' => 'subgraph', 'project_slug' => 'rollout']],
]);

// 6. Validation of the mode.
$p45_run([
    ['graphs_map_mode_missing', 'graphs-map', 'user_a', []],
    ['graphs_map_mode_invalid', 'graphs-map', 'user_a', ['mode' => 'everything']],
    ['graphs_map_validation_errors', 'graphs-map', 'user_a', ['mode' => 'node', 'depth' => 0, 'limit' => 'x', 'kind' => 'table', 'milestone' => -1]],
]);

// 7. graphs-impact.
$p45_run([
    ['graphs_impact_depth_1', 'graphs-impact', 'user_a', ['graph_id' => '@graph:Capture', 'depth' => 1]],
    ['graphs_impact_depth_2', 'graphs-impact', 'user_a', ['graph_id' => '@graph:Capture', 'depth' => 2]],
    ['graphs_impact_depth_3', 'graphs-impact', 'user_a', ['graph_id' => '@graph:Capture', 'depth' => 3]],
    ['graphs_impact_default_depth', 'graphs-impact', 'user_a', ['graph_id' => '@graph:Capture']],
    ['graphs_impact_of_checkout', 'graphs-impact', 'user_a', ['graph_id' => '@graph:Checkout', 'depth' => 3]],
    ['graphs_impact_read_only', 'graphs-impact', 'user_a', ['graph_id' => '@graph:Read only']],
    ['graphs_impact_of_a_trashed_owner', 'graphs-impact', 'user_a', ['graph_id' => '@graph:Trashed work']],
    ['graphs_impact_as_a_guest', 'graphs-impact', 'user_d', ['graph_id' => '@graph:Capture', 'depth' => 1]],
    ['graphs_impact_in_b', 'graphs-impact', 'user_b', ['graph_id' => '@graph:B work']],
    ['graphs_impact_graph_of_b', 'graphs-impact', 'user_a', ['graph_id' => '@graph:B work']],
    ['graphs_impact_unknown_graph', 'graphs-impact', 'user_a', ['graph_id' => 99999999]],
    ['graphs_impact_graph_id_zero', 'graphs-impact', 'user_a', ['graph_id' => 0]],
    ['graphs_impact_graph_id_string', 'graphs-impact', 'user_a', ['graph_id' => 'abc']],
    ['graphs_impact_graph_id_missing', 'graphs-impact', 'user_a', []],
    ['graphs_impact_depth_4', 'graphs-impact', 'user_a', ['graph_id' => '@graph:Capture', 'depth' => 4]],
]);

// 8. A graph whose milestone's project is trashed after the attach (Phase 4 final review, parity
//    I1). PHP's own project trash (`ProjectWriteController::destroy`) trashes the project's
//    milestones with it; a project trashed alone with its milestones live is a state older rows can
//    hold, and it is what `GraphOwnerDescriber` then reads: the milestone is found (its own
//    `SoftDeletes` only), its project's slug is `""`, and an open milestone is open work. The project
//    `zeta` is trashed here by a row update, no event (the replay does the same before the next case).
$p45_run([
    ['graphs_map_setup_beta_work', 'graphs-attach', 'user_a', $p45_on($p45_graph('Beta work', 'planned', [$p45_billing()]), 'milestone', '@milestone:zeta/Beta'), ['at' => '12:30:00']],
]);
DB::table('projects')->where('id', $p45_zeta->id)->update(['deleted_at' => Carbon::now()]);
$p45_run([
    ['graphs_impact_milestone_of_a_trashed_project', 'graphs-impact', 'user_a', ['graph_id' => '@graph:Capture', 'depth' => 1], ['at' => '12:31:00']],
    ['graphs_get_milestone_of_a_trashed_project', 'graphs-get', 'user_a', ['id' => '@graph:Beta work']],
    ['graphs_map_node_milestone_of_a_trashed_project', 'graphs-map', 'user_a', ['mode' => 'node', 'key' => $p45_charge]],
]);

write_fixture($outDir, 'mcp-calls-graphs-map.json', $p45_entries);

DB::rollBack();
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow(Carbon::parse('2026-01-15 12:00:00', 'UTC'));
app()->forgetInstance('current.workspace');
