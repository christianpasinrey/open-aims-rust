<?php

declare(strict_types=1);

/*
 * Phase 3, Task 3.2: the web writes of projects that create and edit (POST /projects,
 * PATCH /projects/{slug}, POST /projects/{slug}/milestones, PATCH /projects/{slug}/milestones/{milestone}),
 * as PHP answers them, with the project row, its teams, its milestones and the `project_activities`
 * rows each case left behind. Output: projects-write.json.
 *
 * Included by dump-contract.php (see sections/README.md). Ids never reach the fixture: a request
 * body names what it points at as `@kind.where.name` (`@user.cleo`, `@project.second`) and a
 * snapshot reads every row back by names. The random suffix of a new slug is written `<rand>`.
 */

use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;

DB::beginTransaction();
$p32_start = Carbon::parse('2026-02-01 10:00:00', 'UTC');
Carbon::setTestNow($p32_start);

// --- The world: two workspaces of the usual shape, plus what the cases point at. ---
$p32_a = $seedWorkspace('Wes Ada', 'p32-ada@example.test', 'Alpha Lab', 'p32-alpha-lab', 'Engineering', 'ENG', 'backend', 'Platform', 'platform', [
    'Set up CI pipeline', 'Write onboarding guide', 'Fix login redirect',
]);
$p32_b = $seedWorkspace('Wes Ben', 'p32-ben@example.test', 'Beta Works', 'p32-beta-works', 'Operations', 'OPS', 'infra', 'Rollout', 'p32-rollout', [
    'Provision staging cluster', 'Document runbooks', 'Rotate API credentials',
]);
app()->forgetInstance('current.workspace');
Carbon::setTestNow(Carbon::parse('2026-02-01 09:00:00', 'UTC'));

$p32_makeUser = static function (string $name, string $email): App\Models\User {
    $user = new App\Models\User(['name' => $name, 'email' => $email, 'password' => 'password']);
    $user->forceFill(['email_verified_at' => Carbon::now()])->save();

    return $user;
};
$p32_users = ['ada' => $p32_a['user'], 'ben' => $p32_b['user']];
foreach ([['cleo', 'member'], ['dan', 'admin'], ['gus', 'guest'], ['eve', null]] as [$p32_who, $p32_role]) {
    $p32_users[$p32_who] = $p32_makeUser(ucfirst($p32_who).' Example', "p32-{$p32_who}@example.test");
    if ($p32_role !== null) {
        App\Modules\Workspaces\Models\WorkspaceMember::create([
            'workspace_id' => $p32_a['workspace']->id,
            'user_id' => $p32_users[$p32_who]->id,
            'role' => $p32_role,
            'joined_at' => Carbon::now(),
        ]);
    }
}

app()->instance('current.workspace', $p32_a['workspace']);
$p32_des = app(App\Modules\Teams\Support\TeamProvisioner::class)->create($p32_a['workspace'], 'Design', 'DES');
app()->forgetInstance('current.workspace');

$p32_project = static fn (array $world, string $name, string $slug, array $extra = []) => App\Modules\Projects\Models\Project::create([
    'workspace_id' => $world['workspace']->id, 'name' => $name, 'slug' => $slug,
    'creator_user_id' => $world['user']->id, 'color' => '#a855f7', 'icon' => 'phone',
] + $extra);
$p32_milestone = static fn (App\Modules\Projects\Models\Project $project, string $name, int $order, array $extra = []) => App\Modules\Projects\Models\ProjectMilestone::create([
    'project_id' => $project->id, 'name' => $name, 'sort_order' => $order,
] + $extra);

$p32_mobile = $p32_project($p32_a, 'Mobile', 'mobile');
$p32_milestone($p32_mobile, 'Beta', 0);
$p32_milestone($p32_mobile, 'Gamma', 3, ['description' => 'Third', 'target_date' => '2026-05-01']);
$p32_milestone($p32_mobile, 'Gone', 9)->delete();
$p32_second = $p32_project($p32_a, 'Second', 'second');
$p32_milestone($p32_second, 'Other', 0);
$p32_finished = $p32_project($p32_a, 'Finished', 'finished', ['state' => 'completed', 'completed_at' => '2026-01-10 08:00:00']);
$p32_project($p32_a, 'Old', 'old')->delete();
$p32_rollout = App\Modules\Projects\Models\Project::query()->withoutGlobalScopes()->where('workspace_id', $p32_b['workspace']->id)->where('slug', 'p32-rollout')->firstOrFail();
$p32_milestone($p32_rollout, 'Beta', 0);

// --- Names to ids. ---
$p32_resolve = static function (mixed $value) use (&$p32_resolve, $p32_a, $p32_b, $p32_users): mixed {
    if (is_array($value)) {
        return array_map($p32_resolve, $value);
    }
    if (! is_string($value) || ! str_starts_with($value, '@')) {
        return $value;
    }
    [$kind, $where, $name] = array_pad(explode('.', substr($value, 1), 3), 3, null);

    return match ($kind) {
        'user' => $p32_users[$where]->id,
        'milestone' => App\Modules\Projects\Models\ProjectMilestone::query()->withoutGlobalScopes()
            ->where('project_id', App\Modules\Projects\Models\Project::query()->withoutGlobalScopes()->where('slug', $where)->value('id'))
            ->where('name', $name)->value('id'),
    };
};

// --- Reading back. ---
$p32_iso = static fn ($date): ?string => $date === null ? null : Carbon::parse($date, 'UTC')->utc()->format('Y-m-d\TH:i:s\Z');
$p32_blind = static function (mixed $value) use (&$p32_blind): mixed {
    if (! is_array($value)) {
        return $value;
    }
    $out = [];
    foreach ($value as $key => $item) {
        $out[$key] = is_int($item) && is_string($key) && ($key === 'id' || str_ends_with($key, '_id')) ? '<id>' : $p32_blind($item);
    }

    return $out;
};
$p32_email = static fn (?int $id): ?string => $id === null ? null : DB::table('users')->where('id', $id)->value('email');
$p32_slug = static fn (string $slug): string => preg_replace('~-[a-z0-9]{6}$~', '-<rand>', $slug);
$p32_snap = static function (string $slug) use ($p32_a, $p32_iso, $p32_blind, $p32_email, $p32_slug): ?array {
    $query = DB::table('projects')->where('workspace_id', $p32_a['workspace']->id);
    $row = $slug === 'new' ? $query->orderByDesc('id')->first() : $query->where('slug', $slug)->first();
    if ($row === null) {
        return null;
    }

    return [
        'slug' => $slug === 'new' ? $p32_slug($row->slug) : $slug,
        'project' => [
            'name' => $row->name,
            'slug' => $p32_slug($row->slug),
            'description' => $row->description,
            'state' => $row->state,
            'priority' => (int) $row->priority,
            'lead' => $p32_email($row->lead_user_id),
            'creator' => $p32_email($row->creator_user_id),
            'start_date' => $row->start_date,
            'target_date' => $row->target_date,
            'color' => $row->color,
            'icon' => $row->icon,
            'sort_order' => (int) $row->sort_order,
            'completed_at' => $p32_iso($row->completed_at),
            'deleted_at' => $p32_iso($row->deleted_at),
            'updated_at' => $p32_iso($row->updated_at),
        ],
        'teams' => DB::table('project_teams')->join('teams', 'teams.id', '=', 'project_teams.team_id')
            ->where('project_teams.project_id', $row->id)->orderBy('teams.key')->pluck('teams.key')->all(),
        // PHP's `sync()` leaves the link's timestamps NULL (the port stamps them: deliberate, see framework-notes).
        'team_link_times' => DB::table('project_teams')->where('project_id', $row->id)->orderBy('team_id')->get()
            ->map(fn ($link): array => [$link->created_at, $link->updated_at])->all(),
        'milestones' => DB::table('project_milestones')->where('project_id', $row->id)->orderBy('id')->get()
            ->map(fn ($m): array => [
                'name' => $m->name,
                'description' => $m->description,
                'target_date' => $m->target_date,
                'sort_order' => (int) $m->sort_order,
                'completed_at' => $p32_iso($m->completed_at),
                'deleted_at' => $p32_iso($m->deleted_at),
                'updated_at' => $p32_iso($m->updated_at),
            ])->all(),
        'activities' => DB::table('project_activities')->where('project_id', $row->id)->orderBy('id')->get()
            ->map(fn ($a): array => [
                'kind' => $a->kind,
                'payload' => $a->payload === null ? null : $p32_blind(json_decode($a->payload, true)),
                'actor' => $p32_email($a->actor_user_id),
                'occurred_at' => $p32_iso($a->occurred_at),
            ])->all(),
    ];
};

// --- The cases. ---
$p32_cases = [];
$p32_minute = 0;
$p32_send = static function (string $name, string $who, string $method, string $uri, ?array $body, array $options = []) use (&$p32_cases, &$p32_minute, $p32_start, $p32_users, $p32_resolve, $p32_snap, $p32_slug, $kernel, $flashErrors): void {
    Carbon::setTestNow($p32_start->copy()->addMinutes(++$p32_minute));
    app('session.store')->flush();
    $auth = app('auth');
    $auth->shouldUse('web');
    $auth->guard('web')->setUser(App\Models\User::findOrFail($p32_users[$who]->id));

    $inertia = $options['inertia'] ?? false;
    $server = ['HTTP_REFERER' => BASE_URL.'/projects/mobile'];
    $server += $inertia ? ['HTTP_X_INERTIA' => 'true', 'HTTP_ACCEPT' => 'text/html, application/xhtml+xml'] : ['HTTP_ACCEPT' => 'application/json'];
    $payload = null;
    if ($body !== null) {
        $server['CONTENT_TYPE'] = 'application/json';
        $payload = json_encode($p32_resolve($body), JSON_THROW_ON_ERROR);
    }
    $realUri = preg_replace_callback('~/milestones/(@[^/?]+)~', static fn (array $m): string => '/milestones/'.$p32_resolve($m[1]), $uri);
    $response = http($kernel, $method, $realUri, $server, $payload);
    $raw = (string) $response->getContent();

    $entry = ['name' => $name, 'as' => $who, 'at' => Carbon::now()->utc()->format('Y-m-d\TH:i:s\Z'), 'method' => $method, 'uri' => $uri,
        'inertia' => $inertia, 'body' => $body, 'status' => $response->getStatusCode()];
    if ($response->isRedirection()) {
        $entry['location'] = $p32_slug((string) $response->headers->get('Location'));
        $flashed = app('session.store')->get('errors');
        if ($flashed !== null) {
            $entry['errors'] = $flashErrors($flashed);
        }
    } else {
        $json = json_decode($raw, true);
        $entry['response'] = $json === null ? '' : array_intersect_key($json, ['message' => 1, 'errors' => 1]);
    }
    $snapshots = [];
    foreach ($options['snap'] ?? [] as $slug) {
        $snapshots[] = $p32_snap($slug);
    }
    if ($snapshots !== []) {
        $entry['snapshots'] = $snapshots;
    }
    $p32_cases[] = $entry;
};
$p32_store = static fn (string $name, array $body, string $who = 'ada', array $options = ['snap' => ['new']]) => $p32_send($name, $who, 'POST', '/projects', $body, $options);
$p32_patch = static fn (string $name, string $slug, array $body, string $who = 'ada', array $options = []) => $p32_send($name, $who, 'PATCH', "/projects/{$slug}", $body, $options + ['snap' => [$slug]]);
$p32_mstore = static fn (string $name, string $slug, array $body, string $who = 'ada', array $options = []) => $p32_send($name, $who, 'POST', "/projects/{$slug}/milestones", $body, $options + ['snap' => [$slug]]);
$p32_mpatch = static fn (string $name, string $slug, string $milestone, array $body, string $who = 'ada', array $options = []) => $p32_send($name, $who, 'PATCH', "/projects/{$slug}/milestones/{$milestone}", $body, $options + ['snap' => [$slug]]);
$p32_none = ['snap' => []];

// Create.
$p32_store('create_minimal', ['name' => 'Minimal']);
$p32_store('create_name_slugged', ['name' => '  Ünï Cödé & Co.  ']);
$p32_store('create_symbols_only_name_slugs_to_project', ['name' => '!!!']);
$p32_store('create_full', ['name' => 'Full', 'description' => "Line one\nLine two", 'team_keys' => ['eng', 'NOPE', 'ENG', 'des'], 'lead_user_id' => '@user.cleo',
    'state' => 'started', 'color' => '#112233', 'icon' => 'rocket', 'start_date' => '2026-03-01', 'target_date' => '2026-06-30']);
$p32_store('create_completed_stamps', ['name' => 'Completed at birth', 'state' => 'completed']);
$p32_store('create_canceled_stamps', ['name' => 'Canceled at birth', 'state' => 'canceled']);
$p32_store('create_paused_does_not_stamp', ['name' => 'Paused', 'state' => 'paused']);
$p32_store('create_blank_optional_fields_are_null', ['name' => 'Blank', 'description' => '', 'color' => '', 'icon' => '', 'state' => '', 'start_date' => '', 'team_keys' => []]);
$p32_store('create_only_unknown_team_keys', ['name' => 'No teams', 'team_keys' => ['NOPE']]);
$p32_store('create_team_of_another_workspace_is_dropped', ['name' => 'Foreign team', 'team_keys' => ['OPS']]);
$p32_store('create_as_guest', ['name' => 'By a guest'], 'gus');
$p32_store('create_the_same_name_twice', ['name' => 'Minimal']);
$p32_store('create_name_200_is_accepted', ['name' => str_repeat('n', 200)]);
$p32_store('create_slug_and_creator_in_the_body_are_ignored', ['name' => 'Sneaky', 'slug' => 'chosen', 'creator_user_id' => '@user.ben', 'workspace_id' => 99999, 'priority' => 3, 'sort_order' => 7, 'completed_at' => '2026-01-01']);
$p32_send('create_inertia_redirects_to_the_project', 'ada', 'POST', '/projects', ['name' => 'From the page'], ['inertia' => true, 'snap' => ['new']]);
$p32_send('create_inertia_invalid_goes_back', 'ada', 'POST', '/projects', [], ['inertia' => true]);
$p32_store('create_missing_name', [], 'ada', $p32_none);
$p32_store('create_blank_name', ['name' => ''], 'ada', $p32_none);
$p32_store('create_name_201', ['name' => str_repeat('n', 201)], 'ada', $p32_none);
$p32_store('create_name_not_a_string', ['name' => ['a']], 'ada', $p32_none);
$p32_store('create_bad_state', ['name' => 'x', 'state' => 'done'], 'ada', $p32_none);
$p32_store('create_color_10', ['name' => 'x', 'color' => str_repeat('c', 10)], 'ada', $p32_none);
$p32_store('create_icon_65', ['name' => 'x', 'icon' => str_repeat('i', 65)], 'ada', $p32_none);
$p32_store('create_bad_start_date', ['name' => 'x', 'start_date' => 'someday'], 'ada', $p32_none);
$p32_store('create_bad_target_date', ['name' => 'x', 'target_date' => 'someday'], 'ada', $p32_none);
$p32_store('create_team_keys_not_an_array', ['name' => 'x', 'team_keys' => 'ENG'], 'ada', $p32_none);
$p32_store('create_team_key_17', ['name' => 'x', 'team_keys' => [str_repeat('K', 17)]], 'ada', $p32_none);
$p32_store('create_lead_not_an_integer', ['name' => 'x', 'lead_user_id' => 'cleo'], 'ada', $p32_none);
$p32_store('create_several_invalid_fields', ['name' => '', 'state' => 'done', 'color' => str_repeat('c', 10)], 'ada', $p32_none);

// Create, where PHP accepts any user as the lead (decision D22: here only a member of the workspace).
$p32_store('create_lead_of_no_user', ['name' => 'x', 'lead_user_id' => 999999], 'ada', $p32_none);
$p32_store('create_lead_who_is_not_a_member_is_accepted_by_php', ['name' => 'D22', 'lead_user_id' => '@user.eve'], 'ada', $p32_none);
$p32_store('create_lead_of_another_workspace_is_accepted_by_php', ['name' => 'D22', 'lead_user_id' => '@user.ben'], 'ada', $p32_none);

// Update, one field at a time.
$p32_patch('update_name', 'mobile', ['name' => 'Mobile app']);
$p32_patch('update_name_noop_records_nothing', 'mobile', ['name' => 'Mobile app']);
$p32_patch('update_empty_body', 'mobile', []);
$p32_patch('update_description', 'mobile', ['description' => 'Now with a body']);
$p32_patch('update_description_noop', 'mobile', ['description' => 'Now with a body']);
$p32_patch('update_description_cleared', 'mobile', ['description' => null]);
$p32_patch('update_description_blank_is_null', 'mobile', ['description' => '']);
$p32_patch('update_lead', 'mobile', ['lead_user_id' => '@user.cleo']);
$p32_patch('update_lead_same_again', 'mobile', ['lead_user_id' => '@user.cleo']);
$p32_patch('update_lead_changed', 'mobile', ['lead_user_id' => '@user.dan']);
$p32_patch('update_lead_unset', 'mobile', ['lead_user_id' => null]);
$p32_patch('update_priority', 'mobile', ['priority' => 2]);
$p32_patch('update_priority_zero', 'mobile', ['priority' => 0]);
$p32_patch('update_priority_as_text_number', 'mobile', ['priority' => '3']);
$p32_patch('update_color', 'mobile', ['color' => '#00ff00']);
$p32_patch('update_icon', 'mobile', ['icon' => 'star']);
$p32_patch('update_icon_cleared', 'mobile', ['icon' => null]);
$p32_patch('update_start_date', 'mobile', ['start_date' => '2026-03-01']);
$p32_patch('update_target_date', 'mobile', ['target_date' => '2026-06-30']);
$p32_patch('update_dates_changed', 'mobile', ['start_date' => '2026-03-02', 'target_date' => '2026-07-01']);
$p32_patch('update_dates_cleared', 'mobile', ['start_date' => null, 'target_date' => null]);
$p32_patch('update_slug_creator_and_sort_order_in_the_body_are_ignored', 'mobile', ['slug' => 'hijack', 'creator_user_id' => '@user.dan', 'workspace_id' => 99999, 'sort_order' => 5, 'name' => 'Mobile app 2']);
$p32_patch('update_many_fields_at_once', 'mobile', ['name' => 'Everything', 'description' => 'All of it', 'state' => 'planned', 'priority' => 4,
    'lead_user_id' => '@user.cleo', 'color' => '#abcdef', 'icon' => 'bolt', 'start_date' => '2026-04-01', 'target_date' => '2026-09-01']);

// The completion rule.
$p32_patch('update_state_started', 'mobile', ['state' => 'started']);
$p32_patch('update_state_completed_stamps', 'mobile', ['state' => 'completed']);
$p32_patch('update_state_canceled_keeps_the_existing_stamp', 'mobile', ['state' => 'canceled']);
$p32_patch('update_state_completed_again_keeps_the_stamp', 'mobile', ['state' => 'completed']);
$p32_patch('update_back_to_started_clears_the_stamp', 'mobile', ['state' => 'started']);
$p32_patch('update_state_canceled_stamps', 'mobile', ['state' => 'canceled']);
$p32_patch('update_back_to_planned_clears_the_stamp', 'mobile', ['state' => 'planned']);
$p32_patch('update_state_same_state_clears_a_stamp_nobody_set', 'mobile', ['state' => 'planned']);
$p32_patch('update_finished_to_canceled_keeps_its_old_stamp', 'finished', ['state' => 'canceled']);
$p32_patch('update_finished_back_to_backlog_clears_it', 'finished', ['state' => 'backlog']);
$p32_patch('update_explicit_completed_at_with_a_state_wins', 'mobile', ['state' => 'started', 'completed_at' => '2026-03-05']);
$p32_patch('update_explicit_completed_at_alone', 'mobile', ['completed_at' => '2026-03-06 07:08:09']);
$p32_patch('update_explicit_completed_at_null_with_completed', 'mobile', ['state' => 'completed', 'completed_at' => null]);
$p32_patch('update_explicit_completed_at_cleared', 'mobile', ['completed_at' => null]);
$p32_patch('update_state_in_the_body_is_not_a_noop_for_the_activity', 'mobile', ['state' => 'paused']);

// Update, refused.
$p32_patch('update_name_null', 'mobile', ['name' => null], 'ada', $p32_none);
$p32_patch('update_name_blank', 'mobile', ['name' => ''], 'ada', $p32_none);
$p32_patch('update_name_201', 'mobile', ['name' => str_repeat('n', 201)], 'ada', $p32_none);
$p32_patch('update_bad_state', 'mobile', ['state' => 'done'], 'ada', $p32_none);
$p32_patch('update_state_null', 'mobile', ['state' => null], 'ada', $p32_none);
$p32_patch('update_priority_5', 'mobile', ['priority' => 5], 'ada', $p32_none);
$p32_patch('update_priority_negative', 'mobile', ['priority' => -1], 'ada', $p32_none);
$p32_patch('update_priority_text', 'mobile', ['priority' => 'high'], 'ada', $p32_none);
$p32_patch('update_color_null', 'mobile', ['color' => null], 'ada', $p32_none);
$p32_patch('update_color_blank', 'mobile', ['color' => ''], 'ada', $p32_none);
$p32_patch('update_color_10', 'mobile', ['color' => str_repeat('c', 10)], 'ada', $p32_none);
$p32_patch('update_icon_65', 'mobile', ['icon' => str_repeat('i', 65)], 'ada', $p32_none);
$p32_patch('update_bad_start_date', 'mobile', ['start_date' => 'someday'], 'ada', $p32_none);
$p32_patch('update_bad_target_date', 'mobile', ['target_date' => 'someday'], 'ada', $p32_none);
$p32_patch('update_bad_completed_at', 'mobile', ['completed_at' => 'someday'], 'ada', $p32_none);
$p32_patch('update_lead_not_an_integer', 'mobile', ['lead_user_id' => 'cleo'], 'ada', $p32_none);
$p32_patch('update_several_invalid_fields', 'mobile', ['name' => '', 'state' => 'done', 'priority' => 9], 'ada', $p32_none);
$p32_patch('update_unknown_slug_with_an_invalid_body_is_not_found_first', 'nope', ['name' => ''], 'ada', $p32_none);
$p32_patch('update_unknown_slug', 'nope', ['name' => 'x'], 'ada', $p32_none);
$p32_patch('update_a_deleted_project_is_not_found', 'old', ['name' => 'x'], 'ada', $p32_none);
$p32_patch('update_project_of_another_workspace', 'p32-rollout', ['name' => 'x'], 'ada', $p32_none);
$p32_patch('update_lead_of_no_user', 'mobile', ['lead_user_id' => 999999], 'ada', $p32_none);

// Roles and the page's own requests.
$p32_patch('update_as_guest', 'second', ['name' => 'Second renamed', 'priority' => 3], 'gus');
$p32_patch('update_as_admin', 'second', ['icon' => 'admin'], 'dan');
$p32_patch('update_as_member', 'second', ['icon' => 'member'], 'cleo');
$p32_send('update_inertia_goes_back', 'ada', 'PATCH', '/projects/second', ['priority' => 1], ['inertia' => true, 'snap' => ['second']]);
$p32_send('update_inertia_invalid_goes_back', 'ada', 'PATCH', '/projects/second', ['priority' => 9], ['inertia' => true]);

// Milestones, create.
$p32_mstore('milestone_create_minimal', 'mobile', ['name' => 'Next']);
$p32_mstore('milestone_create_next_after_a_deleted_one_ignores_it', 'mobile', ['name' => 'After']);
$p32_mstore('milestone_create_in_an_empty_project', 'finished', ['name' => 'First']);
$p32_mstore('milestone_create_full', 'mobile', ['name' => 'Full', 'description' => "Line one\nLine two", 'target_date' => '2026-08-15', 'sort_order' => 2]);
$p32_mstore('milestone_create_sort_order_zero', 'mobile', ['name' => 'Zero', 'sort_order' => 0]);
$p32_mstore('milestone_create_sort_order_as_text', 'mobile', ['name' => 'Text order', 'sort_order' => '4']);
$p32_mstore('milestone_create_blank_description_and_date_are_null', 'mobile', ['name' => 'Blank', 'description' => '', 'target_date' => '']);
$p32_mstore('milestone_create_name_200', 'second', ['name' => str_repeat('m', 200)]);
$p32_mstore('milestone_create_as_guest', 'second', ['name' => 'By a guest'], 'gus');
$p32_mstore('milestone_create_project_id_in_the_body_is_ignored', 'second', ['name' => 'Sneaky', 'project_id' => 99999, 'completed_at' => '2026-01-01']);
$p32_send('milestone_create_inertia_goes_back', 'ada', 'POST', '/projects/second/milestones', ['name' => 'From the page'], ['inertia' => true, 'snap' => ['second']]);
$p32_mstore('milestone_create_missing_name', 'mobile', [], 'ada', $p32_none);
$p32_mstore('milestone_create_name_201', 'mobile', ['name' => str_repeat('m', 201)], 'ada', $p32_none);
$p32_mstore('milestone_create_sort_order_negative', 'mobile', ['name' => 'x', 'sort_order' => -1], 'ada', $p32_none);
$p32_mstore('milestone_create_sort_order_text', 'mobile', ['name' => 'x', 'sort_order' => 'first'], 'ada', $p32_none);
$p32_mstore('milestone_create_sort_order_fraction', 'mobile', ['name' => 'x', 'sort_order' => 1.5], 'ada', $p32_none);
$p32_mstore('milestone_create_bad_target_date', 'mobile', ['name' => 'x', 'target_date' => 'someday'], 'ada', $p32_none);
$p32_mstore('milestone_create_unknown_slug_with_an_invalid_body_is_not_found_first', 'nope', [], 'ada', $p32_none);
$p32_mstore('milestone_create_in_a_deleted_project', 'old', ['name' => 'x'], 'ada', $p32_none);
$p32_mstore('milestone_create_in_another_workspace', 'p32-rollout', ['name' => 'x'], 'ada', $p32_none);

// Milestones, update.
$p32_mpatch('milestone_update_name', 'mobile', '@milestone.mobile.Beta', ['name' => 'Beta renamed']);
$p32_mpatch('milestone_update_name_noop', 'mobile', '@milestone.mobile.Beta renamed', ['name' => 'Beta renamed']);
$p32_mpatch('milestone_update_empty_body', 'mobile', '@milestone.mobile.Beta renamed', []);
$p32_mpatch('milestone_update_description', 'mobile', '@milestone.mobile.Beta renamed', ['description' => 'Details']);
$p32_mpatch('milestone_update_description_cleared', 'mobile', '@milestone.mobile.Beta renamed', ['description' => null]);
$p32_mpatch('milestone_update_target_date', 'mobile', '@milestone.mobile.Beta renamed', ['target_date' => '2026-05-01']);
$p32_mpatch('milestone_update_target_date_same_day_is_not_a_change', 'mobile', '@milestone.mobile.Beta renamed', ['target_date' => '2026-05-01']);
$p32_mpatch('milestone_update_target_date_cleared', 'mobile', '@milestone.mobile.Beta renamed', ['target_date' => null]);
$p32_mpatch('milestone_update_all_three_fields_in_the_columns_order', 'mobile', '@milestone.mobile.Gamma', ['target_date' => '2026-06-01', 'description' => 'Changed', 'name' => 'Gamma renamed']);
$p32_mpatch('milestone_complete', 'mobile', '@milestone.mobile.Beta renamed', ['completed' => true]);
$p32_mpatch('milestone_complete_again_keeps_the_date', 'mobile', '@milestone.mobile.Beta renamed', ['completed' => true]);
$p32_mpatch('milestone_reopen', 'mobile', '@milestone.mobile.Beta renamed', ['completed' => false]);
$p32_mpatch('milestone_reopen_again_records_nothing', 'mobile', '@milestone.mobile.Beta renamed', ['completed' => false]);
$p32_mpatch('milestone_complete_with_one', 'mobile', '@milestone.mobile.Beta renamed', ['completed' => 1]);
$p32_mpatch('milestone_reopen_with_text_zero', 'mobile', '@milestone.mobile.Beta renamed', ['completed' => '0']);
$p32_mpatch('milestone_update_completed_text_true_is_refused', 'mobile', '@milestone.mobile.Beta renamed', ['completed' => 'true'], 'ada', $p32_none);
$p32_mpatch('milestone_complete_before_the_combined_cases', 'mobile', '@milestone.mobile.Beta renamed', ['completed' => true]);
$p32_mpatch('milestone_rename_and_reopen_in_one_request_writes_two_rows', 'mobile', '@milestone.mobile.Beta renamed', ['name' => 'Beta again', 'completed' => false]);
$p32_mpatch('milestone_rename_and_complete_in_one_request_writes_two_rows', 'mobile', '@milestone.mobile.Beta again', ['name' => 'Beta done', 'completed' => true]);
$p32_mpatch('milestone_update_as_guest', 'second', '@milestone.second.Other', ['name' => 'Other by a guest'], 'gus');
$p32_mpatch('milestone_update_project_id_and_sort_order_in_the_body_are_ignored', 'second', '@milestone.second.Other by a guest', ['project_id' => 99999, 'sort_order' => 8, 'completed_at' => '2026-01-01', 'name' => 'Other 2']);
$p32_send('milestone_update_inertia_goes_back', 'ada', 'PATCH', '/projects/second/milestones/@milestone.second.Other 2', ['description' => 'From the page'], ['inertia' => true, 'snap' => ['second']]);
$p32_mpatch('milestone_update_name_null', 'mobile', '@milestone.mobile.Gamma renamed', ['name' => null], 'ada', $p32_none);
$p32_mpatch('milestone_update_name_blank', 'mobile', '@milestone.mobile.Gamma renamed', ['name' => ''], 'ada', $p32_none);
$p32_mpatch('milestone_update_name_201', 'mobile', '@milestone.mobile.Gamma renamed', ['name' => str_repeat('m', 201)], 'ada', $p32_none);
$p32_mpatch('milestone_update_bad_target_date', 'mobile', '@milestone.mobile.Gamma renamed', ['target_date' => 'someday'], 'ada', $p32_none);
$p32_mpatch('milestone_update_completed_not_a_boolean', 'mobile', '@milestone.mobile.Gamma renamed', ['completed' => 'yes'], 'ada', $p32_none);
$p32_mpatch('milestone_update_completed_null', 'mobile', '@milestone.mobile.Gamma renamed', ['completed' => null], 'ada', $p32_none);
$p32_mpatch('milestone_of_another_project_with_an_invalid_body_is_not_found_first', 'second', '@milestone.mobile.Gamma renamed', ['name' => ''], 'ada', $p32_none);
$p32_mpatch('milestone_of_another_project', 'second', '@milestone.mobile.Gamma renamed', ['name' => 'x'], 'ada', $p32_none);
$p32_mpatch('milestone_unknown_with_an_invalid_body_is_not_found_first', 'mobile', '999999', ['name' => ''], 'ada', $p32_none);
$p32_mpatch('milestone_not_a_number', 'mobile', 'abc', ['name' => 'x'], 'ada', $p32_none);
$p32_mpatch('milestone_deleted_is_not_found', 'mobile', '@milestone.mobile.Gone', ['name' => 'x'], 'ada', $p32_none);
$p32_mpatch('milestone_unknown_project', 'nope', '1', ['name' => 'x'], 'ada', $p32_none);
$p32_mpatch('milestone_of_a_project_of_another_workspace', 'p32-rollout', '@milestone.p32-rollout.Beta', ['name' => 'x'], 'ada', $p32_none);

// A milestone's `sort_order` is an `int unsigned`: PHP lets a larger value reach MySQL (a 500), and so does
// the default `max + 1` after the largest value (decision D38: the port answers 422 for both).
$p32_mstore('milestone_create_sort_order_above_the_column_is_a_500_in_php', 'mobile', ['name' => 'x', 'sort_order' => 5000000000], 'ada', $p32_none);
$p32_mstore('milestone_create_sort_order_at_the_column_maximum', 'finished', ['name' => 'Max', 'sort_order' => 4294967295]);
$p32_mstore('milestone_create_after_the_maximum_is_a_500_in_php', 'finished', ['name' => 'Overflow'], 'ada', $p32_none);

write_fixture($outDir, 'projects-write.json', $p32_cases);

DB::rollBack();
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow(Carbon::parse('2026-01-15 12:00:00', 'UTC'));
app()->forgetInstance('current.workspace');
