<?php

declare(strict_types=1);

/*
 * Phase 3, Task 3.10: the planning MCP tools `cycles-list`, `cycles-get`, `cycles-create`,
 * `initiatives-list`, `initiatives-create`, `views-list` and `board-overview`, as PHP answers them.
 * Output: mcp-calls-planning.json, one entry per case with the JSON-RPC result and the database
 * effects the case left (`effects`: the cycles of the two workspaces and the initiatives' count, and
 * the initiative the case created).
 *
 * Included by dump-contract.php (see sections/README.md). Every case runs in order on one world:
 * the core dataset's shape (two workspaces seeded by `$seedWorkspace`, `p310-` emails and slugs)
 * plus a member (cleo), a guest (dan), a member of both workspaces (mia) and a person who left
 * Alpha Lab (eve), a Design team with its own states, cycles in every position around the frozen
 * clock, issues of every kind in one cycle, projects, initiatives and views of every scope.
 * `tests/support/planning_world.rs` rebuilds the same world step by step; keep the two in step.
 *
 * A created initiative has a random slug suffix: the fixture writes its slug as `<slug:Name>`
 * (`@slug:Name` when the whole string is the slug).
 */

use App\Modules\Cycles\Models\Cycle;
use App\Modules\Initiatives\Models\Initiative;
use App\Modules\Issues\Models\Issue;
use App\Modules\Projects\Models\Project;
use App\Modules\Teams\Models\Team;
use App\Modules\Teams\Models\WorkflowState;
use App\Modules\Views\Models\IssueView;
use App\Modules\Workspaces\Models\WorkspaceMember;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;

DB::beginTransaction();
$p310_savedTick = $tick;
$tick = 0;
Carbon::setTestNow(Carbon::parse('2026-01-15 09:00:00', 'UTC'));

$p310_a = $seedWorkspace('Ada Example', 'p310-ada@example.test', 'Alpha Lab', 'p310-alpha-lab', 'Engineering', 'ENG', 'backend', 'Platform', 'platform', [
    'Set up CI pipeline', 'Write onboarding guide', 'Fix login redirect',
]);
$p310_b = $seedWorkspace('Ben Example', 'p310-ben@example.test', 'Beta Works', 'p310-beta-works', 'Operations', 'OPS', 'infra', 'Rollout', 'rollout', [
    'Provision staging cluster', 'Document runbooks', 'Rotate API credentials',
]);
app()->forgetInstance('current.workspace');
$tick = $p310_savedTick;

$p310_at = static function (string $time): void {
    Carbon::setTestNow(Carbon::parse("2026-01-15 {$time}", 'UTC'));
};
$p310_workspace = $p310_a['workspace'];
$p310_team = $p310_a['team'];
$p310_state = static fn (Team $team, string $name): WorkflowState => WorkflowState::query()->withoutGlobalScopes()->where('team_id', $team->id)->where('name', $name)->firstOrFail();
$p310_user = static function (string $name, string $email, string $role, $workspace) : App\Models\User {
    $user = new App\Models\User(['name' => $name, 'email' => $email, 'password' => 'password']);
    $user->forceFill(['email_verified_at' => Carbon::now()])->save();
    WorkspaceMember::create(['workspace_id' => $workspace->id, 'user_id' => $user->id, 'role' => $role, 'joined_at' => Carbon::now()]);

    return $user;
};

$p310_at('10:00:00');
$p310_cleo = $p310_user('Cleo Example', 'p310-cleo@example.test', 'member', $p310_workspace);
$p310_at('10:01:00');
$p310_dan = $p310_user('Dan Example', 'p310-dan@example.test', 'guest', $p310_workspace);
$p310_at('10:02:00');
$p310_eve = $p310_user('Eve Example', 'p310-eve@example.test', 'member', $p310_workspace);
$p310_at('10:03:00');
$p310_mia = $p310_user('Mia Example', 'p310-mia@example.test', 'member', $p310_workspace);
WorkspaceMember::create(['workspace_id' => $p310_b['workspace']->id, 'user_id' => $p310_mia->id, 'role' => 'member', 'joined_at' => Carbon::now()]);

// The Design team, with states that tie on position (the id decides) and one out of creation order.
$p310_at('10:04:00');
$p310_des = Team::create(['workspace_id' => $p310_workspace->id, 'name' => 'Design', 'key' => 'DES', 'color' => '#6366f1', 'icon' => 'pen', 'issue_counter' => 0]);
foreach ([['Late', 'started', 1], ['Early', 'backlog', 0], ['Same', 'unstarted', 1], ['Shipped', 'completed', 2]] as [$p310_n, $p310_t, $p310_p]) {
    WorkflowState::create(['team_id' => $p310_des->id, 'name' => $p310_n, 'type' => $p310_t, 'color' => '#101010', 'position' => $p310_p]);
}

// Projects.
$p310_at('10:05:00');
$p310_zeta = Project::create([
    'workspace_id' => $p310_workspace->id, 'name' => 'Zeta', 'slug' => 'zeta', 'state' => 'paused',
    'lead_user_id' => $p310_a['user']->id, 'creator_user_id' => $p310_a['user']->id, 'color' => '#a855f7',
]);
$p310_zeta->teams()->attach([$p310_des->id, $p310_team->id]);
$p310_old = Project::create([
    'workspace_id' => $p310_workspace->id, 'name' => 'Old', 'slug' => 'old', 'creator_user_id' => $p310_a['user']->id, 'color' => '#a855f7',
]);
$p310_old->teams()->attach($p310_team->id);
$p310_platform = Project::query()->withoutGlobalScopes()->where('workspace_id', $p310_workspace->id)->where('slug', 'platform')->firstOrFail();
$p310_alpha = App\Modules\Projects\Models\ProjectMilestone::query()->where('project_id', $p310_platform->id)->firstOrFail();

// Cycles of ENG around the frozen clock (2026-01-15 12:00): number 1 is the dataset's (12th to 26th).
$p310_cycle = static fn (Team $team, int $number, string $name, string $from, string $to, ?string $done, ?string $description = null): Cycle => Cycle::create([
    'team_id' => $team->id, 'number' => $number, 'name' => $name, 'description' => $description,
    'starts_at' => Carbon::parse($from, 'UTC'), 'ends_at' => Carbon::parse($to, 'UTC'),
    'completed_at' => $done === null ? null : Carbon::parse($done, 'UTC'),
]);
$p310_at('10:06:00');
$p310_c2 = $p310_cycle($p310_team, 2, 'Sprint Past', '2025-12-01', '2025-12-14', null, 'Over without being closed.');
$p310_cycle($p310_team, 3, 'Sprint Done', '2025-12-15', '2026-01-11', '2026-01-11 18:00:00');
$p310_c4 = $p310_cycle($p310_team, 4, 'Overlap', '2026-01-14 08:00:00', '2026-01-20', null, 'Starts later than cycle 1, so it is the active one.');
$p310_cycle($p310_team, 5, 'Upcoming', '2026-02-02', '2026-02-15', null);
$p310_cycle($p310_team, 6, 'Closed early', '2026-01-10', '2026-01-30', '2026-01-13 09:00:00');
$p310_cycle($p310_des, 1, 'Design Sprint', '2026-01-10', '2026-01-20', null);
$p310_cycle($p310_des, 2, 'Design Next', '2026-03-01', '2026-03-14', null);

// Issues (ENG numbers 4 to 12; the dataset has 1 to 3), in every shape cycles-get must handle.
$p310_new = static function (Team $team, int $number, string $title, string $state, array $extra) use ($p310_workspace, $p310_a, $p310_state): Issue {
    return Issue::create($extra + [
        'workspace_id' => $p310_workspace->id, 'team_id' => $team->id, 'number' => $number, 'title' => $title,
        'workflow_state_id' => $p310_state($team, $state)->id, 'creator_user_id' => $p310_a['user']->id,
    ]);
};
$p310_at('10:07:00');
$p310_new($p310_team, 4, 'Wire the importer', 'In Progress', ['cycle_id' => $p310_c4->id, 'estimate' => 3.0, 'assignee_user_id' => $p310_a['user']->id, 'sort_order' => 5, 'project_id' => $p310_platform->id]);
$p310_new($p310_team, 5, 'Backfill the index', 'Done', ['cycle_id' => $p310_c4->id, 'estimate' => 2.5, 'project_id' => $p310_platform->id]);
$p310_new($p310_team, 6, 'Archived and done', 'Done', ['cycle_id' => $p310_c4->id, 'archived_at' => Carbon::now(), 'project_id' => $p310_platform->id]);
$p310_new($p310_team, 7, 'Cleo takes it', 'Todo', ['cycle_id' => $p310_c4->id, 'estimate' => 5.0, 'assignee_user_id' => $p310_cleo->id, 'project_id' => $p310_zeta->id]);
$p310_new($p310_team, 8, 'Eve left after this', 'Done', ['cycle_id' => $p310_c2->id, 'assignee_user_id' => $p310_eve->id, 'project_id' => $p310_zeta->id]);
$p310_new($p310_team, 9, 'Second for Ada', 'Todo', ['cycle_id' => $p310_c4->id, 'assignee_user_id' => $p310_a['user']->id]);
$p310_new($p310_team, 10, 'Trashed in the cycle', 'Done', ['cycle_id' => $p310_c4->id, 'project_id' => $p310_platform->id])->delete();
$p310_new($p310_team, 11, 'Of a trashed project', 'Done', ['project_id' => $p310_old->id]);
$p310_new($p310_team, 12, 'Unassigned in the past', 'Todo', ['cycle_id' => $p310_c2->id]);
$p310_new($p310_des, 1, 'Design issue in an ENG cycle', 'Shipped', ['cycle_id' => $p310_c4->id, 'estimate' => 1.5, 'assignee_user_id' => $p310_cleo->id]);
$p310_team->update(['issue_counter' => 12]);
$p310_des->update(['issue_counter' => 1]);
$p310_old->delete();

// Initiatives: names in neither id nor state order; one owned by a person who left; a trashed
// project and a live one linked.
$p310_at('10:08:00');
$p310_roadmap = Initiative::create(['workspace_id' => $p310_workspace->id, 'name' => 'Roadmap', 'slug' => 'roadmap', 'state' => 'active', 'owner_user_id' => $p310_a['user']->id, 'target_date' => '2026-12-31']);
$p310_roadmap->projects()->attach([$p310_platform->id => ['sort_order' => 0], $p310_zeta->id => ['sort_order' => 1], $p310_old->id => ['sort_order' => 2]]);
$p310_later = Initiative::create(['workspace_id' => $p310_workspace->id, 'name' => 'Later', 'slug' => 'later', 'state' => 'planned', 'owner_user_id' => $p310_eve->id]);
$p310_later->projects()->attach($p310_platform->id, ['sort_order' => 0]);
Initiative::create(['workspace_id' => $p310_workspace->id, 'name' => 'Ended', 'slug' => 'ended', 'state' => 'completed', 'color' => '#ef4444']);
Initiative::create(['workspace_id' => $p310_b['workspace']->id, 'name' => 'Beta plan', 'slug' => 'beta-plan', 'state' => 'active', 'owner_user_id' => $p310_b['user']->id]);

// Views: personal of two users and of another workspace, a team view, workspace views (one of a
// person who left).
$p310_at('10:09:00');
$p310_view = static fn (array $row): IssueView => IssueView::create($row + ['filters' => ['state' => ['todo']]]);
$p310_view(['workspace_id' => $p310_workspace->id, 'owner_user_id' => $p310_a['user']->id, 'name' => 'My issues', 'scope' => 'personal', 'description' => 'What I own']);
$p310_view(['workspace_id' => $p310_workspace->id, 'owner_user_id' => $p310_cleo->id, 'name' => 'Cleo private', 'scope' => 'personal']);
$p310_view(['workspace_id' => $p310_workspace->id, 'owner_user_id' => $p310_cleo->id, 'name' => 'Team board', 'scope' => 'team', 'team_id' => $p310_des->id]);
$p310_view(['workspace_id' => $p310_workspace->id, 'owner_user_id' => $p310_eve->id, 'name' => 'All hands', 'scope' => 'workspace', 'is_favorite' => true]);
$p310_view(['workspace_id' => $p310_workspace->id, 'owner_user_id' => $p310_a['user']->id, 'name' => 'Backlog sweep', 'scope' => 'workspace']);
$p310_view(['workspace_id' => $p310_b['workspace']->id, 'owner_user_id' => $p310_b['user']->id, 'name' => 'Ben private', 'scope' => 'personal']);
$p310_view(['workspace_id' => $p310_b['workspace']->id, 'owner_user_id' => $p310_b['user']->id, 'name' => 'Beta everyone', 'scope' => 'workspace']);
$p310_view(['workspace_id' => $p310_b['workspace']->id, 'owner_user_id' => $p310_mia->id, 'name' => 'Mia in beta', 'scope' => 'personal']);

// Eve leaves Alpha Lab: she stays the assignee, an owner and a view's owner.
DB::table('workspace_members')->where('workspace_id', $p310_workspace->id)->where('user_id', $p310_eve->id)->delete();

app()->forgetInstance('current.workspace');
$p310_at('12:00:00');

$p310_users = ['user_a' => $p310_a['user'], 'user_b' => $p310_b['user'], 'user_c' => $p310_cleo, 'user_d' => $p310_dan, 'user_e' => $p310_mia];
$p310_beta = 'p310-beta-works';
$p310_alphaSlug = 'p310-alpha-lab';

// --- Reading the effects back. ---
$p310_email = static fn (?int $id): ?string => $id === null ? null : DB::table('users')->where('id', $id)->value('email');
$p310_iso = static fn ($date): ?string => $date === null ? null : Carbon::parse($date, 'UTC')->utc()->format('Y-m-d\TH:i:s\Z');
$p310_workspaceIds = [$p310_a['workspace']->id, $p310_b['workspace']->id];
$p310_snap = static function (?string $teamKey, ?string $initiativeName, ?string $identifier) use ($p310_email, $p310_iso, $p310_workspaceIds): array {
    $initiatives = DB::table('initiatives')->whereIn('workspace_id', $p310_workspaceIds);
    $teams = DB::table('teams')->whereIn('workspace_id', $p310_workspaceIds)->pluck('id');
    $team = $teamKey === null ? null : DB::table('teams')->whereIn('workspace_id', $p310_workspaceIds)->where('key', strtoupper($teamKey))->first();
    // The team's cycles by number, and the one that was written last.
    $numbers = $team === null ? null : DB::table('cycles')->where('team_id', $team->id)->orderBy('number')->pluck('number')->map(fn ($n): int => (int) $n)->all();
    $last = $team === null ? null : DB::table('cycles')->where('team_id', $team->id)->orderByDesc('id')->first();
    $row = $initiativeName === null ? null : (clone $initiatives)->where('name', $initiativeName)->orderByDesc('id')->first();

    return [
        'cycles' => DB::table('cycles')->whereIn('team_id', $teams)->count(),
        'cycle_numbers' => $numbers,
        'last_cycle' => $last === null ? null : [
            (int) $last->number, $last->name, $last->description, $p310_iso($last->starts_at), $p310_iso($last->ends_at), $p310_iso($last->completed_at),
        ],
        'issue_due_date' => $identifier === null ? null : DB::table('issues')->where('workspace_id', $p310_workspaceIds[0])->where('team_id', DB::table('teams')->where('workspace_id', $p310_workspaceIds[0])->where('key', strtoupper(explode('-', $identifier)[0]))->value('id'))->where('number', (int) explode('-', $identifier)[1])->value('due_date'),
        'initiatives' => (clone $initiatives)->count(),
        'initiative' => $row === null ? null : [
            'workspace' => DB::table('workspaces')->where('id', $row->workspace_id)->value('slug'),
            'name' => $row->name,
            'slug' => $row->slug,
            'description' => $row->description,
            'state' => $row->state,
            'owner' => $p310_email($row->owner_user_id === null ? null : (int) $row->owner_user_id),
            'parent' => $row->parent_initiative_id,
            'color' => $row->color,
            'icon' => $row->icon,
            'start_date' => $row->start_date,
            'target_date' => $row->target_date,
            'completed_at' => $p310_iso($row->completed_at),
            'sort_order' => (int) $row->sort_order,
        ],
    ];
};

// --- Running cases. ---
$p310_slugs = []; // created initiative name => slug
$p310_entries = [];
$p310_run = static function (array $cases) use (&$p310_entries, &$p310_slugs, $kernel, $p310_users, $p310_snap): void {
    foreach ($cases as [$name, $tool, $as, $arguments]) {
        // `@user-id:<email>` names a user by the id the database gave: the fixture keeps the placeholder.
        $called = array_map(static fn (mixed $value): mixed => is_string($value) && str_starts_with($value, '@user-id:')
            ? (string) DB::table('users')->where('email', substr($value, 9))->value('id') : $value, $arguments);
        $reply = mcp($kernel, $p310_users[$as], 'tools/call', ['name' => $tool, 'arguments' => (object) $called], 100 + count($p310_entries));
        $response = isset($reply->result)
            ? normalize_mcp_result($reply->result, 'root')
            : (object) ['error' => normalize_document($reply->error, 'root')];

        if ($tool === 'views-list' && isset($response->content[0]->text)) {
            // A view's url holds its raw id, which is the database's counter: write the placeholder's ordinal.
            $data = json_decode($response->content[0]->text);
            if (is_object($data) && isset($data->views)) {
                foreach ($data->views as $view) {
                    $view->url = '/views/'.$view->id;
                }
                $response->content[0]->text = json_encode($data, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE);
            }
        }
        if ($tool === 'board-overview' && isset($response->content[0]->text)) {
            // The order of a project's teams is whatever order MySQL joins them in (it varies from one
            // run to the next in PHP): the fixture keeps the keys sorted.
            $data = json_decode($response->content[0]->text);
            if (is_object($data) && isset($data->projects)) {
                foreach ($data->projects as $project) {
                    sort($project->team_keys);
                }
                $response->content[0]->text = json_encode($data, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE);
            }
        }
        $target = null;
        if ($tool === 'initiatives-create' && is_string($arguments['name'] ?? null)) {
            $target = $arguments['name'];
            $created = isset($reply->result) && empty($reply->result->isError) ? json_decode((string) $reply->result->content[0]->text, true)['slug'] ?? null : null;
            if ($created !== null) {
                $key = $arguments['name'];
                for ($n = 2; isset($p310_slugs[$key]); $n++) {
                    $key = $arguments['name'].'#'.$n;
                }
                $p310_slugs[$key] = $created;
            }
        }
        $p310_entries[] = [
            'name' => $name, 'tool' => $tool, 'as' => $as,
            'arguments' => $arguments === [] ? new stdClass : $arguments,
            'response' => $response,
            'effects' => $p310_snap(is_string($arguments['team_key'] ?? null) ? $arguments['team_key'] : null, $target, $tool === 'issues-update' ? $arguments['identifier'] : null),
        ];
    }
};

$p310_long = static fn (int $n): string => str_repeat('x', $n);

// 1. cycles-list.
$p310_run([
    ['cycles_list_default', 'cycles-list', 'user_a', ['team_key' => 'ENG']],
    ['cycles_list_view_all', 'cycles-list', 'user_a', ['team_key' => 'ENG', 'view' => 'all']],
    ['cycles_list_view_current', 'cycles-list', 'user_a', ['team_key' => 'ENG', 'view' => 'current']],
    ['cycles_list_view_upcoming', 'cycles-list', 'user_a', ['team_key' => 'ENG', 'view' => 'upcoming']],
    ['cycles_list_view_completed', 'cycles-list', 'user_a', ['team_key' => 'ENG', 'view' => 'completed']],
    ['cycles_list_view_null', 'cycles-list', 'user_a', ['team_key' => 'ENG', 'view' => null]],
    ['cycles_list_view_invalid', 'cycles-list', 'user_a', ['team_key' => 'ENG', 'view' => 'past']],
    ['cycles_list_view_not_a_string', 'cycles-list', 'user_a', ['team_key' => 'ENG', 'view' => 3]],
    ['cycles_list_team_lowercase', 'cycles-list', 'user_a', ['team_key' => 'eng']],
    ['cycles_list_team_design', 'cycles-list', 'user_a', ['team_key' => 'DES']],
    ['cycles_list_team_without_cycles', 'cycles-list', 'user_b', ['team_key' => 'OPS', 'view' => 'upcoming']],
    ['cycles_list_user_b', 'cycles-list', 'user_b', ['team_key' => 'OPS']],
    ['cycles_list_team_unknown_as_typed', 'cycles-list', 'user_a', ['team_key' => 'zzz']],
    ['cycles_list_team_of_the_other_workspace', 'cycles-list', 'user_a', ['team_key' => 'OPS']],
    ['cycles_list_team_16', 'cycles-list', 'user_a', ['team_key' => $p310_long(16)]],
    ['cycles_list_team_17', 'cycles-list', 'user_a', ['team_key' => $p310_long(17)]],
    ['cycles_list_team_missing', 'cycles-list', 'user_a', []],
    ['cycles_list_team_null', 'cycles-list', 'user_a', ['team_key' => null]],
    ['cycles_list_team_empty', 'cycles-list', 'user_a', ['team_key' => '']],
    ['cycles_list_team_not_a_string', 'cycles-list', 'user_a', ['team_key' => 5]],
    ['cycles_list_validation_errors', 'cycles-list', 'user_a', ['view' => 'past']],
    ['cycles_list_as_guest', 'cycles-list', 'user_d', ['team_key' => 'ENG', 'view' => 'current']],
    ['cycles_list_workspace_slug', 'cycles-list', 'user_e', ['team_key' => 'OPS', 'workspace_slug' => $p310_beta]],
    ['cycles_list_workspace_slug_hides_the_other_workspaces_team', 'cycles-list', 'user_e', ['team_key' => 'ENG', 'workspace_slug' => $p310_beta]],
    ['cycles_list_first_membership_without_a_slug', 'cycles-list', 'user_e', ['team_key' => 'ENG', 'view' => 'upcoming']],
    ['cycles_list_foreign_workspace_slug', 'cycles-list', 'user_a', ['team_key' => 'ENG', 'workspace_slug' => $p310_beta]],
    ['cycles_list_unknown_workspace_slug', 'cycles-list', 'user_a', ['team_key' => 'ENG', 'workspace_slug' => 'nowhere']],
]);

// 2. cycles-get.
$p310_run([
    ['cycles_get_overlap', 'cycles-get', 'user_a', ['team_key' => 'ENG', 'number' => 4]],
    ['cycles_get_number_as_string', 'cycles-get', 'user_a', ['team_key' => 'ENG', 'number' => '4']],
    ['cycles_get_team_lowercase', 'cycles-get', 'user_a', ['team_key' => 'eng', 'number' => 4]],
    ['cycles_get_dataset_cycle', 'cycles-get', 'user_a', ['team_key' => 'ENG', 'number' => 1]],
    ['cycles_get_past_with_a_leaver_assignee', 'cycles-get', 'user_a', ['team_key' => 'ENG', 'number' => 2]],
    ['cycles_get_completed', 'cycles-get', 'user_a', ['team_key' => 'ENG', 'number' => 3]],
    ['cycles_get_upcoming_without_issues', 'cycles-get', 'user_a', ['team_key' => 'ENG', 'number' => 5]],
    ['cycles_get_closed_early_is_still_current', 'cycles-get', 'user_a', ['team_key' => 'ENG', 'number' => 6]],
    ['cycles_get_design_cycle', 'cycles-get', 'user_a', ['team_key' => 'DES', 'number' => 1]],
    ['cycles_get_same_number_other_team', 'cycles-get', 'user_a', ['team_key' => 'DES', 'number' => 2]],
    ['cycles_get_user_b', 'cycles-get', 'user_b', ['team_key' => 'OPS', 'number' => 1]],
    ['cycles_get_number_not_found', 'cycles-get', 'user_a', ['team_key' => 'ENG', 'number' => 99]],
    ['cycles_get_number_beyond_the_column', 'cycles-get', 'user_a', ['team_key' => 'ENG', 'number' => 4294967296]],
    ['cycles_get_number_of_the_other_workspace', 'cycles-get', 'user_a', ['team_key' => 'OPS', 'number' => 1]],
    ['cycles_get_team_unknown', 'cycles-get', 'user_a', ['team_key' => 'ZZZ', 'number' => 1]],
    ['cycles_get_number_zero', 'cycles-get', 'user_a', ['team_key' => 'ENG', 'number' => 0]],
    ['cycles_get_number_negative', 'cycles-get', 'user_a', ['team_key' => 'ENG', 'number' => -1]],
    ['cycles_get_number_not_an_integer', 'cycles-get', 'user_a', ['team_key' => 'ENG', 'number' => 'four']],
    ['cycles_get_number_float', 'cycles-get', 'user_a', ['team_key' => 'ENG', 'number' => 1.5]],
    ['cycles_get_number_missing', 'cycles-get', 'user_a', ['team_key' => 'ENG']],
    ['cycles_get_team_missing', 'cycles-get', 'user_a', ['number' => 1]],
    ['cycles_get_validation_errors', 'cycles-get', 'user_a', ['team_key' => $p310_long(17), 'number' => 0]],
    ['cycles_get_workspace_slug', 'cycles-get', 'user_e', ['team_key' => 'OPS', 'number' => 1, 'workspace_slug' => $p310_beta]],
    ['cycles_get_other_workspace_cycle_through_the_slug', 'cycles-get', 'user_e', ['team_key' => 'ENG', 'number' => 4, 'workspace_slug' => $p310_beta]],
    ['cycles_get_foreign_workspace_slug', 'cycles-get', 'user_a', ['team_key' => 'ENG', 'number' => 4, 'workspace_slug' => $p310_beta]],
    ['cycles_get_unknown_workspace_slug', 'cycles-get', 'user_a', ['team_key' => 'ENG', 'number' => 4, 'workspace_slug' => 'nowhere']],
]);

// 3. cycles-create (it writes: the effects carry every cycle of both workspaces).
$p310_run([
    ['cycles_create_minimal', 'cycles-create', 'user_a', ['team_key' => 'ENG', 'starts_at' => '2026-03-02', 'ends_at' => '2026-03-15']],
    ['cycles_create_next_number_again', 'cycles-create', 'user_a', ['team_key' => 'eng', 'starts_at' => '2026-03-16', 'ends_at' => '2026-03-29', 'name' => 'Named']],
    ['cycles_create_full', 'cycles-create', 'user_a', ['team_key' => 'DES', 'starts_at' => '2026-04-01', 'ends_at' => '2026-04-14', 'name' => 'Design Q2', 'number' => 20, 'description' => 'The goal of it.']],
    ['cycles_create_next_number_after_a_gap', 'cycles-create', 'user_a', ['team_key' => 'DES', 'starts_at' => '2026-04-15', 'ends_at' => '2026-04-28']],
    ['cycles_create_number_as_string', 'cycles-create', 'user_a', ['team_key' => 'ENG', 'starts_at' => '2026-05-01', 'ends_at' => '2026-05-02', 'number' => '30']],
    ['cycles_create_same_day', 'cycles-create', 'user_a', ['team_key' => 'ENG', 'starts_at' => '2026-05-03', 'ends_at' => '2026-05-03']],
    ['cycles_create_with_times', 'cycles-create', 'user_a', ['team_key' => 'ENG', 'starts_at' => '2026-05-04 08:30:00', 'ends_at' => '2026-05-05 17:45:00']],
    ['cycles_create_name_200', 'cycles-create', 'user_a', ['team_key' => 'ENG', 'starts_at' => '2026-06-01', 'ends_at' => '2026-06-02', 'name' => $p310_long(200)]],
    ['cycles_create_name_201', 'cycles-create', 'user_a', ['team_key' => 'ENG', 'starts_at' => '2026-06-01', 'ends_at' => '2026-06-02', 'name' => $p310_long(201)]],
    ['cycles_create_name_null_is_the_default', 'cycles-create', 'user_a', ['team_key' => 'ENG', 'starts_at' => '2026-06-03', 'ends_at' => '2026-06-04', 'name' => null, 'description' => null]],
    ['cycles_create_name_empty_is_kept', 'cycles-create', 'user_a', ['team_key' => 'ENG', 'starts_at' => '2026-06-05', 'ends_at' => '2026-06-06', 'name' => '', 'description' => '']],
    ['cycles_create_number_taken', 'cycles-create', 'user_a', ['team_key' => 'ENG', 'starts_at' => '2026-07-01', 'ends_at' => '2026-07-02', 'number' => 4]],
    ['cycles_create_number_taken_in_another_team_is_free', 'cycles-create', 'user_a', ['team_key' => 'DES', 'starts_at' => '2026-07-01', 'ends_at' => '2026-07-02', 'number' => 4]],
    ['cycles_create_number_beyond_the_column', 'cycles-create', 'user_a', ['team_key' => 'ENG', 'starts_at' => '2026-07-01', 'ends_at' => '2026-07-02', 'number' => 4294967296]],
    ['cycles_create_number_zero', 'cycles-create', 'user_a', ['team_key' => 'ENG', 'starts_at' => '2026-07-01', 'ends_at' => '2026-07-02', 'number' => 0]],
    ['cycles_create_number_negative', 'cycles-create', 'user_a', ['team_key' => 'ENG', 'starts_at' => '2026-07-01', 'ends_at' => '2026-07-02', 'number' => -2]],
    ['cycles_create_number_not_an_integer', 'cycles-create', 'user_a', ['team_key' => 'ENG', 'starts_at' => '2026-07-01', 'ends_at' => '2026-07-02', 'number' => 'next']],
    ['cycles_create_ends_before_starts', 'cycles-create', 'user_a', ['team_key' => 'ENG', 'starts_at' => '2026-07-10', 'ends_at' => '2026-07-09']],
    ['cycles_create_dates_missing', 'cycles-create', 'user_a', ['team_key' => 'ENG']],
    ['cycles_create_ends_missing', 'cycles-create', 'user_a', ['team_key' => 'ENG', 'starts_at' => '2026-07-10']],
    ['cycles_create_starts_missing', 'cycles-create', 'user_a', ['team_key' => 'ENG', 'ends_at' => '2026-07-10']],
    ['cycles_create_dates_not_dates', 'cycles-create', 'user_a', ['team_key' => 'ENG', 'starts_at' => 'someday', 'ends_at' => 'later']],
    ['cycles_create_dates_not_strings', 'cycles-create', 'user_a', ['team_key' => 'ENG', 'starts_at' => ['2026-07-10'], 'ends_at' => ['2026-07-11']]],
    ['cycles_create_description_not_a_string', 'cycles-create', 'user_a', ['team_key' => 'ENG', 'starts_at' => '2026-07-10', 'ends_at' => '2026-07-11', 'description' => 5]],
    ['cycles_create_team_unknown', 'cycles-create', 'user_a', ['team_key' => 'ZZZ', 'starts_at' => '2026-07-10', 'ends_at' => '2026-07-11']],
    ['cycles_create_team_of_the_other_workspace', 'cycles-create', 'user_a', ['team_key' => 'OPS', 'starts_at' => '2026-07-10', 'ends_at' => '2026-07-11']],
    ['cycles_create_team_missing', 'cycles-create', 'user_a', ['starts_at' => '2026-07-10', 'ends_at' => '2026-07-11']],
    ['cycles_create_team_17', 'cycles-create', 'user_a', ['team_key' => $p310_long(17), 'starts_at' => '2026-07-10', 'ends_at' => '2026-07-11']],
    ['cycles_create_validation_errors', 'cycles-create', 'user_a', ['name' => $p310_long(201), 'number' => 0]],
    ['cycles_create_as_member', 'cycles-create', 'user_c', ['team_key' => 'DES', 'starts_at' => '2026-08-01', 'ends_at' => '2026-08-14', 'name' => 'By Cleo']],
    ['cycles_create_as_guest', 'cycles-create', 'user_d', ['team_key' => 'DES', 'starts_at' => '2026-08-15', 'ends_at' => '2026-08-28', 'name' => 'By Dan']],
    ['cycles_create_user_b', 'cycles-create', 'user_b', ['team_key' => 'OPS', 'starts_at' => '2026-03-02', 'ends_at' => '2026-03-15']],
    ['cycles_create_workspace_slug', 'cycles-create', 'user_e', ['team_key' => 'OPS', 'starts_at' => '2026-03-16', 'ends_at' => '2026-03-29', 'workspace_slug' => $p310_beta]],
    ['cycles_create_other_workspace_team_through_the_slug', 'cycles-create', 'user_e', ['team_key' => 'ENG', 'starts_at' => '2026-03-16', 'ends_at' => '2026-03-29', 'workspace_slug' => $p310_beta]],
    ['cycles_create_foreign_workspace_slug', 'cycles-create', 'user_a', ['team_key' => 'ENG', 'starts_at' => '2026-07-10', 'ends_at' => '2026-07-11', 'workspace_slug' => $p310_beta]],
    ['cycles_create_unknown_workspace_slug', 'cycles-create', 'user_a', ['team_key' => 'ENG', 'starts_at' => '2026-07-10', 'ends_at' => '2026-07-11', 'workspace_slug' => 'nowhere']],
    ['cycles_list_after_the_creates', 'cycles-list', 'user_a', ['team_key' => 'ENG', 'view' => 'upcoming']],
    ['cycles_get_the_created_cycle', 'cycles-get', 'user_a', ['team_key' => 'DES', 'number' => 20]],
]);

// 4. initiatives-list.
$p310_run([
    ['initiatives_list_default', 'initiatives-list', 'user_a', []],
    ['initiatives_list_state_active', 'initiatives-list', 'user_a', ['state' => 'active']],
    ['initiatives_list_state_planned', 'initiatives-list', 'user_a', ['state' => 'planned']],
    ['initiatives_list_state_completed', 'initiatives-list', 'user_a', ['state' => 'completed']],
    ['initiatives_list_state_canceled_matches_nothing', 'initiatives-list', 'user_a', ['state' => 'canceled']],
    ['initiatives_list_state_empty_is_no_filter', 'initiatives-list', 'user_a', ['state' => '']],
    ['initiatives_list_state_null_is_no_filter', 'initiatives-list', 'user_a', ['state' => null]],
    ['initiatives_list_state_invalid', 'initiatives-list', 'user_a', ['state' => 'done']],
    ['initiatives_list_state_not_a_string', 'initiatives-list', 'user_a', ['state' => 2]],
    ['initiatives_list_limit_1', 'initiatives-list', 'user_a', ['limit' => 1]],
    ['initiatives_list_limit_2', 'initiatives-list', 'user_a', ['limit' => 2]],
    ['initiatives_list_limit_string', 'initiatives-list', 'user_a', ['limit' => '2']],
    ['initiatives_list_limit_100', 'initiatives-list', 'user_a', ['limit' => 100]],
    ['initiatives_list_limit_0', 'initiatives-list', 'user_a', ['limit' => 0]],
    ['initiatives_list_limit_101', 'initiatives-list', 'user_a', ['limit' => 101]],
    ['initiatives_list_limit_not_an_integer', 'initiatives-list', 'user_a', ['limit' => 'ten']],
    ['initiatives_list_limit_float', 'initiatives-list', 'user_a', ['limit' => 1.5]],
    ['initiatives_list_validation_errors', 'initiatives-list', 'user_a', ['state' => 'done', 'limit' => 0]],
    ['initiatives_list_user_b', 'initiatives-list', 'user_b', []],
    ['initiatives_list_as_guest', 'initiatives-list', 'user_d', ['state' => 'active']],
    ['initiatives_list_workspace_slug', 'initiatives-list', 'user_e', ['workspace_slug' => $p310_beta]],
    ['initiatives_list_first_membership_without_a_slug', 'initiatives-list', 'user_e', []],
    ['initiatives_list_foreign_workspace_slug', 'initiatives-list', 'user_a', ['workspace_slug' => $p310_beta]],
    ['initiatives_list_unknown_workspace_slug', 'initiatives-list', 'user_a', ['workspace_slug' => 'nowhere']],
]);

// 5. initiatives-create.
$p310_run([
    ['initiatives_create_minimal', 'initiatives-create', 'user_a', ['name' => 'Fresh start']],
    ['initiatives_create_full', 'initiatives-create', 'user_a', [
        'name' => 'Full Initiative', 'description' => 'The goal it serves.', 'state' => 'active', 'owner' => 'me',
        'start_date' => '2026-02-01', 'target_date' => '2026-09-30', 'color' => '#112233', 'icon' => ':flag:',
    ]],
    ['initiatives_create_completed_is_never_stamped', 'initiatives-create', 'user_a', ['name' => 'Done at birth', 'state' => 'completed']],
    ['initiatives_create_canceled_is_never_stamped', 'initiatives-create', 'user_a', ['name' => 'Canceled at birth', 'state' => 'canceled']],
    ['initiatives_create_owner_by_email', 'initiatives-create', 'user_a', ['name' => 'Owned by email', 'owner' => 'p310-cleo@example.test']],
    ['initiatives_create_owner_by_id', 'initiatives-create', 'user_a', ['name' => 'Owned by id', 'owner' => '@user-id:p310-dan@example.test']],
    ['initiatives_create_owner_blank_is_none', 'initiatives-create', 'user_a', ['name' => 'Blank owner', 'owner' => '  ']],
    ['initiatives_create_owner_not_a_member', 'initiatives-create', 'user_a', ['name' => 'Foreign owner', 'owner' => 'p310-ben@example.test']],
    ['initiatives_create_owner_who_left', 'initiatives-create', 'user_a', ['name' => 'Left owner', 'owner' => 'p310-eve@example.test']],
    ['initiatives_create_owner_unknown_email', 'initiatives-create', 'user_a', ['name' => 'Unknown owner', 'owner' => 'nobody@example.test']],
    ['initiatives_create_owner_unknown_id', 'initiatives-create', 'user_a', ['name' => 'Unknown id', 'owner' => '999999']],
    ['initiatives_create_owner_zero', 'initiatives-create', 'user_a', ['name' => 'Zero owner', 'owner' => '0']],
    ['initiatives_create_owner_too_long', 'initiatives-create', 'user_a', ['name' => 'Long owner', 'owner' => $p310_long(256)]],
    ['initiatives_create_name_with_accents_and_symbols', 'initiatives-create', 'user_a', ['name' => 'Ñandú & Café 2026!']],
    ['initiatives_create_name_only_symbols', 'initiatives-create', 'user_a', ['name' => '!!!']],
    ['initiatives_create_name_200', 'initiatives-create', 'user_a', ['name' => $p310_long(200)]],
    ['initiatives_create_name_201', 'initiatives-create', 'user_a', ['name' => $p310_long(201)]],
    ['initiatives_create_name_missing', 'initiatives-create', 'user_a', []],
    ['initiatives_create_name_empty', 'initiatives-create', 'user_a', ['name' => '']],
    ['initiatives_create_name_not_a_string', 'initiatives-create', 'user_a', ['name' => 7]],
    ['initiatives_create_state_invalid', 'initiatives-create', 'user_a', ['name' => 'Bad state', 'state' => 'done']],
    ['initiatives_create_state_null_is_planned', 'initiatives-create', 'user_a', ['name' => 'Null state', 'state' => null]],
    ['initiatives_create_color_9', 'initiatives-create', 'user_a', ['name' => 'Color nine', 'color' => '#12345678']],
    ['initiatives_create_color_10_is_a_failure_in_php', 'initiatives-create', 'user_a', ['name' => 'Color ten', 'color' => '#123456789']],
    ['initiatives_create_color_33', 'initiatives-create', 'user_a', ['name' => 'Color long', 'color' => $p310_long(33)]],
    ['initiatives_create_color_empty_is_kept', 'initiatives-create', 'user_a', ['name' => 'Empty color', 'color' => '']],
    ['initiatives_create_icon_64', 'initiatives-create', 'user_a', ['name' => 'Icon 64', 'icon' => $p310_long(64)]],
    ['initiatives_create_icon_65', 'initiatives-create', 'user_a', ['name' => 'Icon 65', 'icon' => $p310_long(65)]],
    ['initiatives_create_description_empty_is_kept', 'initiatives-create', 'user_a', ['name' => 'Empty description', 'description' => '']],
    ['initiatives_create_dates_not_dates', 'initiatives-create', 'user_a', ['name' => 'Bad dates', 'start_date' => 'someday', 'target_date' => 'later']],
    ['initiatives_create_target_before_start_is_allowed', 'initiatives-create', 'user_a', ['name' => 'Backwards', 'start_date' => '2026-09-01', 'target_date' => '2026-01-01']],
    ['initiatives_create_dates_with_times', 'initiatives-create', 'user_a', ['name' => 'Timed', 'start_date' => '2026-02-01 08:00:00', 'target_date' => '2026-03-01 10:00:00']],
    ['initiatives_create_same_slug_stem_twice', 'initiatives-create', 'user_a', ['name' => 'Fresh-start']],
    ['initiatives_create_validation_errors', 'initiatives-create', 'user_a', ['name' => $p310_long(201), 'state' => 'done', 'color' => $p310_long(33), 'icon' => $p310_long(65)]],
    ['initiatives_create_as_member', 'initiatives-create', 'user_c', ['name' => 'By Cleo', 'owner' => 'me']],
    ['initiatives_create_as_guest', 'initiatives-create', 'user_d', ['name' => 'By Dan', 'owner' => 'me']],
    ['initiatives_create_user_b', 'initiatives-create', 'user_b', ['name' => 'Beta thing', 'owner' => 'me']],
    ['initiatives_create_workspace_slug', 'initiatives-create', 'user_e', ['name' => 'Beta by Mia', 'owner' => 'me', 'workspace_slug' => $p310_beta]],
    ['initiatives_create_owner_of_the_other_workspace_through_the_slug', 'initiatives-create', 'user_e', ['name' => 'Wrong owner', 'owner' => 'p310-cleo@example.test', 'workspace_slug' => $p310_beta]],
    ['initiatives_create_foreign_workspace_slug', 'initiatives-create', 'user_a', ['name' => 'Foreign', 'workspace_slug' => $p310_beta]],
    ['initiatives_create_unknown_workspace_slug', 'initiatives-create', 'user_a', ['name' => 'Nowhere', 'workspace_slug' => 'nowhere']],
    ['initiatives_list_after_the_creates', 'initiatives-list', 'user_a', ['limit' => 100]],
]);

// 6. views-list.
$p310_run([
    ['views_list_user_a', 'views-list', 'user_a', []],
    ['views_list_user_c', 'views-list', 'user_c', []],
    ['views_list_guest', 'views-list', 'user_d', []],
    ['views_list_user_b', 'views-list', 'user_b', []],
    ['views_list_user_e_first_membership', 'views-list', 'user_e', []],
    ['views_list_user_e_workspace_slug', 'views-list', 'user_e', ['workspace_slug' => $p310_beta]],
    ['views_list_foreign_workspace_slug', 'views-list', 'user_a', ['workspace_slug' => $p310_beta]],
    ['views_list_unknown_workspace_slug', 'views-list', 'user_a', ['workspace_slug' => 'nowhere']],
    ['views_list_workspace_slug_not_a_string', 'views-list', 'user_a', ['workspace_slug' => 5]],
]);

// 7. board-overview.
$p310_run([
    ['board_overview_user_a', 'board-overview', 'user_a', []],
    ['board_overview_user_c', 'board-overview', 'user_c', []],
    ['board_overview_guest', 'board-overview', 'user_d', []],
    ['board_overview_user_b', 'board-overview', 'user_b', []],
    ['board_overview_user_e_first_membership', 'board-overview', 'user_e', []],
    ['board_overview_user_e_workspace_slug', 'board-overview', 'user_e', ['workspace_slug' => $p310_beta]],
    ['board_overview_user_e_own_slug', 'board-overview', 'user_e', ['workspace_slug' => $p310_alphaSlug]],
    ['board_overview_foreign_workspace_slug', 'board-overview', 'user_a', ['workspace_slug' => $p310_beta]],
    ['board_overview_unknown_workspace_slug', 'board-overview', 'user_a', ['workspace_slug' => 'nowhere']],
    ['board_overview_blank_workspace_slug_is_the_first_membership', 'board-overview', 'user_e', ['workspace_slug' => '']],
]);

// 8. The forms a date argument may take (task 3.10 fix round 1, I3): what PHP's `date` rule accepts and what it
// STORES, on a timestamp column (cycles-create), a date column (initiatives-create) and a Phase 2 tool
// (issues-update's due date), and `after_or_equal` with mixed forms. Last, so that what these write shifts nothing above.
$p310_run([
    ['cycles_create_date_plain', 'cycles-create', 'user_a', ['team_key' => 'DES', 'starts_at' => '2026-03-01', 'ends_at' => '2026-03-02']],
    ['cycles_create_date_t_and_z', 'cycles-create', 'user_a', ['team_key' => 'DES', 'starts_at' => '2026-03-01T08:00:00Z', 'ends_at' => '2026-03-01T17:45:00Z']],
    ['cycles_create_date_offset_plus', 'cycles-create', 'user_a', ['team_key' => 'DES', 'starts_at' => '2026-03-01T01:00:00+02:00', 'ends_at' => '2026-03-02T01:00:00+02:00']],
    ['cycles_create_date_offset_minus', 'cycles-create', 'user_a', ['team_key' => 'DES', 'starts_at' => '2026-03-04T23:30:00-05:00', 'ends_at' => '2026-03-05T23:30:00-05:00']],
    ['cycles_create_date_offset_no_colon', 'cycles-create', 'user_a', ['team_key' => 'DES', 'starts_at' => '2026-03-06T10:00:00+0200', 'ends_at' => '2026-03-07T10:00:00+0200']],
    ['cycles_create_date_fraction', 'cycles-create', 'user_a', ['team_key' => 'DES', 'starts_at' => '2026-03-08T10:00:00.123Z', 'ends_at' => '2026-03-09T10:00:00.456Z']],
    ['cycles_create_date_space_no_seconds', 'cycles-create', 'user_a', ['team_key' => 'DES', 'starts_at' => '2026-03-10 10:00', 'ends_at' => '2026-03-11 10:00']],
    ['cycles_create_date_lowercase_t', 'cycles-create', 'user_a', ['team_key' => 'DES', 'starts_at' => '2026-03-18t10:00:00z', 'ends_at' => '2026-03-19t10:00:00z']],
    ['cycles_create_date_garbage', 'cycles-create', 'user_a', ['team_key' => 'DES', 'starts_at' => 'garbage', 'ends_at' => 'garbage']],
    ['cycles_create_date_word_tomorrow', 'cycles-create', 'user_a', ['team_key' => 'DES', 'starts_at' => 'tomorrow', 'ends_at' => 'next monday']],
    ['cycles_create_date_impossible_day', 'cycles-create', 'user_a', ['team_key' => 'DES', 'starts_at' => '2026-02-30', 'ends_at' => '2026-02-31']],
    ['cycles_create_date_mixed_forms_in_order', 'cycles-create', 'user_a', ['team_key' => 'DES', 'starts_at' => '2026-03-20T10:00:00+02:00', 'ends_at' => '2026-03-20T09:00:00Z']],
    ['cycles_create_date_mixed_forms_out_of_order', 'cycles-create', 'user_a', ['team_key' => 'DES', 'starts_at' => '2026-03-21T10:00:00+02:00', 'ends_at' => '2026-03-21T07:00:00Z']],
    ['cycles_create_date_end_one_second_before', 'cycles-create', 'user_a', ['team_key' => 'DES', 'starts_at' => '2026-03-22T10:00:00Z', 'ends_at' => '2026-03-22T09:59:59Z']],
    ['initiatives_create_date_plain', 'initiatives-create', 'user_a', ['name' => 'Dated plain', 'start_date' => '2026-03-01', 'target_date' => '2026-03-02']],
    ['initiatives_create_date_t_and_z', 'initiatives-create', 'user_a', ['name' => 'Dated t_and_z', 'start_date' => '2026-03-01T08:00:00Z', 'target_date' => '2026-03-01T17:45:00Z']],
    ['initiatives_create_date_offset_plus', 'initiatives-create', 'user_a', ['name' => 'Dated offset_plus', 'start_date' => '2026-03-01T01:00:00+02:00', 'target_date' => '2026-03-02T01:00:00+02:00']],
    ['initiatives_create_date_offset_minus', 'initiatives-create', 'user_a', ['name' => 'Dated offset_minus', 'start_date' => '2026-03-04T23:30:00-05:00', 'target_date' => '2026-03-05T23:30:00-05:00']],
    ['initiatives_create_date_offset_no_colon', 'initiatives-create', 'user_a', ['name' => 'Dated offset_no_colon', 'start_date' => '2026-03-06T10:00:00+0200', 'target_date' => '2026-03-07T10:00:00+0200']],
    ['initiatives_create_date_fraction', 'initiatives-create', 'user_a', ['name' => 'Dated fraction', 'start_date' => '2026-03-08T10:00:00.123Z', 'target_date' => '2026-03-09T10:00:00.456Z']],
    ['initiatives_create_date_space_no_seconds', 'initiatives-create', 'user_a', ['name' => 'Dated space_no_seconds', 'start_date' => '2026-03-10 10:00', 'target_date' => '2026-03-11 10:00']],
    ['initiatives_create_date_lowercase_t', 'initiatives-create', 'user_a', ['name' => 'Dated lowercase_t', 'start_date' => '2026-03-18t10:00:00z', 'target_date' => '2026-03-19t10:00:00z']],
    ['initiatives_create_date_garbage', 'initiatives-create', 'user_a', ['name' => 'Dated garbage', 'start_date' => 'garbage', 'target_date' => 'garbage']],
    ['initiatives_create_date_word_tomorrow', 'initiatives-create', 'user_a', ['name' => 'Dated word_tomorrow', 'start_date' => 'tomorrow', 'target_date' => 'next monday']],
    ['initiatives_create_date_impossible_day', 'initiatives-create', 'user_a', ['name' => 'Dated impossible_day', 'start_date' => '2026-02-30', 'target_date' => '2026-02-31']],
    ['issues_update_date_form_plain', 'issues-update', 'user_a', ['identifier' => 'ENG-2', 'skip_plan' => true, 'due_date' => '2026-03-01']],
    ['issues_update_date_form_t_and_z', 'issues-update', 'user_a', ['identifier' => 'ENG-2', 'skip_plan' => true, 'due_date' => '2026-03-02T23:30:00Z']],
    ['issues_update_date_form_offset_plus', 'issues-update', 'user_a', ['identifier' => 'ENG-2', 'skip_plan' => true, 'due_date' => '2026-03-03T01:00:00+02:00']],
    ['issues_update_date_form_offset_minus', 'issues-update', 'user_a', ['identifier' => 'ENG-2', 'skip_plan' => true, 'due_date' => '2026-03-04T23:30:00-05:00']],
    ['issues_update_date_form_space_time', 'issues-update', 'user_a', ['identifier' => 'ENG-2', 'skip_plan' => true, 'due_date' => '2026-03-06 10:00:00']],
    ['issues_update_date_form_garbage', 'issues-update', 'user_a', ['identifier' => 'ENG-2', 'skip_plan' => true, 'due_date' => 'garbage']],
    ['issues_update_date_form_null', 'issues-update', 'user_a', ['identifier' => 'ENG-2', 'skip_plan' => true, 'due_date' => null]],
]);

// 9. Forms PHP's rule reads and this port's does not (a bare number is a Unix time to PHP, which stores 1970; a US date
// is read as month first): refused here, recorded as deviations. Last of all, so that what PHP writes shifts nothing above.
$p310_run([
    ['cycles_create_date_bare_number', 'cycles-create', 'user_a', ['team_key' => 'DES', 'starts_at' => 20260312, 'ends_at' => 20260313]],
    ['cycles_create_date_numeric_string', 'cycles-create', 'user_a', ['team_key' => 'DES', 'starts_at' => '20260314', 'ends_at' => '20260315']],
    ['cycles_create_date_us_slashes', 'cycles-create', 'user_a', ['team_key' => 'DES', 'starts_at' => '03/16/2026', 'ends_at' => '03/17/2026']],
    ['cycles_create_date_bare_number_with_a_date', 'cycles-create', 'user_a', ['team_key' => 'DES', 'starts_at' => 20260710, 'ends_at' => '2026-07-11']],
    ['initiatives_create_date_bare_number', 'initiatives-create', 'user_a', ['name' => 'Dated bare_number', 'start_date' => 20260312, 'target_date' => 20260313]],
    ['initiatives_create_date_numeric_string', 'initiatives-create', 'user_a', ['name' => 'Dated numeric_string', 'start_date' => '20260314', 'target_date' => '20260315']],
    ['initiatives_create_date_us_slashes', 'initiatives-create', 'user_a', ['name' => 'Dated us_slashes', 'start_date' => '03/16/2026', 'target_date' => '03/17/2026']],
    ['issues_update_date_form_bare_number', 'issues-update', 'user_a', ['identifier' => 'ENG-2', 'skip_plan' => true, 'due_date' => 20260305]],
]);

// A created initiative's slug is random: write it as a placeholder, in answers and effects.
$p310_swap = static function (mixed $value) use (&$p310_swap, $p310_slugs): mixed {
    if (is_array($value)) {
        return array_map($p310_swap, $value);
    }
    if (is_object($value)) {
        $copy = new stdClass;
        foreach (get_object_vars($value) as $key => $item) {
            $copy->{$key} = $p310_swap($item);
        }

        return $copy;
    }
    if (is_string($value)) {
        foreach ($p310_slugs as $name => $slug) {
            $value = $value === $slug ? "@slug:{$name}" : str_replace($slug, "<slug:{$name}>", $value);
        }
    }

    return $value;
};
$p310_out = [];
foreach ($p310_entries as $p310_entry) {
    $p310_entry['response'] = $p310_swap($p310_entry['response']);
    $p310_entry['effects'] = $p310_swap($p310_entry['effects']);
    $p310_out[] = $p310_entry;
}
write_fixture($outDir, 'mcp-calls-planning.json', $p310_out);

DB::rollBack();
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow(Carbon::parse('2026-01-15 12:00:00', 'UTC'));
app()->forgetInstance('current.workspace');
