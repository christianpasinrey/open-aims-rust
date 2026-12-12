<?php

declare(strict_types=1);

/*
 * Phase 3, Task 3.9: the MCP tools `projects-list`, `projects-get`, `projects-create`,
 * `projects-update` and `projects-add-milestone`, as PHP answers them. Output:
 * mcp-calls-projects.json, one entry per case with the JSON-RPC result and the database effects the
 * case left (`effects`: the row counts of the project tables and the touched project with its
 * teams, milestones, activities and plans).
 *
 * Included by dump-contract.php (see sections/README.md). Every case runs in order on one world:
 * the core dataset's shape (two workspaces seeded by `$seedWorkspace`, `p39-` emails and slugs)
 * plus a member (cleo) and a guest (dan) of Alpha Lab, a Design team, projects `zeta` and `old`
 * (trashed), three more issues of `platform`, a project member and two initiatives.
 * `tests/support/projects_world.rs` rebuilds the same world step by step; keep the two in step.
 *
 * A project the tools create has a random slug suffix: cases after it name it `@slug:<Name>` in
 * their arguments and the fixture writes its slug as `<slug:Name>` in answers and effects.
 */

use App\Modules\Issues\Models\Issue;
use App\Modules\Projects\Models\Project;
use App\Modules\Teams\Models\Team;
use App\Modules\Teams\Models\WorkflowState;
use App\Modules\Workspaces\Models\WorkspaceMember;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;

DB::beginTransaction();
$p39_savedTick = $tick;
$tick = 0;
Carbon::setTestNow(Carbon::parse('2026-01-15 09:00:00', 'UTC'));

$p39_a = $seedWorkspace('Ada Example', 'p39-ada@example.test', 'Alpha Lab', 'p39-alpha-lab', 'Engineering', 'ENG', 'backend', 'Platform', 'platform', [
    'Set up CI pipeline', 'Write onboarding guide', 'Fix login redirect',
]);
$p39_b = $seedWorkspace('Ben Example', 'p39-ben@example.test', 'Beta Works', 'p39-beta-works', 'Operations', 'OPS', 'infra', 'Rollout', 'rollout', [
    'Provision staging cluster', 'Document runbooks', 'Rotate API credentials',
]);
app()->forgetInstance('current.workspace');
$tick = $p39_savedTick;

$p39_at = static function (string $time): void {
    Carbon::setTestNow(Carbon::parse("2026-01-15 {$time}", 'UTC'));
};
$p39_workspace = $p39_a['workspace'];
$p39_team = $p39_a['team'];
$p39_state = static fn (Team $team, string $name): WorkflowState => WorkflowState::query()->withoutGlobalScopes()->where('team_id', $team->id)->where('name', $name)->firstOrFail();
$p39_user = static function (string $name, string $email, string $role) use ($p39_workspace): App\Models\User {
    $user = new App\Models\User(['name' => $name, 'email' => $email, 'password' => 'password']);
    $user->forceFill(['email_verified_at' => Carbon::now()])->save();
    WorkspaceMember::create(['workspace_id' => $p39_workspace->id, 'user_id' => $user->id, 'role' => $role, 'joined_at' => Carbon::now()]);

    return $user;
};

$p39_at('10:00:00');
$p39_cleo = $p39_user('Cleo Example', 'p39-cleo@example.test', 'member');
$p39_at('10:01:00');
$p39_dan = $p39_user('Dan Example', 'p39-dan@example.test', 'guest');

$p39_at('10:02:00');
$p39_des = Team::create(['workspace_id' => $p39_workspace->id, 'name' => 'Design', 'key' => 'DES', 'color' => '#6366f1', 'issue_counter' => 0]);

$p39_at('10:03:00');
$p39_zeta = Project::create([
    'workspace_id' => $p39_workspace->id, 'name' => 'Zeta', 'slug' => 'zeta', 'state' => 'paused',
    'lead_user_id' => $p39_a['user']->id, 'creator_user_id' => $p39_a['user']->id, 'color' => '#a855f7',
    'target_date' => '2026-08-01',
]);
$p39_zeta->teams()->attach($p39_des->id);

$p39_at('10:04:00');
Project::create([
    'workspace_id' => $p39_workspace->id, 'name' => 'Old', 'slug' => 'old', 'creator_user_id' => $p39_a['user']->id, 'color' => '#a855f7',
])->delete();

$p39_platform = Project::query()->withoutGlobalScopes()->where('workspace_id', $p39_workspace->id)->where('slug', 'platform')->firstOrFail();
$p39_alpha = App\Modules\Projects\Models\ProjectMilestone::query()->where('project_id', $p39_platform->id)->firstOrFail();
$p39_new = static function (int $number, string $title, string $state, array $extra) use ($p39_workspace, $p39_team, $p39_a, $p39_state): void {
    Issue::create($extra + [
        'workspace_id' => $p39_workspace->id, 'team_id' => $p39_team->id, 'number' => $number, 'title' => $title,
        'workflow_state_id' => $p39_state($p39_team, $state)->id, 'creator_user_id' => $p39_a['user']->id,
    ]);
};
$p39_at('10:05:00');
$p39_new(4, 'Todo in Alpha', 'Todo', ['project_id' => $p39_platform->id, 'project_milestone_id' => $p39_alpha->id]);
$p39_new(5, 'Done in Alpha', 'Done', ['project_id' => $p39_platform->id, 'project_milestone_id' => $p39_alpha->id, 'completed_at' => Carbon::now()]);
$p39_new(6, 'Archived and done', 'Done', ['project_id' => $p39_platform->id, 'project_milestone_id' => $p39_alpha->id, 'completed_at' => Carbon::now(), 'archived_at' => Carbon::now()]);
$p39_team->update(['issue_counter' => 6]);

$p39_at('10:06:00');
App\Modules\Projects\Models\ProjectMember::create(['project_id' => $p39_platform->id, 'user_id' => $p39_cleo->id, 'role' => 'contributor']);

$p39_at('10:07:00');
$p39_roadmap = App\Modules\Initiatives\Models\Initiative::create([
    'workspace_id' => $p39_workspace->id, 'name' => 'Roadmap', 'slug' => 'roadmap', 'state' => 'active', 'target_date' => '2026-12-31',
]);
$p39_roadmap->projects()->attach($p39_platform->id, ['sort_order' => 0]);
$p39_at('10:08:00');
$p39_later = App\Modules\Initiatives\Models\Initiative::create([
    'workspace_id' => $p39_workspace->id, 'name' => 'Later', 'slug' => 'later', 'state' => 'planned',
]);
$p39_later->projects()->attach($p39_platform->id, ['sort_order' => 0]);

app()->forgetInstance('current.workspace');
$p39_at('12:00:00');

$p39_users = ['user_a' => $p39_a['user'], 'user_b' => $p39_b['user'], 'user_c' => $p39_cleo, 'user_d' => $p39_dan];
$p39_beta = 'p39-beta-works';
$p39_alphaSlug = 'p39-alpha-lab';

// --- Reading the effects back. ---
$p39_email = static fn (?int $id): ?string => $id === null ? null : DB::table('users')->where('id', $id)->value('email');
$p39_blind = static function (mixed $value) use (&$p39_blind): mixed {
    if (! is_array($value)) {
        return $value;
    }
    $out = [];
    foreach ($value as $key => $item) {
        $out[$key] = is_int($item) && is_string($key) && ($key === 'id' || str_ends_with($key, '_id')) ? '<id>' : $p39_blind($item);
    }

    return $out;
};
$p39_iso = static fn ($date): ?string => $date === null ? null : Carbon::parse($date, 'UTC')->utc()->format('Y-m-d\TH:i:s\Z');
$p39_slugs = []; // created name => slug
// The core dataset's projects are in this database too: count and look up only this world's.
$p39_workspaceIds = [$p39_a['workspace']->id, $p39_b['workspace']->id];
$p39_projects = static fn () => DB::table('projects')->whereIn('workspace_id', $p39_workspaceIds);
$p39_snap = static function (?int $projectId) use ($p39_email, $p39_blind, $p39_iso, $p39_projects): array {
    $planType = (new Project)->getMorphClass();
    $ids = $p39_projects()->pluck('id')->all();
    $counts = [
        'projects' => count($ids),
        'project_teams' => DB::table('project_teams')->whereIn('project_id', $ids)->count(),
        'project_milestones' => DB::table('project_milestones')->whereIn('project_id', $ids)->count(),
        'project_activities' => DB::table('project_activities')->whereIn('project_id', $ids)->count(),
        'plans' => DB::table('plans')->where('planable_type', $planType)->whereIn('planable_id', $ids)->count(),
    ];
    $row = $projectId === null ? null : DB::table('projects')->where('id', $projectId)->first();
    if ($row === null) {
        return ['counts' => $counts, 'project' => null];
    }

    return ['counts' => $counts, 'project' => [
        'name' => $row->name,
        'slug' => $row->slug,
        'description' => $row->description,
        'state' => $row->state,
        'priority' => (int) $row->priority,
        'lead' => $p39_email($row->lead_user_id),
        'creator' => $p39_email($row->creator_user_id),
        'start_date' => $row->start_date,
        'target_date' => $row->target_date,
        'color' => $row->color,
        'icon' => $row->icon,
        'sort_order' => (int) $row->sort_order,
        'completed_at' => $p39_iso($row->completed_at),
        'deleted' => $row->deleted_at !== null,
        'teams' => DB::table('project_teams')->join('teams', 'teams.id', '=', 'project_teams.team_id')
            ->where('project_teams.project_id', $row->id)->orderBy('teams.key')->pluck('teams.key')->all(),
        'milestones' => DB::table('project_milestones')->where('project_id', $row->id)->orderBy('id')->get()
            ->map(fn ($m): array => [$m->name, $m->description, $m->target_date, (int) $m->sort_order, $p39_iso($m->completed_at)])->all(),
        'activities' => DB::table('project_activities')->where('project_id', $row->id)->orderBy('id')->get()
            ->map(fn ($a): array => [
                'kind' => $a->kind,
                'payload' => $a->payload === null ? null : $p39_blind(json_decode($a->payload, true)),
                'actor' => $p39_email($a->actor_user_id),
            ])->all(),
        'plans' => DB::table('plans')->where('planable_type', $planType)->where('planable_id', $row->id)->orderBy('id')->get()
            ->map(fn ($p): array => [
                'version' => (int) $p->version,
                'current' => (bool) $p->is_current,
                'format' => $p->format,
                'libs' => $p->libs === null ? null : json_decode($p->libs, true),
                'content' => $p->content,
                'by' => $p39_email($p->created_by_user_id),
            ])->all(),
    ]];
};

// --- Running cases. ---
// The order of a project's teams is whatever order MySQL joins them in: it differs from one run to the
// next (the same project listed under two filters), so the fixture keeps them sorted.
$p39_sortTeams = static function (object $response, string $tool): void {
    if (! in_array($tool, ['projects-list', 'projects-get'], true) || ! empty($response->isError)) {
        return;
    }
    $item = $response->content[0];
    $data = json_decode($item->text, false);
    if (! is_object($data)) {
        return;
    }
    foreach ($tool === 'projects-list' ? $data->projects : [$data] as $project) {
        sort($project->teams);
    }
    $item->text = json_encode($data, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE);
};

$p39_entries = [];
$p39_run = static function (array $cases) use (&$p39_entries, &$p39_slugs, $kernel, $p39_users, $p39_snap, $p39_projects, $p39_sortTeams): void {
    foreach ($cases as [$name, $tool, $as, $arguments]) {
        $reply = mcp($kernel, $p39_users[$as], 'tools/call', ['name' => $tool, 'arguments' => (object) $arguments], 100 + count($p39_entries));
        $response = isset($reply->result)
            ? normalize_mcp_result($reply->result, 'root')
            : (object) ['error' => normalize_document($reply->error, 'root')];
        $p39_sortTeams($response, $tool);

        // The project the case touched: the one it names, or the newest of that name.
        $target = null;
        if ($tool === 'projects-create' && is_string($arguments['name'] ?? null)) {
            $target = $p39_projects()->where('name', $arguments['name'])->orderByDesc('id')->value('id');
            $created = isset($reply->result) && empty($reply->result->isError) ? json_decode((string) $reply->result->content[0]->text, true)['slug'] ?? null : null;
            if ($created !== null) {
                $key = $arguments['name'];
                for ($n = 2; isset($p39_slugs[$key]); $n++) {
                    $key = $arguments['name'].'#'.$n;
                }
                $p39_slugs[$key] = $created;
            }
        } elseif (is_string($arguments['slug'] ?? $arguments['project_slug'] ?? null)) {
            $target = $p39_projects()->where('slug', $arguments['slug'] ?? $arguments['project_slug'])->value('id');
        }
        $p39_entries[] = [
            'name' => $name, 'tool' => $tool, 'as' => $as,
            'arguments' => $arguments === [] ? new stdClass : $arguments,
            'response' => $response,
            'effects' => $p39_snap($target === null ? null : (int) $target),
        ];
    }
};
$p39_slug = static function (string $name) use (&$p39_slugs): string {
    return $p39_slugs[$name] ?? throw new RuntimeException("no project created as {$name}");
};
$p39_long = str_repeat('é', 4001);

// 1. Reads over the world.
$p39_run([
    ['projects_list_no_filters', 'projects-list', 'user_a', []],
    ['projects_list_no_filters_user_b', 'projects-list', 'user_b', []],
    ['projects_list_team_eng', 'projects-list', 'user_a', ['team' => 'ENG']],
    ['projects_list_team_des_lowercase', 'projects-list', 'user_a', ['team' => 'des']],
    ['projects_list_team_unknown_is_no_filter', 'projects-list', 'user_a', ['team' => 'ZZZ']],
    ['projects_list_team_of_the_other_workspace_is_no_filter', 'projects-list', 'user_a', ['team' => 'OPS']],
    ['projects_list_team_zero_is_no_filter', 'projects-list', 'user_a', ['team' => '0']],
    ['projects_list_team_too_long', 'projects-list', 'user_a', ['team' => str_repeat('k', 17)]],
    ['projects_list_status_paused', 'projects-list', 'user_a', ['status' => 'paused']],
    ['projects_list_status_started_matches_nothing', 'projects-list', 'user_a', ['status' => 'started']],
    ['projects_list_status_invalid', 'projects-list', 'user_a', ['status' => 'done']],
    ['projects_list_lead_me', 'projects-list', 'user_a', ['lead' => 'me']],
    ['projects_list_lead_me_without_projects', 'projects-list', 'user_c', ['lead' => 'me']],
    ['projects_list_lead_email', 'projects-list', 'user_a', ['lead' => 'p39-ada@example.test']],
    ['projects_list_lead_member_without_projects', 'projects-list', 'user_a', ['lead' => 'p39-dan@example.test']],
    ['projects_list_lead_not_a_member', 'projects-list', 'user_a', ['lead' => 'p39-ben@example.test']],
    ['projects_list_lead_unknown_email', 'projects-list', 'user_a', ['lead' => 'nobody@example.test']],
    ['projects_list_lead_unknown_id', 'projects-list', 'user_a', ['lead' => '999999']],
    ['projects_list_lead_zero', 'projects-list', 'user_a', ['lead' => '0']],
    ['projects_list_lead_blank_is_no_filter', 'projects-list', 'user_a', ['lead' => '  ']],
    ['projects_list_lead_too_long', 'projects-list', 'user_a', ['lead' => str_repeat('l', 256)]],
    ['projects_list_limit_1', 'projects-list', 'user_a', ['limit' => 1]],
    ['projects_list_limit_string', 'projects-list', 'user_a', ['limit' => '1']],
    ['projects_list_limit_100', 'projects-list', 'user_a', ['limit' => 100]],
    ['projects_list_limit_0', 'projects-list', 'user_a', ['limit' => 0]],
    ['projects_list_limit_101', 'projects-list', 'user_a', ['limit' => 101]],
    ['projects_list_limit_not_an_integer', 'projects-list', 'user_a', ['limit' => 'ten']],
    ['projects_list_limit_float', 'projects-list', 'user_a', ['limit' => 1.5]],
    ['projects_list_validation_errors', 'projects-list', 'user_a', ['team' => str_repeat('k', 17), 'status' => 'done', 'limit' => 0]],
    ['projects_list_workspace_slug', 'projects-list', 'user_b', ['workspace_slug' => $p39_beta]],
    ['projects_list_foreign_workspace_slug', 'projects-list', 'user_a', ['workspace_slug' => $p39_beta]],
    ['projects_list_unknown_workspace_slug', 'projects-list', 'user_a', ['workspace_slug' => 'nowhere']],
    ['projects_get_platform', 'projects-get', 'user_a', ['slug' => 'platform']],
    ['projects_get_without_initiative', 'projects-get', 'user_a', ['slug' => 'zeta']],
    ['projects_get_user_b', 'projects-get', 'user_b', ['slug' => 'rollout']],
    ['projects_get_explicit_workspace', 'projects-get', 'user_b', ['slug' => 'rollout', 'workspace_slug' => $p39_beta]],
    ['projects_get_unknown_slug', 'projects-get', 'user_a', ['slug' => 'nowhere']],
    ['projects_get_slug_of_the_other_workspace', 'projects-get', 'user_a', ['slug' => 'rollout']],
    ['projects_get_trashed_project', 'projects-get', 'user_a', ['slug' => 'old']],
    ['projects_get_foreign_workspace_slug', 'projects-get', 'user_a', ['slug' => 'rollout', 'workspace_slug' => $p39_beta]],
    ['projects_get_missing_slug', 'projects-get', 'user_a', []],
    ['projects_get_slug_200', 'projects-get', 'user_a', ['slug' => str_repeat('s', 200)]],
    ['projects_get_slug_201', 'projects-get', 'user_a', ['slug' => str_repeat('s', 201)]],
    ['projects_get_slug_not_a_string', 'projects-get', 'user_a', ['slug' => 5]],
]);

// 2. projects-create.
$p39_plan = ['plan_content' => '# Plan', 'plan_format' => 'md'];
$p39_gate = ['goal' => 'Ship it.', 'scope' => 'In: the thing. Out: the rest.'];
$p39_run([
    ['projects_create_minimal', 'projects-create', 'user_a', ['name' => 'Alpha Launch', 'team_keys' => ['ENG']] + $p39_gate + $p39_plan],
    ['projects_create_full', 'projects-create', 'user_a', [
        'name' => 'Full Project', 'team_keys' => ['eng', 'DES', 'NOPE'], 'description' => "  Some context.  ", 'goal' => '  The goal  ', 'scope' => "The scope\nof it",
        'lead' => 'me', 'state' => 'started', 'color' => '#112233', 'icon' => ':rocket:', 'start_date' => '2026-03-01', 'target_date' => '2026-06-30',
        'plan_content' => '<pre class="mermaid">graph TD; A-->B</pre>', 'plan_format' => 'html', 'plan_libs' => ['mermaid', 'chart', 'mermaid'],
    ]],
    ['projects_create_lead_by_email_and_completed', 'projects-create', 'user_a', ['name' => 'Done At Birth', 'team_keys' => ['ENG'], 'lead' => 'p39-cleo@example.test', 'state' => 'completed', 'skip_scrum' => true] + $p39_plan],
    ['projects_create_canceled', 'projects-create', 'user_a', ['name' => 'Canceled At Birth', 'team_keys' => ['ENG'], 'state' => 'canceled', 'skip_scrum' => true] + $p39_plan],
    ['projects_create_skip_scrum', 'projects-create', 'user_a', ['name' => 'No Scrum', 'team_keys' => ['ENG'], 'skip_scrum' => true] + $p39_plan],
    ['projects_create_skip_scrum_string_one', 'projects-create', 'user_a', ['name' => 'Scrum One', 'team_keys' => ['ENG'], 'skip_scrum' => '1'] + $p39_plan],
    ['projects_create_skip_scrum_with_goal_only_renders_it', 'projects-create', 'user_a', ['name' => 'Goal Only', 'team_keys' => ['ENG'], 'skip_scrum' => true, 'goal' => 'Only the goal'] + $p39_plan],
    ['projects_create_skip_plan', 'projects-create', 'user_a', ['name' => 'No Plan', 'team_keys' => ['ENG'], 'skip_plan' => true] + $p39_gate],
    ['projects_create_skip_plan_with_a_plan_still_attaches_it', 'projects-create', 'user_a', ['name' => 'Both', 'team_keys' => ['ENG'], 'skip_plan' => true] + $p39_gate + $p39_plan],
    ['projects_create_skip_both', 'projects-create', 'user_a', ['name' => 'Bare', 'team_keys' => ['ENG'], 'skip_scrum' => true, 'skip_plan' => true]],
    ['projects_create_description_goal_scope', 'projects-create', 'user_a', ['name' => 'Everything', 'team_keys' => ['ENG'], 'description' => 'Existing context paragraph.', 'goal' => 'Cut drop-off from 40% to 15%.', 'scope' => 'In: checkout. Out: payments.', 'skip_plan' => true]],
    ['projects_create_goal_and_scope_without_description', 'projects-create', 'user_a', ['name' => 'Scrum Only', 'team_keys' => ['ENG'], 'goal' => 'A measurable outcome.', 'scope' => 'In: one thing.', 'skip_plan' => true]],
    ['projects_create_blank_description_is_dropped', 'projects-create', 'user_a', ['name' => 'Blank Description', 'team_keys' => ['ENG'], 'description' => "  \n ", 'skip_scrum' => true, 'skip_plan' => true]],
    ['projects_create_scrum_gate_none', 'projects-create', 'user_a', ['name' => 'Gate None', 'team_keys' => ['ENG']] + $p39_plan],
    ['projects_create_scrum_gate_goal_only', 'projects-create', 'user_a', ['name' => 'Gate Goal', 'team_keys' => ['ENG'], 'goal' => 'Ship onboarding'] + $p39_plan],
    ['projects_create_scrum_gate_scope_only', 'projects-create', 'user_a', ['name' => 'Gate Scope', 'team_keys' => ['ENG'], 'scope' => 'In: x'] + $p39_plan],
    ['projects_create_scrum_gate_blank_goal', 'projects-create', 'user_a', ['name' => 'Gate Blank', 'team_keys' => ['ENG'], 'goal' => '   ', 'scope' => 'In: the API.'] + $p39_plan],
    ['projects_create_scrum_gate_before_the_plan_check', 'projects-create', 'user_a', ['name' => 'Gate First', 'team_keys' => ['ENG']]],
    ['projects_create_plan_missing', 'projects-create', 'user_a', ['name' => 'No Plan Given', 'team_keys' => ['ENG']] + $p39_gate],
    ['projects_create_plan_empty', 'projects-create', 'user_a', ['name' => 'Empty Plan', 'team_keys' => ['ENG'], 'plan_content' => ''] + $p39_gate],
    ['projects_create_plan_blank_is_kept', 'projects-create', 'user_a', ['name' => 'Blank Plan', 'team_keys' => ['ENG'], 'plan_content' => '  '] + $p39_gate],
    ['projects_create_plan_format_defaults_to_md', 'projects-create', 'user_a', ['name' => 'Default Format', 'team_keys' => ['ENG'], 'plan_content' => 'body', 'skip_scrum' => true]],
    ['projects_create_plan_format_invalid', 'projects-create', 'user_a', ['name' => 'Bad Format', 'team_keys' => ['ENG'], 'plan_content' => 'x', 'plan_format' => 'pdf'] + $p39_gate],
    ['projects_create_plan_libs_with_md', 'projects-create', 'user_a', ['name' => 'Libs Md', 'team_keys' => ['ENG'], 'plan_content' => 'x', 'plan_format' => 'md', 'plan_libs' => ['mermaid']] + $p39_gate],
    ['projects_create_plan_libs_without_format', 'projects-create', 'user_a', ['name' => 'Libs No Format', 'team_keys' => ['ENG'], 'plan_content' => 'x', 'plan_libs' => ['mermaid']] + $p39_gate],
    ['projects_create_plan_libs_unknown', 'projects-create', 'user_a', ['name' => 'Libs Unknown', 'team_keys' => ['ENG'], 'plan_content' => 'x', 'plan_format' => 'html', 'plan_libs' => ['d3']] + $p39_gate],
    ['projects_create_plan_libs_empty_html', 'projects-create', 'user_a', ['name' => 'Libs Empty', 'team_keys' => ['ENG'], 'plan_content' => '<p>x</p>', 'plan_format' => 'html', 'plan_libs' => []] + $p39_gate],
    ['projects_create_team_keys_empty', 'projects-create', 'user_a', ['name' => 'No Keys', 'team_keys' => []] + $p39_gate + $p39_plan],
    ['projects_create_team_keys_missing', 'projects-create', 'user_a', ['name' => 'No Keys'] + $p39_gate + $p39_plan],
    ['projects_create_team_keys_not_an_array', 'projects-create', 'user_a', ['name' => 'Keys String', 'team_keys' => 'ENG'] + $p39_gate + $p39_plan],
    ['projects_create_team_key_too_long', 'projects-create', 'user_a', ['name' => 'Long Key', 'team_keys' => [str_repeat('k', 17)]] + $p39_gate + $p39_plan],
    ['projects_create_team_key_not_a_string', 'projects-create', 'user_a', ['name' => 'Int Key', 'team_keys' => [5]] + $p39_gate + $p39_plan],
    ['projects_create_unknown_team_keys', 'projects-create', 'user_a', ['name' => 'Unknown Teams', 'team_keys' => ['NOPE', 'ZZZ']] + $p39_gate + $p39_plan],
    ['projects_create_team_key_of_the_other_workspace', 'projects-create', 'user_a', ['name' => 'Foreign Team', 'team_keys' => ['OPS']] + $p39_gate + $p39_plan],
    ['projects_create_some_unknown_team_keys_are_ignored', 'projects-create', 'user_a', ['name' => 'Some Teams', 'team_keys' => ['NOPE', 'DES', 'DES']] + $p39_gate + $p39_plan],
    ['projects_create_lead_not_a_member', 'projects-create', 'user_a', ['name' => 'Foreign Lead', 'team_keys' => ['ENG'], 'lead' => 'p39-ben@example.test'] + $p39_gate + $p39_plan],
    ['projects_create_lead_unknown_email', 'projects-create', 'user_a', ['name' => 'Unknown Lead', 'team_keys' => ['ENG'], 'lead' => 'nobody@example.test'] + $p39_gate + $p39_plan],
    ['projects_create_lead_unknown_id', 'projects-create', 'user_a', ['name' => 'Id Lead', 'team_keys' => ['ENG'], 'lead' => '999999'] + $p39_gate + $p39_plan],
    ['projects_create_lead_blank', 'projects-create', 'user_a', ['name' => 'Blank Lead', 'team_keys' => ['ENG'], 'lead' => ' '] + $p39_gate + $p39_plan],
    ['projects_create_state_invalid', 'projects-create', 'user_a', ['name' => 'Bad State', 'team_keys' => ['ENG'], 'state' => 'done'] + $p39_gate + $p39_plan],
    ['projects_create_state_blank_is_a_failure_in_php', 'projects-create', 'user_a', ['name' => 'Blank State', 'team_keys' => ['ENG'], 'state' => '', 'skip_scrum' => true, 'skip_plan' => true]],
    ['projects_create_color_9', 'projects-create', 'user_a', ['name' => 'Color Nine', 'team_keys' => ['ENG'], 'color' => '#12345678', 'skip_scrum' => true, 'skip_plan' => true]],
    ['projects_create_color_10_is_a_failure_in_php', 'projects-create', 'user_a', ['name' => 'Color Ten', 'team_keys' => ['ENG'], 'color' => '#123456789', 'skip_scrum' => true, 'skip_plan' => true]],
    ['projects_create_color_33', 'projects-create', 'user_a', ['name' => 'Color Long', 'team_keys' => ['ENG'], 'color' => str_repeat('c', 33), 'skip_scrum' => true, 'skip_plan' => true]],
    ['projects_create_icon_64', 'projects-create', 'user_a', ['name' => 'Icon 64', 'team_keys' => ['ENG'], 'icon' => str_repeat('i', 64), 'skip_scrum' => true, 'skip_plan' => true]],
    ['projects_create_icon_65', 'projects-create', 'user_a', ['name' => 'Icon 65', 'team_keys' => ['ENG'], 'icon' => str_repeat('i', 65), 'skip_scrum' => true, 'skip_plan' => true]],
    ['projects_create_start_date_invalid', 'projects-create', 'user_a', ['name' => 'Bad Date', 'team_keys' => ['ENG'], 'start_date' => 'someday'] + $p39_gate + $p39_plan],
    ['projects_create_dates_out_of_order_are_kept', 'projects-create', 'user_a', ['name' => 'Backwards', 'team_keys' => ['ENG'], 'start_date' => '2026-09-01', 'target_date' => '2026-01-01', 'skip_scrum' => true, 'skip_plan' => true]],
    ['projects_create_blank_start_date_is_a_failure_in_php', 'projects-create', 'user_a', ['name' => 'Blank Date', 'team_keys' => ['ENG'], 'start_date' => '', 'skip_scrum' => true, 'skip_plan' => true]],
    ['projects_create_name_missing', 'projects-create', 'user_a', ['team_keys' => ['ENG']] + $p39_gate + $p39_plan],
    ['projects_create_name_200', 'projects-create', 'user_a', ['name' => str_repeat('n', 200), 'team_keys' => ['ENG'], 'skip_scrum' => true, 'skip_plan' => true]],
    ['projects_create_name_201', 'projects-create', 'user_a', ['name' => str_repeat('n', 201), 'team_keys' => ['ENG']] + $p39_gate + $p39_plan],
    ['projects_create_name_not_a_string', 'projects-create', 'user_a', ['name' => ['a'], 'team_keys' => ['ENG']] + $p39_gate + $p39_plan],
    ['projects_create_name_with_symbols_only', 'projects-create', 'user_a', ['name' => '!!!', 'team_keys' => ['ENG'], 'skip_scrum' => true, 'skip_plan' => true]],
    ['projects_create_name_with_accents', 'projects-create', 'user_a', ['name' => 'Año Nuevo Ünï', 'team_keys' => ['ENG'], 'skip_scrum' => true, 'skip_plan' => true]],
    ['projects_create_same_slug_stem_twice', 'projects-create', 'user_a', ['name' => 'Alpha-Launch', 'team_keys' => ['ENG'], 'skip_scrum' => true, 'skip_plan' => true]],
    ['projects_create_validation_errors', 'projects-create', 'user_a', ['name' => str_repeat('n', 201), 'team_keys' => [], 'state' => 'done', 'color' => str_repeat('c', 33), 'plan_format' => 'pdf', 'skip_plan' => 'maybe', 'skip_scrum' => 'maybe']],
    ['projects_create_as_member', 'projects-create', 'user_c', ['name' => 'By A Member', 'team_keys' => ['ENG'], 'skip_scrum' => true, 'skip_plan' => true]],
    ['projects_create_as_guest', 'projects-create', 'user_d', ['name' => 'By A Guest', 'team_keys' => ['ENG'], 'skip_scrum' => true, 'skip_plan' => true]],
    ['projects_create_explicit_workspace', 'projects-create', 'user_b', ['name' => 'Beta Project', 'team_keys' => ['OPS'], 'workspace_slug' => $p39_beta, 'skip_scrum' => true, 'skip_plan' => true]],
    ['projects_create_foreign_workspace_slug', 'projects-create', 'user_a', ['name' => 'Cross Write', 'team_keys' => ['OPS'], 'workspace_slug' => $p39_beta] + $p39_gate + $p39_plan],
    ['projects_create_unknown_workspace_slug', 'projects-create', 'user_a', ['name' => 'Nowhere', 'team_keys' => ['ENG'], 'workspace_slug' => 'nowhere'] + $p39_gate + $p39_plan],
    ['projects_create_description_4001_characters', 'projects-create', 'user_a', ['name' => 'Long Description', 'team_keys' => ['ENG'], 'description' => $p39_long, 'skip_scrum' => true, 'skip_plan' => true]],
]);

// 3. Reads after the creates: the created projects as the tools show them.
$p39_alphaLaunch = $p39_slug('Alpha Launch');
$p39_full = $p39_slug('Full Project');
$p39_run([
    ['projects_get_created_minimal', 'projects-get', 'user_a', ['slug' => $p39_alphaLaunch]],
    ['projects_get_created_full', 'projects-get', 'user_a', ['slug' => $p39_full]],
    ['projects_get_created_without_a_plan', 'projects-get', 'user_a', ['slug' => $p39_slug('No Plan')]],
    ['projects_get_description_over_4000_is_cut', 'projects-get', 'user_a', ['slug' => $p39_slug('Long Description')]],
    ['projects_get_created_in_the_other_workspace', 'projects-get', 'user_b', ['slug' => $p39_slug('Beta Project')]],
    ['projects_list_after_creates', 'projects-list', 'user_a', ['limit' => 100]],
    ['projects_list_after_creates_status_completed', 'projects-list', 'user_a', ['status' => 'completed']],
    ['projects_list_after_creates_team_des', 'projects-list', 'user_a', ['team' => 'DES']],
    ['projects_list_after_creates_user_b', 'projects-list', 'user_b', []],
]);

// 4. projects-update.
$p39_skip = ['skip_plan' => true];
$p39_run([
    ['projects_update_rename_with_a_plan', 'projects-update', 'user_a', ['slug' => 'zeta', 'name' => 'Zeta Renamed', 'plan_content' => 'first plan', 'plan_format' => 'md']],
    ['projects_update_second_plan_version', 'projects-update', 'user_a', ['slug' => 'zeta', 'plan_content' => '<p>second</p>', 'plan_format' => 'html', 'plan_libs' => ['chart', 'chart']]],
    ['projects_get_after_two_plans', 'projects-get', 'user_a', ['slug' => 'zeta']],
    ['projects_update_every_plain_field', 'projects-update', 'user_a', ['slug' => 'zeta', 'name' => 'Zeta Again', 'description' => 'Fresh text', 'color' => '#abcdef', 'icon' => ':star:', 'start_date' => '2026-02-01', 'target_date' => '2026-09-01'] + $p39_skip],
    ['projects_update_clear_nullable_fields', 'projects-update', 'user_a', ['slug' => 'zeta', 'description' => null, 'icon' => null, 'start_date' => null, 'target_date' => null] + $p39_skip],
    ['projects_update_fields_are_listed_even_when_unchanged', 'projects-update', 'user_a', ['slug' => 'zeta', 'name' => 'Zeta Again', 'color' => '#abcdef'] + $p39_skip],
    ['projects_update_nothing_with_skip_plan', 'projects-update', 'user_a', ['slug' => 'zeta'] + $p39_skip],
    ['projects_update_state_completed', 'projects-update', 'user_a', ['slug' => 'zeta', 'state' => 'completed'] + $p39_skip],
    ['projects_update_state_completed_again_stamps_again', 'projects-update', 'user_a', ['slug' => 'zeta', 'state' => 'completed'] + $p39_skip],
    ['projects_update_state_started_clears_the_stamp', 'projects-update', 'user_a', ['slug' => 'zeta', 'state' => 'started'] + $p39_skip],
    ['projects_update_state_started_with_no_stamp', 'projects-update', 'user_a', ['slug' => 'zeta', 'state' => 'planned'] + $p39_skip],
    ['projects_update_state_completed_then_canceled', 'projects-update', 'user_a', ['slug' => 'zeta', 'state' => 'completed'] + $p39_skip],
    ['projects_update_state_canceled_clears_the_stamp', 'projects-update', 'user_a', ['slug' => 'zeta', 'state' => 'canceled'] + $p39_skip],
    ['projects_update_state_canceled_without_a_stamp_stays_null', 'projects-update', 'user_a', ['slug' => 'zeta', 'state' => 'canceled'] + $p39_skip],
    ['projects_update_state_invalid', 'projects-update', 'user_a', ['slug' => 'zeta', 'state' => 'done'] + $p39_skip],
    ['projects_update_state_null_is_a_failure_in_php', 'projects-update', 'user_a', ['slug' => 'zeta', 'state' => null] + $p39_skip],
    ['projects_update_state_blank_is_a_failure_in_php', 'projects-update', 'user_a', ['slug' => 'zeta', 'state' => ''] + $p39_skip],
    ['projects_update_color_null_is_a_failure_in_php', 'projects-update', 'user_a', ['slug' => 'zeta', 'color' => null] + $p39_skip],
    ['projects_update_color_blank_is_kept', 'projects-update', 'user_a', ['slug' => 'zeta', 'color' => ''] + $p39_skip],
    ['projects_update_color_9', 'projects-update', 'user_a', ['slug' => 'zeta', 'color' => '#12345678'] + $p39_skip],
    ['projects_update_color_10_is_a_failure_in_php', 'projects-update', 'user_a', ['slug' => 'zeta', 'color' => '#123456789'] + $p39_skip],
    ['projects_update_color_33', 'projects-update', 'user_a', ['slug' => 'zeta', 'color' => str_repeat('c', 33)] + $p39_skip],
    ['projects_update_name_null', 'projects-update', 'user_a', ['slug' => 'zeta', 'name' => null] + $p39_skip],
    ['projects_update_name_blank', 'projects-update', 'user_a', ['slug' => 'zeta', 'name' => ''] + $p39_skip],
    ['projects_update_name_201', 'projects-update', 'user_a', ['slug' => 'zeta', 'name' => str_repeat('n', 201)] + $p39_skip],
    ['projects_update_lead_me', 'projects-update', 'user_a', ['slug' => 'zeta', 'lead' => 'me'] + $p39_skip],
    ['projects_update_lead_email', 'projects-update', 'user_a', ['slug' => 'zeta', 'lead' => 'p39-cleo@example.test'] + $p39_skip],
    ['projects_update_lead_null_clears_it', 'projects-update', 'user_a', ['slug' => 'zeta', 'lead' => null] + $p39_skip],
    ['projects_update_lead_other_member', 'projects-update', 'user_a', ['slug' => 'zeta', 'lead' => 'p39-dan@example.test'] + $p39_skip],
    ['projects_update_lead_blank', 'projects-update', 'user_a', ['slug' => 'zeta', 'lead' => ' '] + $p39_skip],
    ['projects_update_lead_not_a_member', 'projects-update', 'user_a', ['slug' => 'zeta', 'name' => 'Not Saved', 'lead' => 'p39-ben@example.test'] + $p39_skip],
    ['projects_update_lead_unknown', 'projects-update', 'user_a', ['slug' => 'zeta', 'lead' => 'nobody@example.test'] + $p39_skip],
    ['projects_update_start_date_invalid', 'projects-update', 'user_a', ['slug' => 'zeta', 'start_date' => 'someday'] + $p39_skip],
    ['projects_update_blank_target_date_is_a_failure_in_php', 'projects-update', 'user_a', ['slug' => 'zeta', 'target_date' => ''] + $p39_skip],
    ['projects_update_plan_missing', 'projects-update', 'user_a', ['slug' => 'zeta', 'name' => 'Not Saved']],
    ['projects_update_plan_empty', 'projects-update', 'user_a', ['slug' => 'zeta', 'plan_content' => '']],
    ['projects_update_plan_null', 'projects-update', 'user_a', ['slug' => 'zeta', 'plan_content' => null]],
    ['projects_update_plan_libs_with_md', 'projects-update', 'user_a', ['slug' => 'zeta', 'plan_content' => 'x', 'plan_format' => 'md', 'plan_libs' => ['mermaid']]],
    ['projects_update_plan_libs_unknown', 'projects-update', 'user_a', ['slug' => 'zeta', 'plan_content' => 'x', 'plan_format' => 'html', 'plan_libs' => ['d3']]],
    ['projects_update_plan_format_invalid', 'projects-update', 'user_a', ['slug' => 'zeta', 'plan_content' => 'x', 'plan_format' => 'pdf']],
    ['projects_update_skip_plan_is_not_a_boolean', 'projects-update', 'user_a', ['slug' => 'zeta', 'skip_plan' => 'maybe']],
    ['projects_update_unknown_slug_with_a_plan', 'projects-update', 'user_a', ['slug' => 'nowhere', 'plan_content' => 'x']],
    ['projects_update_unknown_slug_without_a_plan', 'projects-update', 'user_a', ['slug' => 'nowhere']],
    ['projects_update_unknown_slug_with_skip_plan', 'projects-update', 'user_a', ['slug' => 'nowhere'] + $p39_skip],
    ['projects_update_trashed_project', 'projects-update', 'user_a', ['slug' => 'old', 'name' => 'Revived'] + $p39_skip],
    ['projects_update_slug_of_the_other_workspace', 'projects-update', 'user_a', ['slug' => 'rollout', 'name' => 'Hijacked'] + $p39_skip],
    ['projects_update_foreign_workspace_slug', 'projects-update', 'user_a', ['slug' => 'rollout', 'name' => 'Hijacked', 'workspace_slug' => $p39_beta] + $p39_skip],
    ['projects_update_explicit_workspace', 'projects-update', 'user_b', ['slug' => 'rollout', 'name' => 'Rollout Renamed', 'workspace_slug' => $p39_beta] + $p39_skip],
    ['projects_update_missing_slug', 'projects-update', 'user_a', ['name' => 'x'] + $p39_skip],
    ['projects_update_validation_errors', 'projects-update', 'user_a', ['slug' => str_repeat('s', 201), 'name' => '', 'state' => 'done', 'color' => str_repeat('c', 33), 'plan_format' => 'pdf', 'skip_plan' => 'maybe']],
    ['projects_update_as_member', 'projects-update', 'user_c', ['slug' => 'platform', 'name' => 'Platform By Member'] + $p39_skip],
    ['projects_update_as_guest', 'projects-update', 'user_d', ['slug' => 'platform', 'description' => 'By a guest'] + $p39_skip],
    ['projects_update_a_created_project', 'projects-update', 'user_a', ['slug' => $p39_full, 'state' => 'completed', 'description' => 'Rewritten', 'plan_content' => 'v2', 'plan_format' => 'md']],
    ['projects_update_slug_is_never_changed', 'projects-update', 'user_a', ['slug' => 'platform', 'creator' => 'p39-ben@example.test'] + $p39_skip],
]);

// 5. projects-add-milestone.
$p39_run([
    ['projects_add_milestone_minimal', 'projects-add-milestone', 'user_a', ['project_slug' => 'platform', 'name' => 'Beta']],
    ['projects_add_milestone_full', 'projects-add-milestone', 'user_a', ['project_slug' => 'platform', 'name' => 'Gamma', 'description' => 'Third checkpoint', 'target_date' => '2026-09-30', 'sort_order' => 5]],
    ['projects_add_milestone_sort_order_zero', 'projects-add-milestone', 'user_a', ['project_slug' => 'platform', 'name' => 'Delta', 'sort_order' => 0]],
    ['projects_add_milestone_sort_order_string', 'projects-add-milestone', 'user_a', ['project_slug' => 'platform', 'name' => 'Epsilon', 'sort_order' => '3']],
    ['projects_add_milestone_sort_order_max', 'projects-add-milestone', 'user_a', ['project_slug' => 'platform', 'name' => 'Zeta Max', 'sort_order' => 4294967295]],
    ['projects_add_milestone_sort_order_over_the_column_is_a_failure_in_php', 'projects-add-milestone', 'user_a', ['project_slug' => 'platform', 'name' => 'Too High', 'sort_order' => 4294967296]],
    ['projects_add_milestone_sort_order_negative', 'projects-add-milestone', 'user_a', ['project_slug' => 'platform', 'name' => 'Negative', 'sort_order' => -1]],
    ['projects_add_milestone_sort_order_not_an_integer', 'projects-add-milestone', 'user_a', ['project_slug' => 'platform', 'name' => 'Words', 'sort_order' => 'x']],
    ['projects_add_milestone_the_same_name_twice', 'projects-add-milestone', 'user_a', ['project_slug' => 'platform', 'name' => 'Beta']],
    ['projects_add_milestone_bad_date', 'projects-add-milestone', 'user_a', ['project_slug' => 'platform', 'name' => 'Bad Date', 'target_date' => 'someday']],
    ['projects_add_milestone_blank_date_is_a_failure_in_php', 'projects-add-milestone', 'user_a', ['project_slug' => 'platform', 'name' => 'Blank Date', 'target_date' => '']],
    ['projects_add_milestone_name_200', 'projects-add-milestone', 'user_a', ['project_slug' => 'platform', 'name' => str_repeat('n', 200)]],
    ['projects_add_milestone_name_201', 'projects-add-milestone', 'user_a', ['project_slug' => 'platform', 'name' => str_repeat('n', 201)]],
    ['projects_add_milestone_name_missing', 'projects-add-milestone', 'user_a', ['project_slug' => 'platform']],
    ['projects_add_milestone_project_missing', 'projects-add-milestone', 'user_a', ['name' => 'Orphan']],
    ['projects_add_milestone_validation_errors', 'projects-add-milestone', 'user_a', ['project_slug' => str_repeat('s', 201), 'name' => '', 'target_date' => 'someday', 'sort_order' => -1]],
    ['projects_add_milestone_unknown_project', 'projects-add-milestone', 'user_a', ['project_slug' => 'nowhere', 'name' => 'Lost']],
    ['projects_add_milestone_project_of_the_other_workspace', 'projects-add-milestone', 'user_a', ['project_slug' => 'rollout', 'name' => 'Hijacked']],
    ['projects_add_milestone_trashed_project', 'projects-add-milestone', 'user_a', ['project_slug' => 'old', 'name' => 'Ghost']],
    ['projects_add_milestone_foreign_workspace_slug', 'projects-add-milestone', 'user_a', ['project_slug' => 'rollout', 'name' => 'Hijacked', 'workspace_slug' => $p39_beta]],
    ['projects_add_milestone_explicit_workspace', 'projects-add-milestone', 'user_b', ['project_slug' => 'rollout', 'name' => 'Beta Milestone', 'workspace_slug' => $p39_beta]],
    ['projects_add_milestone_as_member', 'projects-add-milestone', 'user_c', ['project_slug' => 'zeta', 'name' => 'By Member']],
    ['projects_add_milestone_as_guest', 'projects-add-milestone', 'user_d', ['project_slug' => 'zeta', 'name' => 'By Guest']],
    ['projects_add_milestone_to_a_created_project', 'projects-add-milestone', 'user_a', ['project_slug' => $p39_full, 'name' => 'On Created', 'target_date' => '2026-12-01']],
    ['projects_get_after_milestones', 'projects-get', 'user_a', ['slug' => 'platform']],
    ['projects_get_created_after_milestone', 'projects-get', 'user_a', ['slug' => $p39_full]],
    ['projects_list_at_the_end', 'projects-list', 'user_a', []],
    // The plan the read shows in full is at most 200 KiB (204800 bytes), not 204801.
    ['projects_update_plan_204800_bytes', 'projects-update', 'user_a', ['slug' => 'zeta', 'plan_content' => str_repeat('p', 204800)]],
    ['projects_get_plan_204800_bytes_is_inlined', 'projects-get', 'user_a', ['slug' => 'zeta']],
    ['projects_update_plan_204801_bytes', 'projects-update', 'user_a', ['slug' => 'zeta', 'plan_content' => str_repeat('p', 204801)]],
    ['projects_get_plan_204801_bytes_is_not_inlined', 'projects-get', 'user_a', ['slug' => 'zeta']],
]);

// A run of 1000 or more equal ASCII characters (a plan at the size limit) is written `<run:c:N>`, in
// arguments, answers and effects, so the fixture does not carry the plan twice over.
$p39_squash = static function (string $text): string {
    if (strlen($text) < 1000) {
        return $text;
    }
    $out = '';
    $length = strlen($text);
    for ($i = 0; $i < $length;) {
        $char = $text[$i];
        $run = ord($char) < 128 ? strspn($text, $char, $i) : 1;
        $out .= $run >= 1000 ? "<run:{$char}:{$run}>" : substr($text, $i, $run);
        $i += $run;
    }

    return $out;
};

// A created project's slug is random: write it as a placeholder, in arguments, answers and effects.
$p39_swap = static function (mixed $value) use (&$p39_swap, $p39_slugs, $p39_squash): mixed {
    if (is_array($value)) {
        return array_map($p39_swap, $value);
    }
    if (is_object($value)) {
        $copy = new stdClass;
        foreach (get_object_vars($value) as $key => $item) {
            $copy->{$key} = $p39_swap($item);
        }

        return $copy;
    }
    if (is_string($value)) {
        $value = $p39_squash($value);
        foreach ($p39_slugs as $name => $slug) {
            $value = $value === $slug ? "@slug:{$name}" : str_replace($slug, "<slug:{$name}>", $value);
        }
        // A plan's number is the database's auto-increment: it names no fixture value.
        $value = preg_replace('~/plans/\d+/raw~', '/plans/<plan>/raw', $value);
    }

    return $value;
};
$p39_out = [];
foreach ($p39_entries as $p39_entry) {
    $p39_entry['arguments'] = $p39_swap($p39_entry['arguments']);
    // The placeholder of an argument reads `@slug:`; the one in an answer reads `<slug:`.
    $p39_entry['response'] = $p39_swap($p39_entry['response']);
    $p39_entry['effects'] = $p39_swap($p39_entry['effects']);
    $p39_out[] = $p39_entry;
}
write_fixture($outDir, 'mcp-calls-projects.json', $p39_out);

DB::rollBack();
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow(Carbon::parse('2026-01-15 12:00:00', 'UTC'));
app()->forgetInstance('current.workspace');
