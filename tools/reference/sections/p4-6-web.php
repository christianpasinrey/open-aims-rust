<?php

declare(strict_types=1);

/*
 * Phase 4, Task 4.6: the graph web routes (`GET /graphs/map`, `/graphs/owners/{type}/{id}`,
 * `/graphs/{graph}`, `/graphs/{graph}/impact`) and the `/map` page, as PHP answers them. Output:
 *   graphs-web.json          `{setup, cases}`: the MCP calls that write the graphs (each must
 *                            succeed), then one entry per request `{name, as, mode, uri, status,
 *                            body | location + errors}`
 *   inertia-graphs-map.json  the `/map` pages, `{name, as, uri, status, page}`
 *
 * Included by dump-contract.php (see sections/README.md). The world is `p4-5-map-impact.php`'s
 * (`tests/support/graphs_world.rs::map_world`), plus, at 10:06, project `web` (milestones `M1`,
 * `M2`) and project `lone`, issues ENG-7 (`lone`), ENG-8 (`web`, trashed by a setup call after its
 * graph), ENG-9 and ENG-10 (`web`, `M1`), and at 10:07 a user with no workspace
 * (`graphs_world::web_world` rebuilds them; keep the two in step).
 *
 * `mode`: `json` (Accept: application/json), `inertia` (an Inertia visit) or `plain` (a browser GET).
 * URIs name rows as `@milestone:<project>/<name>`, `@graph:<title>`, `@issue:<KEY-N>`,
 * `@project:<slug>` (`B:` before B's). Answers write a milestone id as `<milestone:..>` and a graph
 * id in an error text as `<graph:..>`.
 *
 * Node ids are not comparable with the port's (`p4-5-map-impact.php`), so a drawn graph or map is
 * keyed here before the ids are normalised, the way the replay keys the port's (`graphs_world::
 * keyed`): a node's `id` and `parent_id` become `<node:KEY>`, a link's `source` and `target` the
 * node keys; nodes sorted by key, links by source, target, relation (D83: PHP leaves both orders to
 * the database). The impact is sorted as `p4-5-map-impact.php` sorts it. The owner listing is PHP's
 * own order (ties: graph id, which both sides share).
 *
 * Two graphs of one owner cannot have titles that differ only in case (the unique index on
 * `(owner_type, owner_id, title)` is case-insensitive: the second attach replaces the first), so
 * `web`'s own graphs are `beta notes` and `Beta plan`, whose `strcmp` order is the reverse of the
 * collation's.
 */

use App\Modules\Issues\Models\Issue;
use App\Modules\Projects\Models\Project;
use App\Modules\Projects\Models\ProjectMilestone;
use App\Modules\Teams\Models\WorkflowState;
use App\Modules\Workspaces\Models\WorkspaceMember;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;

DB::beginTransaction();
$p46_savedTick = $tick;
$tick = 0;
Carbon::setTestNow(Carbon::parse('2026-01-15 09:00:00', 'UTC'));

// --- The world of p4-5-map-impact.php, built the same way. ---
$p46_a = $seedWorkspace('Ada Example', 'p43-ada@example.test', 'Alpha Lab', 'p43-alpha-lab', 'Engineering', 'ENG', 'backend', 'Platform', 'platform', [
    'Set up CI pipeline', 'Write onboarding guide', 'Fix login redirect',
]);
$p46_b = $seedWorkspace('Ben Example', 'p43-ben@example.test', 'Beta Works', 'p43-beta-works', 'Operations', 'OPS', 'infra', 'Rollout', 'rollout', [
    'Provision staging cluster', 'Document runbooks', 'Rotate API credentials',
]);
app()->forgetInstance('current.workspace');
$tick = $p46_savedTick;

$p46_at = static function (string $time): void {
    Carbon::setTestNow(Carbon::parse("2026-01-15 {$time}", 'UTC'));
};
$p46_workspace = $p46_a['workspace'];
$p46_team = $p46_a['team'];
$p46_user = static function (string $name, string $email, ?string $role) use ($p46_workspace): App\Models\User {
    $user = new App\Models\User(['name' => $name, 'email' => $email, 'password' => 'password']);
    $user->forceFill(['email_verified_at' => Carbon::now()])->save();
    if ($role !== null) {
        WorkspaceMember::create(['workspace_id' => $p46_workspace->id, 'user_id' => $user->id, 'role' => $role, 'joined_at' => Carbon::now()]);
    }

    return $user;
};

$p46_at('10:00:00');
$p46_cleo = $p46_user('Cleo Example', 'p43-cleo@example.test', 'member');
$p46_at('10:01:00');
$p46_dan = $p46_user('Dan Example', 'p43-dan@example.test', 'guest');

$p46_at('10:02:00');
$p46_zeta = Project::create([
    'workspace_id' => $p46_workspace->id, 'name' => 'Zeta', 'slug' => 'zeta', 'creator_user_id' => $p46_a['user']->id, 'color' => '#a855f7',
]);
foreach (['Beta', 'beta', 'Gamma'] as $p46_i => $p46_name) {
    ProjectMilestone::create(['project_id' => $p46_zeta->id, 'name' => $p46_name, 'sort_order' => $p46_i]);
}
$p46_at('10:03:00');
$p46_old = Project::create([
    'workspace_id' => $p46_workspace->id, 'name' => 'Old', 'slug' => 'old', 'creator_user_id' => $p46_a['user']->id, 'color' => '#a855f7',
]);
ProjectMilestone::create(['project_id' => $p46_old->id, 'name' => 'Ancient', 'sort_order' => 0]);
$p46_old->delete();

$p46_at('10:04:00');
$p46_todo = WorkflowState::query()->withoutGlobalScopes()->where('team_id', $p46_team->id)->where('name', 'Todo')->firstOrFail();
Issue::create([
    'workspace_id' => $p46_workspace->id, 'team_id' => $p46_team->id, 'number' => 4, 'title' => 'Trashed issue',
    'workflow_state_id' => $p46_todo->id, 'creator_user_id' => $p46_a['user']->id,
])->delete();
Issue::create([
    'workspace_id' => $p46_workspace->id, 'team_id' => $p46_team->id, 'number' => 5, 'title' => 'Archived issue',
    'workflow_state_id' => $p46_todo->id, 'creator_user_id' => $p46_a['user']->id, 'archived_at' => Carbon::now(),
]);
$p46_team->update(['issue_counter' => 5]);

$p46_at('10:05:00');
ProjectMilestone::create(['project_id' => $p46_zeta->id, 'name' => 'Shipped', 'sort_order' => 3, 'completed_at' => Carbon::now()]);
$p46_platform = Project::query()->withoutGlobalScopes()->where('workspace_id', $p46_workspace->id)->where('slug', 'platform')->firstOrFail();
$p46_alpha = ProjectMilestone::query()->where('project_id', $p46_platform->id)->where('name', 'Alpha')->firstOrFail();
Issue::create([
    'workspace_id' => $p46_workspace->id, 'team_id' => $p46_team->id, 'number' => 6, 'title' => 'Platform extra',
    'workflow_state_id' => $p46_todo->id, 'creator_user_id' => $p46_a['user']->id,
    'project_id' => $p46_platform->id, 'project_milestone_id' => $p46_alpha->id,
]);
$p46_team->update(['issue_counter' => 6]);

// --- This section's additions. ---
$p46_at('10:06:00');
$p46_web = Project::create([
    'workspace_id' => $p46_workspace->id, 'name' => 'Web', 'slug' => 'web', 'creator_user_id' => $p46_a['user']->id, 'color' => '#0ea5e9',
]);
$p46_m1 = ProjectMilestone::create(['project_id' => $p46_web->id, 'name' => 'M1', 'sort_order' => 0]);
ProjectMilestone::create(['project_id' => $p46_web->id, 'name' => 'M2', 'sort_order' => 1]);
$p46_lone = Project::create([
    'workspace_id' => $p46_workspace->id, 'name' => 'Lone', 'slug' => 'lone', 'creator_user_id' => $p46_a['user']->id, 'color' => '#a855f7',
]);
foreach ([
    [7, 'Lone work', $p46_lone->id, null],
    [8, 'Web gone', $p46_web->id, null],
    [9, 'Web nine', $p46_web->id, $p46_m1->id],
    [10, 'Web ten', $p46_web->id, $p46_m1->id],
] as [$p46_number, $p46_title, $p46_project, $p46_milestone]) {
    Issue::create([
        'workspace_id' => $p46_workspace->id, 'team_id' => $p46_team->id, 'number' => $p46_number, 'title' => $p46_title,
        'workflow_state_id' => $p46_todo->id, 'creator_user_id' => $p46_a['user']->id,
        'project_id' => $p46_project, 'project_milestone_id' => $p46_milestone,
    ]);
}
$p46_team->update(['issue_counter' => 10]);
$p46_at('10:07:00');
$p46_nobody = $p46_user('Nora Example', 'p46-nora@example.test', null);

app()->forgetInstance('current.workspace');
$p46_at('12:00:00');

$p46_users = ['user_a' => $p46_a['user'], 'user_b' => $p46_b['user'], 'user_c' => $p46_cleo, 'user_d' => $p46_dan, 'user_n' => $p46_nobody];
$p46_workspaces = ['A' => $p46_a['workspace']->id, 'B' => $p46_b['workspace']->id];

// --- Placeholders. ---
$p46_milestones = []; // label => id
foreach (DB::table('project_milestones')->join('projects', 'projects.id', '=', 'project_milestones.project_id')
    ->whereIn('projects.workspace_id', array_values($p46_workspaces))
    ->orderBy('project_milestones.id')
    ->get(['project_milestones.id', 'project_milestones.name', 'projects.slug', 'projects.workspace_id']) as $p46_row) {
    $p46_label = ($p46_row->workspace_id === $p46_workspaces['B'] ? 'B:' : '').$p46_row->slug.'/'.$p46_row->name;
    $p46_milestones[$p46_label] = (int) $p46_row->id;
}
$p46_graphs = []; // title => id, as the attach answered it
$p46_rowId = static function (string $kind, string $label) use ($p46_workspaces): int {
    $workspace = str_starts_with($label, 'B:') ? $p46_workspaces['B'] : $p46_workspaces['A'];
    $name = str_starts_with($label, 'B:') ? substr($label, 2) : $label;
    if ($kind === 'project') {
        return (int) DB::table('projects')->where('workspace_id', $workspace)->where('slug', $name)->value('id');
    }
    [$key, $number] = explode('-', $name);

    return (int) DB::table('issues')->join('teams', 'teams.id', '=', 'issues.team_id')
        ->where('issues.workspace_id', $workspace)->where('teams.key', $key)->where('issues.number', (int) $number)
        ->value('issues.id');
};
$p46_resolve = static function (mixed $value) use (&$p46_resolve, $p46_milestones, &$p46_graphs): mixed {
    if (is_array($value)) {
        return array_map($p46_resolve, $value);
    }
    if (is_string($value) && preg_match('/^@milestone:(.+)$/', $value, $m) === 1) {
        return $p46_milestones[$m[1]];
    }

    return $value;
};
$p46_uri = static function (string $uri) use ($p46_milestones, &$p46_graphs, $p46_rowId): string {
    return preg_replace_callback('~@(?:(milestone):([^/?&]+/[^/?&]+)|(graph|issue|project):([^/?&]+))~', static function (array $m) use ($p46_milestones, &$p46_graphs, $p46_rowId): string {
        if ($m[1] === 'milestone') {
            return (string) $p46_milestones[$m[2]];
        }

        return (string) ($m[3] === 'graph' ? $p46_graphs[$m[4]] : $p46_rowId($m[3], $m[4]));
    }, $uri);
};
$p46_swapText = static function (string $text) use ($p46_milestones, &$p46_graphs): string {
    foreach ($p46_milestones as $label => $id) {
        $text = str_replace(
            ['"identifier":"'.$id.'"', '/milestones/'.$id.'"', 'Milestone '.$id.' not found', 'milestone='.$id, 'milestone=%2B'.$id],
            ['"identifier":"<milestone:'.$label.'>"', '/milestones/<milestone:'.$label.'>"', 'Milestone <milestone:'.$label.'> not found', 'milestone=<milestone:'.$label.'>', 'milestone=%2B<milestone:'.$label.'>'],
            $text,
        );
    }
    foreach ($p46_graphs as $title => $id) {
        $text = str_replace('Graph '.$id.' not found', 'Graph <graph:'.$title.'> not found', $text);
    }

    return $text;
};

// --- Orders PHP leaves to the database (see the header). ---
$p46_keyOf = static fn (int $id): string => (string) DB::table('graph_nodes')->where('id', $id)->value('key');
$p46_keyed = static function (array $document) use ($p46_keyOf): array {
    if (! isset($document['nodes'], $document['links'])) {
        return $document;
    }
    foreach ($document['nodes'] as &$node) {
        $node['id'] = '<node:'.$node['key'].'>';
        $node['parent_id'] = $node['parent_id'] === null ? null : '<node:'.$p46_keyOf((int) $node['parent_id']).'>';
    }
    unset($node);
    foreach ($document['links'] as &$link) {
        $link['source'] = $p46_keyOf((int) $link['source']);
        $link['target'] = $p46_keyOf((int) $link['target']);
    }
    unset($link);
    usort($document['nodes'], static fn (array $x, array $y): int => strcmp($x['key'], $y['key']));
    usort($document['links'], static fn (array $x, array $y): int => strcmp($x['source'], $y['source']) ?: (strcmp($x['target'], $y['target']) ?: strcmp($x['relation'], $y['relation'])));

    return $document;
};
$p46_nodeId = static function (int $workspace, ?string $key): int {
    $id = $key === null ? null : DB::table('graph_nodes')->where('workspace_id', $workspace)->where('key_hash', hash('sha256', $key))->value('id');

    return $id === null ? PHP_INT_MAX : (int) $id;
};
$p46_referenceId = static fn (int $graphId, int $nodeId): int => (int) DB::table('graph_references')
    ->where('graph_id', $graphId)->where('graph_node_id', $nodeId)->value('id');
$p46_impactSorted = static function (int $workspace, array $document) use ($p46_nodeId, $p46_referenceId): array {
    if (! isset($document['seeds'])) {
        return $document;
    }
    $graph = (int) $document['graph']['id'];
    usort($document['seeds'], static fn (array $x, array $y): int => $p46_referenceId($graph, (int) $x['id']) <=> $p46_referenceId($graph, (int) $y['id']));
    usort($document['signature_changes'], static fn (array $x, array $y): int => $p46_referenceId($graph, $p46_nodeId($workspace, $x['key'])) <=> $p46_referenceId($graph, $p46_nodeId($workspace, $y['key'])));
    $seedOf = [];
    foreach ($document['seeds'] as $seed) {
        $seedOf[$seed['label']] = (int) $seed['id'];
    }
    usort($document['collisions'], static fn (array $x, array $y): int => $x['graph_id'] <=> $y['graph_id']);
    foreach ($document['collisions'] as &$collision) {
        $other = (int) $collision['graph_id'];
        usort($collision['shared'], static fn (array $x, array $y): int => $p46_referenceId($other, $seedOf[$x['label']]) <=> $p46_referenceId($other, $seedOf[$y['label']]));
    }
    unset($collision);

    return $document;
};

// --- Setup: the graphs, through graphs-attach (as p4-5-map-impact.php's first cases), then ENG-8 trashed. ---
$p46_reference = static fn (string $id, string $file, string $context, string $role, ?string $class, ?string $namespace, array $functions, string $change = 'modified'): array => array_filter([
    'id' => $id, 'file' => $file, 'context' => $context, 'role' => $role, 'change' => $change,
    'namespace' => $namespace, 'class' => $class, 'class_type' => $class !== null ? 'class' : null,
    'description' => "About {$id}", 'purpose' => "Why {$id}", 'summary' => "Work on {$id}",
    'functions' => array_map(static fn (array $function): array => $function + ['visibility' => 'public', 'summary' => 'Runs '.$function['name']], $functions),
], static fn ($value): bool => $value !== null);
$p46_billing = static fn (string $change = 'read', string $signature = 'charge(int $amount): void'): array => $p46_reference('svc', 'app/Billing/Billing.php', 'backend', 'service', 'Billing', 'App\\Billing', [['name' => 'charge', 'signature' => $signature]], $change);
$p46_graph = static fn (string $title, string $stage, array $references, array $edges = [], array $resources = []): array => [
    'title' => $title, 'summary' => 'Summary of '.$title, 'stage' => $stage, 'repo' => 'open-aims', 'ref' => 'main',
    'references' => $references, 'resources' => $resources, 'edges' => $edges,
];
$p46_file = static fn (string $title, string $file, string $context = 'backend'): array => $p46_graph($title, 'implemented', [
    $p46_reference('file', $file, $context, $context === 'frontend' ? 'page' : 'service', null, null, [], 'added'),
]);
$p46_on = static fn (array $payload, string $type, string $owner, ?string $project = null): array => ['owner_type' => $type, 'owner' => $owner]
    + ($project === null ? [] : ['project_slug' => $project]) + $payload;
$p46_total = ['id' => 'total', 'type' => 'column', 'name' => 'invoices.total', 'description' => 'Invoice total.', 'change' => 'read'];
$p46_build = 'open-aims:app/Reports/Report.php#Report::build';

$p46_setup = [];
$p46_setupCase = static function (string $name, string $tool, string $as, array $arguments, string $at) use (&$p46_setup, &$p46_graphs, $kernel, $p46_users, $p46_resolve, $p46_at): void {
    $p46_at($at);
    $reply = mcp($kernel, $p46_users[$as], 'tools/call', ['name' => $tool, 'arguments' => (object) $p46_resolve($arguments)], 200 + count($p46_setup));
    if (! isset($reply->result) || ! empty($reply->result->isError)) {
        throw new RuntimeException("setup {$name} failed: ".json_encode($reply));
    }
    if ($tool === 'graphs-attach') {
        $p46_graphs[$arguments['title']] = (int) json_decode((string) $reply->result->content[0]->text, true)['id'];
    }
    $p46_setup[] = ['name' => $name, 'tool' => $tool, 'as' => $as, 'arguments' => $arguments, 'at' => Carbon::now()->utc()->format('Y-m-d\TH:i:s\Z')];
};
foreach ([
    ['checkout', 'user_a', $p46_on($p46_graph('Checkout', 'implemented', [
        $p46_billing('modified'),
        $p46_reference('page', 'resources/js/pages/Checkout.vue', 'frontend', 'page', null, null, [['name' => 'submit', 'signature' => 'submit(): void']]),
        $p46_reference('test', 'tests/Feature/BillingTest.php', 'tests', 'test', 'BillingTest', 'Tests\\Feature', []),
    ], [
        ['from' => 'page#submit', 'to' => 'svc#charge', 'relation' => 'calls'],
        ['from' => 'test', 'to' => 'svc', 'relation' => 'tests'],
        ['from' => 'svc#charge', 'to' => 'total', 'relation' => 'writes', 'label' => 'stores'],
    ], [$p46_total]), 'issue', 'ENG-1')],
    ['invoices', 'user_a', $p46_on($p46_graph('Invoices', 'implemented', [
        $p46_billing(),
        $p46_reference('inv', 'app/Billing/Invoices.php', 'backend', 'service', 'Invoices', 'App\\Billing', [['name' => 'create', 'signature' => 'create(): Invoice']]),
    ], [['from' => 'inv#create', 'to' => 'svc#charge', 'relation' => 'calls']]), 'issue', 'ENG-2')],
    ['reporting', 'user_c', $p46_on($p46_graph('Reporting', 'observed', [
        $p46_reference('report', 'app/Reports/Report.php', 'backend', 'service', 'Report', 'App\\Reports', [['name' => 'build', 'signature' => 'build(): array']], 'read'),
    ], [['from' => 'report#build', 'to' => 'total', 'relation' => 'reads']], [$p46_total]), 'project', 'platform')],
    ['dashboard', 'user_a', $p46_on($p46_graph('Dashboard', 'implemented', [
        $p46_reference('dash', 'resources/js/pages/Dashboard.vue', 'frontend', 'page', null, null, [['name' => 'show', 'signature' => 'show(): void']], 'added'),
    ], [['from' => 'dash#show', 'to' => $p46_build, 'relation' => 'calls']]), 'milestone', 'Alpha', 'platform')],
    ['capture', 'user_a', $p46_on($p46_graph('Capture', 'planned', [$p46_billing('modified', 'charge(Money $amount): Charge')]), 'issue', 'ENG-3')],
    ['b_work', 'user_b', $p46_on($p46_graph('B work', 'implemented', [
        $p46_billing('modified'),
        $p46_reference('vault', 'app/Secret/Vault.php', 'backend', 'service', 'Vault', 'App\\Secret', [['name' => 'open', 'signature' => 'open(): void']]),
    ], [['from' => 'vault#open', 'to' => 'svc#charge', 'relation' => 'calls']]), 'issue', 'OPS-1')],
    ['web_beta_plan', 'user_a', $p46_on($p46_file('Beta plan', 'app/Web/Plan.php'), 'project', 'web')],
    ['web_beta_notes', 'user_a', $p46_on($p46_file('beta notes', 'docs/web/notes.md'), 'project', 'web')],
    ['web_m2', 'user_a', $p46_on($p46_file('M2 graph', 'app/Web/Second.php'), 'milestone', 'M2', 'web')],
    ['web_m1', 'user_a', $p46_on($p46_file('M1 graph', 'app/Web/First.php'), 'milestone', 'M1', 'web')],
    ['web_ten', 'user_a', $p46_on($p46_file('Ten', 'resources/js/pages/Ten.vue', 'frontend'), 'issue', 'ENG-10')],
    ['web_nine', 'user_a', $p46_on($p46_file('Nine', 'app/Web/Nine.php'), 'issue', 'ENG-9')],
    ['web_gone', 'user_a', $p46_on($p46_file('Gone work', 'app/Web/Gone.php'), 'issue', 'ENG-8')],
    ['lone_issue', 'user_a', $p46_on($p46_file('Lone issue graph', 'app/Lone/Only.php'), 'issue', 'ENG-7')],
] as $p46_i => [$p46_name, $p46_as, $p46_arguments]) {
    $p46_setupCase("graphs_web_setup_{$p46_name}", 'graphs-attach', $p46_as, $p46_arguments, sprintf('12:%02d:00', $p46_i + 1));
}
$p46_setupCase('graphs_web_setup_trash_eng8', 'issues-delete', 'user_a', ['identifier' => 'ENG-8', 'confirm' => true], '12:30:00');

// --- Requests. ---
$p46_at('13:00:00');
$p46_pageHeaders = ['HTTP_ACCEPT' => 'text/html, application/xhtml+xml', 'HTTP_X_INERTIA' => 'true', 'HTTP_X_INERTIA_VERSION' => $inertiaVersion, 'HTTP_X_REQUESTED_WITH' => 'XMLHttpRequest'];
$p46_headers = [
    'json' => ['HTTP_ACCEPT' => 'application/json'],
    'inertia' => $p46_pageHeaders,
    'plain' => ['HTTP_ACCEPT' => 'text/html, application/xhtml+xml'],
];
$p46_request = static function (string $as, string $mode, string $uri) use ($kernel, $p46_users, $p46_headers, $p46_uri): Symfony\Component\HttpFoundation\Response {
    app('session.store')->flush();
    $auth = app('auth');
    $auth->shouldUse('web');
    $auth->guard('web')->setUser(App\Models\User::findOrFail($p46_users[$as]->id));

    return http($kernel, 'GET', $p46_uri($uri), ['HTTP_REFERER' => BASE_URL.'/map'] + $p46_headers[$mode]);
};
$p46_cases = [];
$p46_send = static function (string $name, string $as, string $mode, string $uri) use (&$p46_cases, $p46_request, $p46_swapText, $p46_keyed, $p46_impactSorted, $p46_workspaces, $flashErrors): void {
    $response = $p46_request($as, $mode, $uri);
    $entry = ['name' => $name, 'as' => $as, 'mode' => $mode, 'uri' => $uri, 'status' => $response->getStatusCode()];
    if ($response->isRedirection()) {
        $location = (string) $response->headers->get('Location');
        $entry['location'] = $p46_swapText(str_replace(BASE_URL, '', $location));
        $flashed = app('session.store')->get('errors');
        if ($flashed !== null) {
            $entry['errors'] = $flashErrors($flashed);
        }
    } else {
        $document = json_decode((string) $response->getContent(), true);
        if (! is_array($document)) {
            throw new RuntimeException("{$name}: not JSON (HTTP {$response->getStatusCode()})");
        }
        if ($response->getStatusCode() === 200) {
            $document = $p46_impactSorted($as === 'user_b' ? $p46_workspaces['B'] : $p46_workspaces['A'], $p46_keyed($document));
        } else {
            $document = array_intersect_key($document, ['message' => 1, 'errors' => 1]);
        }
        $text = $p46_swapText(json_encode($document, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR));
        $entry['body'] = normalize_document(json_decode($text), 'graph');
    }
    $p46_cases[] = $entry;
};

$p46_long = str_repeat('p', 201);
foreach ([
    // GET /graphs/map
    ['map_all', 'user_a', 'json', '/graphs/map'],
    ['map_project', 'user_a', 'json', '/graphs/map?project=platform'],
    ['map_project_web', 'user_a', 'json', '/graphs/map?project=web'],
    ['map_milestone', 'user_a', 'json', '/graphs/map?milestone=@milestone:platform/Alpha'],
    ['map_milestone_with_a_plus', 'user_a', 'json', '/graphs/map?milestone=%2B@milestone:web/M1'],
    ['map_project_and_milestone', 'user_a', 'json', '/graphs/map?project=web&milestone=@milestone:web/M1'],
    ['map_project_and_milestone_disjoint', 'user_a', 'json', '/graphs/map?project=zeta&milestone=@milestone:web/M1'],
    ['map_context', 'user_a', 'json', '/graphs/map?context=frontend'],
    ['map_project_and_context', 'user_a', 'json', '/graphs/map?project=platform&context=backend'],
    ['map_project_padded', 'user_a', 'json', '/graphs/map?project=%20web%20'],
    ['map_empty_filters', 'user_a', 'json', '/graphs/map?project=&milestone=&context='],
    ['map_last_value_wins', 'user_a', 'json', '/graphs/map?project=nope&project=lone'],
    ['map_unknown_project', 'user_a', 'json', '/graphs/map?project=nope'],
    ['map_trashed_project', 'user_a', 'json', '/graphs/map?project=old'],
    ['map_project_of_b', 'user_a', 'json', '/graphs/map?project=rollout'],
    ['map_milestone_of_b', 'user_a', 'json', '/graphs/map?milestone=@milestone:B:rollout/Alpha'],
    ['map_milestone_of_a_trashed_project', 'user_a', 'json', '/graphs/map?milestone=@milestone:old/Ancient'],
    ['map_unknown_milestone', 'user_a', 'json', '/graphs/map?milestone=99999999'],
    ['map_invalid', 'user_a', 'json', "/graphs/map?project={$p46_long}&milestone=0&context=nope"],
    ['map_invalid_milestone_letters', 'user_a', 'json', '/graphs/map?milestone=abc'],
    ['map_invalid_milestone_fraction', 'user_a', 'json', '/graphs/map?milestone=1.5'],
    ['map_invalid_milestone_negative', 'user_a', 'json', '/graphs/map?milestone=-1'],
    ['map_invalid_milestone_leading_zero', 'user_a', 'json', '/graphs/map?milestone=07'],
    ['map_invalid_milestone_huge', 'user_a', 'json', '/graphs/map?milestone=99999999999999999999'],
    ['map_invalid_arrays', 'user_a', 'json', '/graphs/map?project[]=web&milestone[]=1&context[x]=backend'],
    ['map_invalid_plain', 'user_a', 'plain', '/graphs/map?context=nope'],
    ['map_invalid_inertia', 'user_a', 'inertia', '/graphs/map?milestone=0'],
    ['map_in_b', 'user_b', 'json', '/graphs/map'],
    ['map_as_member', 'user_c', 'json', '/graphs/map?project=web'],
    ['map_as_guest', 'user_d', 'json', '/graphs/map?project=web'],
    ['map_without_a_workspace', 'user_n', 'json', '/graphs/map'],
    // GET /graphs/owners/{type}/{id}
    ['owner_project_web', 'user_a', 'json', '/graphs/owners/project/@project:web'],
    ['owner_project_lone', 'user_a', 'json', '/graphs/owners/project/@project:lone'],
    ['owner_project_platform', 'user_a', 'json', '/graphs/owners/project/@project:platform'],
    ['owner_project_without_graphs', 'user_a', 'json', '/graphs/owners/project/@project:zeta'],
    ['owner_milestone_m1', 'user_a', 'json', '/graphs/owners/milestone/@milestone:web/M1'],
    ['owner_milestone_m2', 'user_a', 'json', '/graphs/owners/milestone/@milestone:web/M2'],
    ['owner_milestone_alpha', 'user_a', 'json', '/graphs/owners/milestone/@milestone:platform/Alpha'],
    ['owner_issue_nine', 'user_a', 'json', '/graphs/owners/issue/@issue:ENG-9'],
    ['owner_issue_checkout', 'user_a', 'json', '/graphs/owners/issue/@issue:ENG-1'],
    ['owner_issue_archived', 'user_a', 'json', '/graphs/owners/issue/@issue:ENG-5'],
    ['owner_issue_trashed', 'user_a', 'json', '/graphs/owners/issue/@issue:ENG-8'],
    ['owner_project_trashed', 'user_a', 'json', '/graphs/owners/project/@project:old'],
    ['owner_milestone_of_a_trashed_project', 'user_a', 'json', '/graphs/owners/milestone/@milestone:old/Ancient'],
    ['owner_issue_of_b', 'user_a', 'json', '/graphs/owners/issue/@issue:B:OPS-1'],
    ['owner_project_of_b', 'user_a', 'json', '/graphs/owners/project/@project:B:rollout'],
    ['owner_milestone_of_b', 'user_a', 'json', '/graphs/owners/milestone/@milestone:B:rollout/Alpha'],
    ['owner_unknown_id', 'user_a', 'json', '/graphs/owners/issue/99999999'],
    ['owner_unknown_type', 'user_a', 'json', '/graphs/owners/cycle/1'],
    ['owner_id_with_a_plus', 'user_a', 'json', '/graphs/owners/issue/+5'],
    ['owner_id_letters', 'user_a', 'json', '/graphs/owners/issue/abc'],
    ['owner_id_21_digits', 'user_a', 'json', '/graphs/owners/issue/100000000000000000000'],
    ['owner_as_guest', 'user_d', 'json', '/graphs/owners/project/@project:web'],
    ['owner_in_b', 'user_b', 'json', '/graphs/owners/issue/@issue:B:OPS-1'],
    ['owner_without_a_workspace', 'user_n', 'json', '/graphs/owners/project/1'],
    // GET /graphs/{graph}
    ['show_checkout', 'user_a', 'json', '/graphs/@graph:Checkout'],
    ['show_dashboard', 'user_a', 'json', '/graphs/@graph:Dashboard'],
    ['show_of_a_trashed_owner', 'user_a', 'json', '/graphs/@graph:Gone work'],
    ['show_graph_of_b', 'user_a', 'json', '/graphs/@graph:B work'],
    ['show_unknown', 'user_a', 'json', '/graphs/99999999'],
    ['show_id_with_a_plus', 'user_a', 'json', '/graphs/+5'],
    ['show_id_letters', 'user_a', 'json', '/graphs/abc'],
    ['show_id_21_digits', 'user_a', 'json', '/graphs/100000000000000000000'],
    ['show_as_guest', 'user_d', 'json', '/graphs/@graph:Capture'],
    ['show_in_b', 'user_b', 'json', '/graphs/@graph:B work'],
    ['show_without_a_workspace', 'user_n', 'json', '/graphs/1'],
    // GET /graphs/{graph}/impact
    ['impact_default_depth', 'user_a', 'json', '/graphs/@graph:Capture/impact'],
    ['impact_depth_1', 'user_a', 'json', '/graphs/@graph:Capture/impact?depth=1'],
    ['impact_depth_3', 'user_a', 'json', '/graphs/@graph:Capture/impact?depth=3'],
    ['impact_of_checkout', 'user_a', 'json', '/graphs/@graph:Checkout/impact?depth=3'],
    ['impact_empty_depth', 'user_a', 'json', '/graphs/@graph:Capture/impact?depth='],
    ['impact_depth_4', 'user_a', 'json', '/graphs/@graph:Capture/impact?depth=4'],
    ['impact_depth_0', 'user_a', 'json', '/graphs/@graph:Capture/impact?depth=0'],
    ['impact_depth_letters', 'user_a', 'json', '/graphs/@graph:Capture/impact?depth=two'],
    ['impact_depth_invalid_plain', 'user_a', 'plain', '/graphs/@graph:Capture/impact?depth=9'],
    ['impact_graph_of_b', 'user_a', 'json', '/graphs/@graph:B work/impact'],
    ['impact_graph_of_b_invalid_depth', 'user_a', 'json', '/graphs/@graph:B work/impact?depth=9'],
    ['impact_unknown', 'user_a', 'json', '/graphs/99999999/impact'],
    ['impact_id_letters', 'user_a', 'json', '/graphs/abc/impact'],
    ['impact_id_21_digits', 'user_a', 'json', '/graphs/100000000000000000000/impact'],
    ['impact_as_guest', 'user_d', 'json', '/graphs/@graph:Capture/impact?depth=1'],
    ['impact_in_b', 'user_b', 'json', '/graphs/@graph:B work/impact'],
    ['impact_without_a_workspace', 'user_n', 'json', '/graphs/1/impact'],
    // GET /map, the failures (the pages are in inertia-graphs-map.json)
    ['page_invalid_plain', 'user_a', 'plain', '/map?milestone=abc&context=nope'],
    ['page_invalid_inertia', 'user_a', 'inertia', "/map?project={$p46_long}"],
    ['page_invalid_json', 'user_a', 'json', '/map?milestone=0'],
    ['page_without_a_workspace', 'user_n', 'plain', '/map'],
    ['page_without_a_workspace_json', 'user_n', 'json', '/map'],
] as [$p46_name, $p46_as, $p46_mode, $p46_target]) {
    $p46_send($p46_name, $p46_as, $p46_mode, $p46_target);
}
write_fixture($outDir, 'graphs-web.json', ['setup' => $p46_setup, 'cases' => $p46_cases]);

$p46_pages = [];
foreach ([
    ['plain', 'user_a', '/map'],
    ['filters', 'user_a', '/map?project=platform&context=backend'],
    ['milestone', 'user_a', '/map?milestone=@milestone:platform/Alpha'],
    ['milestone_with_a_plus', 'user_a', '/map?milestone=%2B@milestone:web/M1'],
    ['unknown_project', 'user_a', '/map?project=nope'],
    ['padded_and_empty', 'user_a', '/map?project=%20web%20&milestone=&context='],
    ['in_b', 'user_b', '/map'],
    ['as_guest', 'user_d', '/map?context=frontend'],
] as [$p46_name, $p46_as, $p46_target]) {
    $p46_response = $p46_request($p46_as, 'inertia', $p46_target);
    if ($p46_response->getStatusCode() !== 200) {
        throw new RuntimeException("page {$p46_name} answered HTTP {$p46_response->getStatusCode()}");
    }
    $p46_page = json_decode((string) $p46_response->getContent());
    $p46_text = $p46_swapText(json_encode(['component' => $p46_page->component, 'props' => $p46_page->props, 'url' => $p46_page->url], JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR));
    $p46_document = json_decode($p46_text);
    foreach ($p46_milestones as $p46_label => $p46_id) {
        if (($p46_document->props->filters->milestone ?? null) === $p46_id) {
            $p46_document->props->filters->milestone = "<milestone:{$p46_label}>";
        }
    }
    $p46_pages[] = ['name' => $p46_name, 'as' => $p46_as, 'uri' => $p46_target, 'status' => 200, 'page' => normalize_document($p46_document, 'root')];
}
write_fixture($outDir, 'inertia-graphs-map.json', $p46_pages);

DB::rollBack();
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow(Carbon::parse('2026-01-15 12:00:00', 'UTC'));
app()->forgetInstance('current.workspace');
