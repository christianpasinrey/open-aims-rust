<?php

declare(strict_types=1);

/*
 * Phase 2, Task 2.2: the web writes of issues (POST /issues, PATCH|DELETE /issues/{identifier},
 * POST /issues/{identifier}/archive|unarchive), as PHP answers them, with the issue row and the
 * `issue_activities` rows each case left behind. Output: issues-write.json.
 *
 * Included by dump-contract.php (see sections/README.md). Ids never reach the fixture: a request
 * body names what it points at as `@kind.where.name` (`@state.A.Todo`, `@user.cleo`, ...) and a
 * snapshot reads every row back by names.
 */

use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;

DB::beginTransaction();
$p22_start = Carbon::parse('2026-02-01 10:00:00', 'UTC');
Carbon::setTestNow($p22_start);

// --- The world: two workspaces of the usual shape, plus what the cases point at. ---
$p22_a = $seedWorkspace('Wes Ada', 'p22-ada@example.test', 'Alpha Lab', 'p22-alpha-lab', 'Engineering', 'ENG', 'backend', 'Platform', 'platform', [
    'Set up CI pipeline', 'Write onboarding guide', 'Fix login redirect',
]);
$p22_b = $seedWorkspace('Wes Ben', 'p22-ben@example.test', 'Beta Works', 'p22-beta-works', 'Operations', 'OPS', 'infra', 'Rollout', 'rollout', [
    'Provision staging cluster', 'Document runbooks', 'Rotate API credentials',
]);
app()->forgetInstance('current.workspace');
Carbon::setTestNow($p22_start);

$p22_makeUser = static function (string $name, string $email): App\Models\User {
    $user = new App\Models\User(['name' => $name, 'email' => $email, 'password' => 'password']);
    $user->forceFill(['email_verified_at' => Carbon::now()])->save();

    return $user;
};
$p22_users = ['ada' => $p22_a['user'], 'ben' => $p22_b['user']];
foreach ([['cleo', 'member'], ['dan', 'admin'], ['gus', 'guest'], ['eve', null]] as [$p22_who, $p22_role]) {
    $p22_users[$p22_who] = $p22_makeUser(ucfirst($p22_who).' Example', "p22-{$p22_who}@example.test");
    if ($p22_role !== null) {
        App\Modules\Workspaces\Models\WorkspaceMember::create([
            'workspace_id' => $p22_a['workspace']->id,
            'user_id' => $p22_users[$p22_who]->id,
            'role' => $p22_role,
            'joined_at' => Carbon::now(),
        ]);
    }
}

app()->instance('current.workspace', $p22_a['workspace']);
$p22_des = app(App\Modules\Teams\Support\TeamProvisioner::class)->create($p22_a['workspace'], 'Design', 'DES');
app()->forgetInstance('current.workspace');

$p22_label = static fn (App\Modules\Teams\Models\Team $team, string $name) => App\Modules\Teams\Models\Label::create(['team_id' => $team->id, 'name' => $name, 'color' => '#ef4444']);
$p22_frontend = $p22_label($p22_a['team'], 'frontend');
$p22_bug = $p22_label($p22_a['team'], 'bug');
$p22_design = $p22_label($p22_des, 'design');

$p22_mobile = App\Modules\Projects\Models\Project::create([
    'workspace_id' => $p22_a['workspace']->id, 'name' => 'Mobile', 'slug' => 'mobile',
    'creator_user_id' => $p22_a['user']->id, 'color' => '#a855f7', 'icon' => 'phone',
]);
App\Modules\Projects\Models\ProjectMilestone::create(['project_id' => $p22_mobile->id, 'name' => 'Beta', 'sort_order' => 0]);
$p22_old = App\Modules\Projects\Models\Project::create([
    'workspace_id' => $p22_a['workspace']->id, 'name' => 'Old', 'slug' => 'old',
    'creator_user_id' => $p22_a['user']->id, 'color' => '#111111', 'icon' => 'box',
]);
$p22_old->delete();
$p22_empty = App\Modules\Teams\Models\Team::create([
    'workspace_id' => $p22_a['workspace']->id, 'name' => 'Empty', 'key' => 'EMP', 'color' => '#6366f1', 'issue_counter' => 0,
]);
$p22_cycle2 = App\Modules\Cycles\Models\Cycle::create([
    'team_id' => $p22_a['team']->id, 'name' => 'Cycle 2', 'number' => 2,
    'starts_at' => Carbon::parse('2026-01-26 00:00:00', 'UTC'), 'ends_at' => Carbon::parse('2026-02-09 00:00:00', 'UTC'),
]);

// --- Names to ids. ---
$p22_resolve = static function (mixed $value) use (&$p22_resolve, $p22_a, $p22_b, $p22_des, $p22_users): mixed {
    if (is_array($value)) {
        return array_map($p22_resolve, $value);
    }
    if (! is_string($value) || ! str_starts_with($value, '@')) {
        return $value;
    }
    [$kind, $where, $name] = array_pad(explode('.', substr($value, 1), 3), 3, null);
    $team = ['A' => $p22_a['team'], 'DES' => $p22_des, 'B' => $p22_b['team']][$where] ?? null;
    $query = fn (string $model) => $model::query()->withoutGlobalScopes();

    return match ($kind) {
        'user' => $p22_users[$where]->id,
        'state' => $query(App\Modules\Teams\Models\WorkflowState::class)->where('team_id', $team->id)->where('name', $name)->value('id'),
        'label' => $query(App\Modules\Teams\Models\Label::class)->where('team_id', $team->id)->where('name', $name)->value('id'),
        'project' => $query(App\Modules\Projects\Models\Project::class)->where('workspace_id', ($where === 'rollout' ? $p22_b : $p22_a)['workspace']->id)->where('slug', $where)->value('id'),
        'cycle' => $query(App\Modules\Cycles\Models\Cycle::class)->where('team_id', ['A' => $p22_a['team'], 'B' => $p22_b['team']][$where]->id)->where('number', (int) $name)->value('id'),
    };
};

// --- Reading back. ---
$p22_iso = static fn ($date): ?string => $date === null ? null : Carbon::parse($date)->utc()->format('Y-m-d\TH:i:s\Z');
$p22_blind = static function (mixed $value) use (&$p22_blind): mixed {
    if (! is_array($value)) {
        return $value;
    }
    $out = [];
    foreach ($value as $key => $item) {
        $out[$key] = is_int($item) && is_string($key) && ($key === 'id' || str_ends_with($key, '_id')) ? '<id>' : $p22_blind($item);
    }

    return $out;
};
$p22_snap = static function (string $identifier) use ($p22_a, $p22_iso, $p22_blind): ?array {
    [$key, $number] = explode('-', $identifier);
    $team = App\Modules\Teams\Models\Team::query()->withoutGlobalScopes()->where('workspace_id', $p22_a['workspace']->id)->where('key', $key)->first();
    $issue = App\Modules\Issues\Models\Issue::query()->withoutGlobalScopes()->where('team_id', $team->id)->where('number', (int) $number)->first();
    if ($issue === null) {
        return null;
    }
    $name = static fn (string $model, ?int $id, string $column = 'name') => $id === null ? null : $model::query()->withoutGlobalScopes()->where('id', $id)->value($column);

    return [
        'identifier' => $identifier,
        'issue' => [
            'title' => $issue->title,
            'description' => $issue->description,
            'state' => $name(App\Modules\Teams\Models\WorkflowState::class, $issue->workflow_state_id),
            'priority' => (int) $issue->priority->value,
            'assignee' => $name(App\Models\User::class, $issue->assignee_user_id, 'email'),
            'creator' => $name(App\Models\User::class, $issue->creator_user_id, 'email'),
            'project' => $name(App\Modules\Projects\Models\Project::class, $issue->project_id, 'slug'),
            'milestone' => $name(App\Modules\Projects\Models\ProjectMilestone::class, $issue->project_milestone_id),
            'cycle' => $name(App\Modules\Cycles\Models\Cycle::class, $issue->cycle_id, 'number'),
            'estimate' => $issue->estimate === null ? null : (float) $issue->estimate,
            'due_date' => $issue->due_date?->toDateString(),
            'started_at' => $p22_iso($issue->started_at),
            'completed_at' => $p22_iso($issue->completed_at),
            'canceled_at' => $p22_iso($issue->canceled_at),
            'archived_at' => $p22_iso($issue->archived_at),
            'deleted_at' => $p22_iso($issue->deleted_at),
            'created_at' => $p22_iso($issue->created_at),
            'updated_at' => $p22_iso($issue->updated_at),
            'sort_order' => (int) $issue->sort_order,
            'parent' => $issue->parent_issue_id,
            'labels' => DB::table('issue_labels')->join('labels', 'labels.id', '=', 'issue_labels.label_id')
                ->where('issue_labels.issue_id', $issue->id)->orderBy('labels.name')->pluck('labels.name')->all(),
        ],
        'team_counter' => (int) $team->fresh()->issue_counter,
        'activities' => App\Modules\Issues\Models\IssueActivity::query()->where('issue_id', $issue->id)->orderBy('id')->get()
            ->map(fn ($row): array => [
                'kind' => $row->kind,
                'payload' => $p22_blind($row->payload),
                'actor' => $name(App\Models\User::class, $row->actor_user_id, 'email'),
                'occurred_at' => $p22_iso($row->occurred_at),
            ])->all(),
    ];
};

// --- The cases. ---
$p22_cases = [];
$p22_minute = 0;
$p22_send = static function (string $name, string $who, string $method, string $uri, ?array $body, array $options = []) use (&$p22_cases, &$p22_minute, $p22_start, $p22_users, $p22_resolve, $p22_snap, $p22_a, $kernel): void {
    Carbon::setTestNow($p22_start->copy()->addMinutes(++$p22_minute));
    app('session.store')->flush();
    $auth = app('auth');
    $auth->shouldUse('web');
    $auth->guard('web')->setUser(App\Models\User::findOrFail($p22_users[$who]->id));

    $inertia = $options['inertia'] ?? false;
    $server = ['HTTP_REFERER' => BASE_URL.'/issues?team=ENG'];
    $server += $inertia ? ['HTTP_X_INERTIA' => 'true', 'HTTP_ACCEPT' => 'text/html, application/xhtml+xml'] : ['HTTP_ACCEPT' => 'application/json'];
    $payload = null;
    if ($body !== null) {
        $server['CONTENT_TYPE'] = 'application/json';
        $payload = json_encode($p22_resolve($body), JSON_THROW_ON_ERROR);
    }
    $response = http($kernel, $method, $uri, $server, $payload);
    $raw = (string) $response->getContent();

    $entry = ['name' => $name, 'as' => $who, 'at' => Carbon::now()->utc()->format('Y-m-d\TH:i:s\Z'), 'method' => $method, 'uri' => $uri,
        'inertia' => $inertia, 'body' => $body, 'status' => $response->getStatusCode()];
    if ($response->isRedirection()) {
        $entry['location'] = $response->headers->get('Location');
    } else {
        $json = json_decode($raw, true);
        $entry['response'] = $json === null ? '' : array_intersect_key($json, ['message' => 1, 'errors' => 1]);
    }
    $snapshots = [];
    foreach ($options['snap'] ?? [] as $identifier) {
        if ($identifier === 'new') {
            $counter = App\Modules\Teams\Models\Team::query()->withoutGlobalScopes()->whereKey($p22_a['team']->id)->value('issue_counter');
            $identifier = 'ENG-'.$counter;
        }
        $snapshots[] = $p22_snap($identifier);
    }
    if ($snapshots !== []) {
        $entry['snapshots'] = $snapshots;
    }
    $p22_cases[] = $entry;
};
$store = static fn (string $name, array $body, string $who = 'ada', array $options = ['snap' => ['new']]) => $p22_send($name, $who, 'POST', '/issues', $body, $options);
$patch = static fn (string $name, string $id, array $body, string $who = 'ada', array $options = []) => $p22_send($name, $who, 'PATCH', "/issues/{$id}", $body, $options + ['snap' => [$id]]);
$act = static fn (string $name, string $verb, string $uri, array $snap, string $who = 'ada') => $p22_send($name, $who, $verb, $uri, null, ['snap' => $snap]);

// Store.
$store('store_minimal', ['team_key' => 'ENG', 'title' => 'Minimal']);
$store('store_full_lowercase_key', ['team_key' => 'eng', 'title' => 'Full', 'description' => "Line one\nLine two", 'state_id' => '@state.A.Todo', 'priority' => 2,
    'project_id' => '@project.platform', 'cycle_id' => '@cycle.A.1', 'assignee_user_id' => '@user.cleo']);
$store('store_state_of_another_team_is_accepted', ['team_key' => 'ENG', 'title' => 'Cross-team state', 'state_id' => '@state.DES.Todo']);
$store('store_as_guest', ['team_key' => 'ENG', 'title' => 'By a guest'], 'gus');
$store('store_blank_description_is_null', ['team_key' => 'ENG', 'title' => 'Blank', 'description' => '', 'priority' => 0]);
$store('store_missing_title', ['team_key' => 'ENG'], 'ada', []);
$store('store_missing_everything', [], 'ada', []);
$store('store_unknown_team', ['team_key' => 'NOPE', 'title' => 'x'], 'ada', []);
$store('store_team_of_another_workspace', ['team_key' => 'OPS', 'title' => 'x'], 'ada', []);
$store('store_title_255_is_accepted', ['team_key' => 'ENG', 'title' => str_repeat('t', 255)]);
$store('store_priority_too_high', ['team_key' => 'ENG', 'title' => 'x', 'priority' => 5], 'ada', []);
$store('store_priority_text', ['team_key' => 'ENG', 'title' => 'x', 'priority' => 'high'], 'ada', []);
$store('store_unknown_state', ['team_key' => 'ENG', 'title' => 'x', 'state_id' => 999999], 'ada', []);
$store('store_unknown_project', ['team_key' => 'ENG', 'title' => 'x', 'project_id' => 999999], 'ada', []);
$store('store_unknown_cycle', ['team_key' => 'ENG', 'title' => 'x', 'cycle_id' => 999999], 'ada', []);
$store('store_unknown_assignee', ['team_key' => 'ENG', 'title' => 'x', 'assignee_user_id' => 999999], 'ada', []);
$store('store_team_key_too_long', ['team_key' => str_repeat('K', 17), 'title' => 'x'], 'ada', []);
$p22_send('store_inertia_redirects_to_the_issue', 'ada', 'POST', '/issues', ['team_key' => 'ENG', 'title' => 'From the page'], ['inertia' => true, 'snap' => ['new']]);
$p22_send('store_inertia_invalid_goes_back', 'ada', 'POST', '/issues', ['team_key' => 'ENG'], ['inertia' => true]);

// Update, one field at a time.
$patch('update_title', 'ENG-2', ['title' => 'Renamed']);
$patch('update_noop_records_nothing', 'ENG-2', ['title' => 'Renamed']);
$patch('update_empty_body', 'ENG-2', []);
$patch('update_description', 'ENG-2', ['description' => 'Now with a body']);
$patch('update_description_cleared', 'ENG-2', ['description' => null]);
$patch('update_priority', 'ENG-2', ['priority' => 2]);
$patch('update_assignee', 'ENG-2', ['assignee_user_id' => '@user.cleo']);
$patch('update_assignee_cleared', 'ENG-2', ['assignee_user_id' => null]);
$patch('update_project', 'ENG-2', ['project_id' => '@project.platform']);
$patch('update_project_cleared', 'ENG-2', ['project_id' => null]);
$patch('update_cycle', 'ENG-2', ['cycle_id' => '@cycle.A.2']);
$patch('update_cycle_cleared', 'ENG-2', ['cycle_id' => null]);
$patch('update_due_date', 'ENG-2', ['due_date' => '2026-03-01']);
$patch('update_due_date_cleared', 'ENG-2', ['due_date' => null]);
$patch('update_estimate', 'ENG-2', ['estimate' => 2.5]);
$patch('update_estimate_cleared', 'ENG-2', ['estimate' => null]);
$patch('update_estimate_zero', 'ENG-2', ['estimate' => 0]);
$patch('update_project_drops_the_milestone', 'ENG-1', ['project_id' => '@project.mobile']);
$patch('update_labels_replace', 'ENG-3', ['labels' => ['@label.A.backend']]);
$patch('update_labels_of_another_team_are_accepted', 'ENG-3', ['labels' => ['@label.A.backend', '@label.DES.design']]);
$patch('update_labels_empty_array_removes_all', 'ENG-3', ['labels' => []]);

// Transitions.
$patch('update_state_started_stamps', 'ENG-2', ['workflow_state_id' => '@state.A.In Progress']);
$patch('update_state_completed_stamps', 'ENG-2', ['workflow_state_id' => '@state.A.Done']);
$patch('update_back_to_started_keeps_the_stamps', 'ENG-2', ['workflow_state_id' => '@state.A.In Progress']);
$patch('update_state_canceled_stamps', 'ENG-3', ['workflow_state_id' => '@state.A.Canceled']);
$patch('update_same_state_restamps_completed', 'ENG-2', ['workflow_state_id' => '@state.A.Done']);
$patch('update_state_of_another_team_aborts', 'ENG-2', ['workflow_state_id' => '@state.DES.Todo']);
$patch('update_unknown_state', 'ENG-2', ['workflow_state_id' => 999999]);

// Many fields at once, labels added and removed in the same request.
$patch('update_many_fields_at_once', 'ENG-3', [
    'title' => 'Everything at once', 'description' => 'All of it', 'workflow_state_id' => '@state.A.Done', 'priority' => 4,
    'assignee_user_id' => '@user.dan', 'project_id' => '@project.platform', 'cycle_id' => '@cycle.A.2',
    'due_date' => '2026-04-15', 'estimate' => 5, 'labels' => ['@label.A.frontend', '@label.A.bug'],
]);
$patch('update_project_and_labels_swap', 'ENG-1', ['project_id' => '@project.platform', 'labels' => ['@label.A.bug']]);
$patch('update_as_guest', 'ENG-1', ['priority' => 3], 'gus');
$patch('update_lowercase_identifier', 'eng-1', ['priority' => 2]);

// Update, refused.
$patch('update_title_null', 'ENG-1', ['title' => null], 'ada', ['snap' => []]);
$patch('update_title_blank', 'ENG-1', ['title' => ''], 'ada', ['snap' => []]);
$patch('update_priority_out_of_range', 'ENG-1', ['priority' => 9], 'ada', ['snap' => []]);
$patch('update_estimate_negative', 'ENG-1', ['estimate' => -1], 'ada', ['snap' => []]);
$patch('update_estimate_text', 'ENG-1', ['estimate' => 'lots'], 'ada', ['snap' => []]);
$patch('update_due_date_not_a_date', 'ENG-1', ['due_date' => 'someday'], 'ada', ['snap' => []]);
$patch('update_labels_not_an_array', 'ENG-1', ['labels' => 'backend'], 'ada', ['snap' => []]);
$patch('update_priority_negative', 'ENG-1', ['priority' => -1], 'ada', ['snap' => []]);
$patch('update_two_unknown_ids_are_reported_in_the_order_of_the_rules', 'ENG-1', ['project_id' => 999999, 'assignee_user_id' => 999999, 'workflow_state_id' => 999999], 'ada', ['snap' => []]);
$patch('update_unknown_label', 'ENG-1', ['labels' => [999999]], 'ada', ['snap' => []]);
$patch('update_unknown_project', 'ENG-1', ['project_id' => 999999], 'ada', ['snap' => []]);
$patch('update_unknown_cycle', 'ENG-1', ['cycle_id' => 999999], 'ada', ['snap' => []]);
$patch('update_unknown_assignee', 'ENG-1', ['assignee_user_id' => 999999], 'ada', ['snap' => []]);
$patch('update_several_invalid_fields', 'ENG-1', ['title' => '', 'priority' => 9, 'estimate' => -1], 'ada', ['snap' => []]);
$patch('update_team_and_number_are_ignored', 'ENG-1', ['title' => 'Still ENG-1', 'team_id' => 99999, 'number' => 77, 'creator_user_id' => 99999, 'workspace_id' => 99999]);
$patch('update_bad_identifier', 'ENG-x', ['title' => 'x'], 'ada', ['snap' => []]);
$patch('update_unknown_team_identifier', 'NOPE-1', ['title' => 'x'], 'ada', ['snap' => []]);
$patch('update_unknown_number', 'ENG-999', ['title' => 'x'], 'ada', ['snap' => []]);
$patch('update_issue_of_another_workspace', 'OPS-1', ['title' => 'x'], 'ada', ['snap' => []]);
$p22_send('update_inertia_goes_back', 'ada', 'PATCH', '/issues/ENG-1', ['priority' => 1], ['inertia' => true, 'snap' => ['ENG-1']]);
$p22_send('update_inertia_invalid_goes_back', 'ada', 'PATCH', '/issues/ENG-1', ['priority' => 9], ['inertia' => true]);

// Archive, unarchive, delete.
$act('archive', 'POST', '/issues/ENG-3/archive', ['ENG-3']);
$act('archive_again', 'POST', '/issues/ENG-3/archive', ['ENG-3']);
$act('unarchive', 'POST', '/issues/ENG-3/unarchive', ['ENG-3']);
$act('unarchive_again', 'POST', '/issues/ENG-3/unarchive', ['ENG-3']);
$act('archive_as_guest', 'POST', '/issues/ENG-1/archive', ['ENG-1'], 'gus');
$act('archive_lowercase_identifier', 'POST', '/issues/eng-1/unarchive', ['ENG-1']);
$act('archive_bad_identifier', 'POST', '/issues/ENG-x/archive', []);
$act('archive_unknown_issue', 'POST', '/issues/ENG-999/archive', []);
$act('archive_issue_of_another_workspace', 'POST', '/issues/OPS-1/archive', []);
$act('unarchive_unknown_team', 'POST', '/issues/NOPE-1/unarchive', []);
$p22_send('archive_inertia_redirects_to_the_list', 'ada', 'POST', '/issues/ENG-1/archive', null, ['inertia' => true, 'snap' => ['ENG-1']]);
$p22_send('unarchive_inertia_goes_back', 'ada', 'POST', '/issues/ENG-1/unarchive', null, ['inertia' => true, 'snap' => ['ENG-1']]);
$act('destroy', 'DELETE', '/issues/ENG-2', ['ENG-2']);
$act('destroy_twice_is_not_found', 'DELETE', '/issues/ENG-2', []);
$patch('update_a_deleted_issue_is_not_found', 'ENG-2', ['title' => 'x'], 'ada', ['snap' => []]);
$act('archive_a_deleted_issue_is_not_found', 'POST', '/issues/ENG-2/archive', []);
$act('destroy_as_guest', 'DELETE', '/issues/ENG-4', ['ENG-4'], 'gus');
$act('destroy_bad_identifier', 'DELETE', '/issues/ENG-x', []);
$act('destroy_issue_of_another_workspace', 'DELETE', '/issues/OPS-1', []);
$p22_send('destroy_inertia_redirects_to_the_list', 'ada', 'DELETE', '/issues/ENG-5', null, ['inertia' => true, 'snap' => ['ENG-5']]);

// A store never stamps: an issue created in a started or completed state has no timestamp for it.
$store('store_into_a_started_state_does_not_stamp', ['team_key' => 'ENG', 'title' => 'Started', 'state_id' => '@state.A.In Progress']);
$store('store_into_a_completed_state_does_not_stamp', ['team_key' => 'ENG', 'title' => 'Completed', 'state_id' => '@state.A.Done']);

// Where PHP is more permissive than the port (decisions D2 and D4): they come last, because PHP writes
// what the port refuses, and nothing after them depends on the numbering.
$store('store_foreign_state_is_accepted_by_php', ['team_key' => 'ENG', 'title' => 'D2', 'state_id' => '@state.B.Todo'], 'ada', []);
$store('store_foreign_project_is_accepted_by_php', ['team_key' => 'ENG', 'title' => 'D2', 'project_id' => '@project.rollout'], 'ada', []);
$store('store_deleted_project_is_accepted_by_php', ['team_key' => 'ENG', 'title' => 'D2', 'project_id' => '@project.old'], 'ada', []);
$store('store_foreign_cycle_is_accepted_by_php', ['team_key' => 'ENG', 'title' => 'D2', 'cycle_id' => '@cycle.B.1'], 'ada', []);
$store('store_foreign_assignee_is_accepted_by_php', ['team_key' => 'ENG', 'title' => 'D2', 'assignee_user_id' => '@user.ben'], 'ada', []);
$store('store_non_member_assignee_is_accepted_by_php', ['team_key' => 'ENG', 'title' => 'D2', 'assignee_user_id' => '@user.eve'], 'ada', []);
$store('store_title_256_is_a_500_in_php', ['team_key' => 'ENG', 'title' => str_repeat('t', 256)], 'ada', []);
$store('store_in_a_team_without_states_is_a_500_in_php', ['team_key' => 'EMP', 'title' => 'x'], 'ada', []);
$store('store_title_501_is_refused', ['team_key' => 'ENG', 'title' => str_repeat('t', 501)], 'ada', []);
$patch('update_foreign_state_aborts_in_php', 'ENG-1', ['workflow_state_id' => '@state.B.Todo'], 'ada', ['snap' => []]);
$patch('update_foreign_project_is_accepted_by_php', 'ENG-1', ['project_id' => '@project.rollout'], 'ada', ['snap' => []]);
$patch('update_deleted_project_is_accepted_by_php', 'ENG-1', ['project_id' => '@project.old'], 'ada', ['snap' => []]);
$patch('update_foreign_cycle_is_accepted_by_php', 'ENG-1', ['cycle_id' => '@cycle.B.1'], 'ada', ['snap' => []]);
$patch('update_foreign_assignee_is_accepted_by_php', 'ENG-1', ['assignee_user_id' => '@user.ben'], 'ada', ['snap' => []]);
$patch('update_non_member_assignee_is_accepted_by_php', 'ENG-1', ['assignee_user_id' => '@user.eve'], 'ada', ['snap' => []]);
$patch('update_foreign_label_is_accepted_by_php', 'ENG-1', ['labels' => ['@label.B.infra']], 'ada', ['snap' => []]);
$patch('update_title_256_is_a_500_in_php', 'ENG-1', ['title' => str_repeat('u', 256)], 'ada', ['snap' => []]);
$patch('update_title_501_is_refused', 'ENG-1', ['title' => str_repeat('u', 501)], 'ada', ['snap' => []]);
$store('store_blank_title_and_unknown_project_report_both_in_php', ['team_key' => 'ENG', 'title' => '', 'project_id' => 999999], 'ada', []);
$patch('update_due_date_with_a_time_is_accepted_by_php', 'ENG-1', ['due_date' => '2026-03-01 10:00'], 'ada', ['snap' => []]);

write_fixture($outDir, 'issues-write.json', $p22_cases);

DB::rollBack();
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow(Carbon::parse('2026-01-15 12:00:00', 'UTC'));
app()->forgetInstance('current.workspace');
