<?php

declare(strict_types=1);

/*
 * Phase 3, Task 3.6: the cycles routes (`GET /cycles`, `GET /cycles/{number}`, `POST /cycles`,
 * `PATCH /cycles/{number}`) as PHP answers them.
 *
 * Fixtures: inertia-cycles-index.json, inertia-cycles-index-design.json, -view-current,
 * -view-upcoming, -view-completed, -view-bogus, -sort-number-desc, -sort-bogus, -unknown-team,
 * -no-team (a workspace with no team), inertia-cycles-show.json (the current cycle), -past,
 * -completed (with its resources), -upcoming, -design (another team's cycle), -empty,
 * cycles-show-errors.json and cycles-write.json.
 *
 * The data is built by the models and the real routes (cycle resources), at the minutes below; the
 * Rust test (tests/cycles.rs) rebuilds the same data step by step: keep the two in sync. Pages are
 * requested at 2026-03-04 12:00:00 UTC, a Wednesday inside the current cycle (2026-03-02 to
 * 2026-03-16). The writes run afterwards, in order, on the same data.
 */

use Illuminate\Http\Request;
use Illuminate\Http\UploadedFile;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;
use Symfony\Component\HttpFoundation\Response as HttpResponse;

DB::beginTransaction();
$p36_at = static function (string $time): void {
    Carbon::setTestNow(Carbon::parse($time, 'UTC'));
};
$p36_at('2026-03-02 09:00:00');

$p36_user = static function (string $name, string $email): App\Models\User {
    $user = new App\Models\User(['name' => $name, 'email' => $email, 'password' => 'password']);
    $user->forceFill(['email_verified_at' => Carbon::now()])->save();

    return $user;
};

// ---- the people and workspaces -----------------------------------------------------------------
$sam = $p36_user('Sam Owner', 'sam@cycles.test');
$dan = $p36_user('Dan Admin', 'dan@cycles.test');
$mia = $p36_user('Mia Member', 'mia@cycles.test');
$gus = $p36_user('Gus Guest', 'gus@cycles.test');
$ben = $p36_user('Ben Other', 'ben@cycles.test');
$lone = $p36_user('Lone Owner', 'lone@cycles.test');
$p36_workspace = static function (string $name, string $slug, App\Models\User $owner, array $members = []): App\Modules\Workspaces\Models\Workspace {
    $workspace = App\Modules\Workspaces\Models\Workspace::create([
        'name' => $name, 'slug' => $slug, 'owner_user_id' => $owner->id, 'join_policy' => 'request',
    ]);
    foreach ([[$owner, 'owner']] + $members as [$member, $role]) {
        App\Modules\Workspaces\Models\WorkspaceMember::create([
            'workspace_id' => $workspace->id, 'user_id' => $member->id, 'role' => $role, 'joined_at' => Carbon::now(),
        ]);
    }

    return $workspace;
};
$p36_ws = $p36_workspace('Cycle Lab', 'cycle-lab', $sam, [1 => [$dan, 'admin'], 2 => [$mia, 'member'], 3 => [$gus, 'guest']]);
$p36_other = $p36_workspace('Other Lab', 'other-lab', $ben);
$p36_lone = $p36_workspace('Lone Lab', 'lone-lab', $lone);

// ---- teams, states, labels, projects -----------------------------------------------------------
$p36_at('2026-03-02 09:01:00');
app()->instance('current.workspace', $p36_ws);
$core = app(App\Modules\Teams\Support\TeamProvisioner::class)->create($p36_ws, 'Core', 'CYC');
$core->update(['color' => '#6366f1']);
$design = app(App\Modules\Teams\Support\TeamProvisioner::class)->create($p36_ws, 'Design', 'DSG');
$design->update(['color' => '#ec4899']);
$empty = app(App\Modules\Teams\Support\TeamProvisioner::class)->create($p36_ws, 'Empty', 'EMP');
$empty->update(['color' => '#14b8a6']);
app()->instance('current.workspace', $p36_other);
$otherTeam = app(App\Modules\Teams\Support\TeamProvisioner::class)->create($p36_other, 'Elsewhere', 'OTH');
$otherTeam->update(['color' => '#f59e0b']);
app()->instance('current.workspace', $p36_ws);
$p36_states = App\Modules\Teams\Models\WorkflowState::query()->where('team_id', $core->id)->get()->keyBy('name');
$p36_dstates = App\Modules\Teams\Models\WorkflowState::query()->where('team_id', $design->id)->get()->keyBy('name');
$p36_ostates = App\Modules\Teams\Models\WorkflowState::query()->where('team_id', $otherTeam->id)->get()->keyBy('name');

$p36_at('2026-03-02 09:02:00');
$p36_labels = [];
foreach ([['bug', '#ef4444'], ['feature', '#22c55e'], ['docs', '#3b82f6']] as [$name, $color]) {
    $p36_labels[$name] = App\Modules\Teams\Models\Label::create(['team_id' => $core->id, 'name' => $name, 'color' => $color]);
}
$p36_ux = App\Modules\Teams\Models\Label::create(['team_id' => $design->id, 'name' => 'ux', 'color' => '#a855f7']);
$p36_project = static function (App\Modules\Workspaces\Models\Workspace $workspace, App\Models\User $creator, string $name, string $slug, string $color, string $icon): App\Modules\Projects\Models\Project {
    return App\Modules\Projects\Models\Project::create([
        'workspace_id' => $workspace->id, 'name' => $name, 'slug' => $slug,
        'creator_user_id' => $creator->id, 'color' => $color, 'icon' => $icon,
    ]);
};
$platform = $p36_project($p36_ws, $sam, 'Platform', 'platform', '#0ea5e9', 'rocket');
$website = $p36_project($p36_ws, $sam, 'Website', 'website', '#f97316', 'globe');
$old = $p36_project($p36_ws, $sam, 'Old', 'old', '#111111', 'box');
$p36_otherProject = $p36_project($p36_other, $ben, 'Elsewhere project', 'elsewhere', '#222222', 'cube');

// ---- cycles ------------------------------------------------------------------------------------
$p36_at('2026-03-02 09:10:00');
$p36_cycle = static function (App\Modules\Teams\Models\Team $team, int $number, string $name, string $from, string $to, ?string $completed = null, ?string $description = null): App\Modules\Cycles\Models\Cycle {
    return App\Modules\Cycles\Models\Cycle::create([
        'team_id' => $team->id, 'name' => $name, 'number' => $number, 'description' => $description,
        'starts_at' => Carbon::parse($from, 'UTC'), 'ends_at' => Carbon::parse($to, 'UTC'),
        'completed_at' => $completed === null ? null : Carbon::parse($completed, 'UTC'),
    ]);
};
$cycle1 = $p36_cycle($core, 1, 'Sprint 1', '2026-02-02 00:00:00', '2026-02-16 00:00:00');
$cycle2 = $p36_cycle($core, 2, 'Sprint 2', '2026-02-16 00:00:00', '2026-03-09 00:00:00', '2026-03-01 10:30:00', 'Finished early, nothing left');
$cycle3 = $p36_cycle($core, 3, 'Sprint 3', '2026-03-02 00:00:00', '2026-03-16 00:00:00', null, "The current one\n\nWith **markdown**");
$cycle4 = $p36_cycle($core, 4, 'Sprint 4', '2026-03-16 00:00:00', '2026-03-30 00:00:00');
$cycle5 = $p36_cycle($core, 5, 'Sprint 5', '2026-03-30 00:00:00', '2026-04-13 00:00:00');
$p36_dcycle = $p36_cycle($design, 1, 'Design Sprint', '2026-03-02 00:00:00', '2026-03-16 00:00:00');
$p36_ocycle = $p36_cycle($otherTeam, 1, 'Elsewhere Sprint', '2026-03-02 00:00:00', '2026-03-16 00:00:00');

// ---- issues ------------------------------------------------------------------------------------
$p36_make = static function (string $when, App\Modules\Teams\Models\Team $team, int $number, string $title, $state, array $extra = []) use ($p36_ws, $sam, $p36_at): App\Modules\Issues\Models\Issue {
    $p36_at($when);
    app()->instance('current.workspace', $p36_ws);

    return App\Modules\Issues\Models\Issue::create([
        'workspace_id' => $p36_ws->id, 'team_id' => $team->id, 'number' => $number, 'title' => $title,
        'workflow_state_id' => $state->id, 'creator_user_id' => $sam->id,
    ] + $extra);
};
$p36_t = static fn (string $time): Carbon => Carbon::parse($time, 'UTC');

$i9 = $p36_make('2026-02-03 10:00:00', $core, 9, 'Past done', $p36_states['Done'], ['cycle_id' => $cycle1->id, 'priority' => 3, 'completed_at' => $p36_t('2026-02-10 10:00:00')]);
$i10 = $p36_make('2026-02-04 10:00:00', $core, 10, 'Past started', $p36_states['In Progress'], ['cycle_id' => $cycle1->id, 'started_at' => $p36_t('2026-02-05 10:00:00')]);
$i11 = $p36_make('2026-02-17 10:00:00', $core, 11, 'Early done', $p36_states['Done'], ['cycle_id' => $cycle2->id, 'priority' => 2, 'assignee_user_id' => $mia->id, 'completed_at' => $p36_t('2026-02-25 10:00:00')]);

$i1 = $p36_make('2026-03-02 10:00:00', $core, 1, 'Plan sprint', $p36_states['Done'], [
    'cycle_id' => $cycle3->id, 'priority' => 1, 'assignee_user_id' => $mia->id, 'project_id' => $platform->id,
    'started_at' => $p36_t('2026-03-02 11:00:00'), 'completed_at' => $p36_t('2026-03-03 15:00:00'),
]);
$i1->labels()->attach($p36_labels['bug']->id);
$i1->labels()->attach($p36_labels['feature']->id);
$i6 = $p36_make('2026-03-02 12:00:00', $core, 6, 'Archived work', $p36_states['Todo'], ['cycle_id' => $cycle3->id, 'priority' => 2, 'archived_at' => $p36_t('2026-03-04 08:00:00')]);
$i7 = $p36_make('2026-03-02 13:00:00', $core, 7, 'Trashed work', $p36_states['Todo'], ['cycle_id' => $cycle3->id, 'priority' => 3]);
$i2 = $p36_make('2026-03-03 10:00:00', $core, 2, 'Build login', $p36_states['In Progress'], [
    'cycle_id' => $cycle3->id, 'priority' => 2, 'assignee_user_id' => $sam->id, 'project_id' => $platform->id,
    'started_at' => $p36_t('2026-03-03 11:00:00'),
]);
$i2->labels()->attach($p36_labels['bug']->id);
$i8 = $p36_make('2026-03-03 12:00:00', $core, 8, 'Old project work', $p36_states['Backlog'], ['cycle_id' => $cycle3->id, 'priority' => 2, 'project_id' => $old->id]);
$p36_at('2026-03-03 12:30:00');
$old->delete();
$d1 = $p36_make('2026-03-03 13:00:00', $design, 1, 'Design review', $p36_dstates['Backlog'], ['cycle_id' => $cycle3->id, 'priority' => 1, 'assignee_user_id' => $sam->id]);
$d1->labels()->attach($p36_ux->id);
$i3 = $p36_make('2026-03-04 09:00:00', $core, 3, 'Write docs', $p36_states['Todo'], ['cycle_id' => $cycle3->id, 'priority' => 0]);
$i3->labels()->attach($p36_labels['docs']->id);
$i4 = $p36_make('2026-03-04 09:30:00', $core, 4, 'Ship hotfix', $p36_states['Done'], ['cycle_id' => $cycle3->id, 'priority' => 3, 'assignee_user_id' => $mia->id, 'project_id' => $website->id]);
$i5 = $p36_make('2026-03-04 10:00:00', $core, 5, 'Dropped idea', $p36_states['Canceled'], ['cycle_id' => $cycle3->id, 'priority' => 4, 'assignee_user_id' => $mia->id, 'canceled_at' => $p36_t('2026-03-04 10:30:00')]);
$i12 = $p36_make('2026-03-04 11:00:00', $core, 12, 'Next up', $p36_states['Todo'], ['cycle_id' => $cycle4->id, 'priority' => 2]);
$d2 = $p36_make('2026-03-04 11:10:00', $design, 2, 'Design polish', $p36_dstates['Todo'], ['cycle_id' => $p36_dcycle->id, 'priority' => 3]);
$o1 = $p36_make('2026-03-04 11:20:00', $otherTeam, 1, 'Elsewhere issue', $p36_ostates['Todo'], ['cycle_id' => $p36_ocycle->id, 'priority' => 1]);
// Another workspace's issue pointing at this workspace's cycle (a corrupt copy) is not made: PHP would show it.
$p36_at('2026-03-04 11:30:00');
$i7->delete();
$core->update(['issue_counter' => 12]);
$design->update(['issue_counter' => 2]);
app()->instance('current.workspace', $p36_other);
$otherTeam->update(['issue_counter' => 1]);
app()->instance('current.workspace', $p36_ws);

// ---- requests ----------------------------------------------------------------------------------
$p36_request = static function (App\Models\User $user, string $method, string $uri, array $params = [], array $files = [], array $headers = [], ?string $body = null) use ($kernel): HttpResponse {
    app('session.store')->flush();
    $auth = app('auth');
    $auth->shouldUse('web');
    $auth->guard('web')->setUser(App\Models\User::findOrFail($user->id));
    app()->forgetInstance('current.workspace');
    $server = ['HTTP_ACCEPT' => 'application/json', 'HTTP_REFERER' => BASE_URL.'/cycles?team=CYC'] + $headers;
    if ($body !== null) {
        $server['CONTENT_TYPE'] = 'application/json';

        return $kernel->handle(Request::create(BASE_URL.$uri, $method, [], [], [], $server, $body));
    }

    return $kernel->handle(Request::create(BASE_URL.$uri, $method, $params, [], $files, $server));
};
$p36_ok = static function (HttpResponse $response, string $what): void {
    if (! in_array($response->getStatusCode(), [200, 201, 302, 303], true)) {
        throw new RuntimeException("{$what} answered HTTP {$response->getStatusCode()}: ".substr((string) $response->getContent(), 0, 400));
    }
};
$p36_scrub = static function (mixed $value) use (&$p36_scrub): mixed {
    if (is_array($value)) {
        return array_map($p36_scrub, $value);
    }
    if ($value instanceof stdClass) {
        foreach (get_object_vars($value) as $k => $v) {
            $value->{$k} = $p36_scrub($v);
        }

        return $value;
    }

    return is_string($value) ? preg_replace('#/storage/(\d+)/[^/]+$#', '/storage/$1/<file>', $value) : $value;
};
$p36_page = static function (App\Models\User $user, string $uri) use ($p36_request, $inertiaVersion): stdClass {
    $response = $p36_request($user, 'GET', $uri, [], [], [
        'HTTP_ACCEPT' => 'text/html, application/xhtml+xml',
        'HTTP_X_INERTIA' => 'true',
        'HTTP_X_INERTIA_VERSION' => $inertiaVersion,
        'HTTP_X_REQUESTED_WITH' => 'XMLHttpRequest',
    ]);
    if ($response->getStatusCode() !== 200) {
        throw new RuntimeException("GET {$uri} answered HTTP {$response->getStatusCode()}");
    }
    $page = json_decode((string) $response->getContent());

    return (object) ['component' => $page->component, 'props' => $page->props, 'url' => $page->url];
};
$p36_dump = static function (string $file, App\Models\User $user, string $uri) use ($p36_page, $p36_scrub, $outDir): void {
    write_fixture($outDir, $file, normalize_document($p36_scrub($p36_page($user, $uri)), 'root'));
};

// ---- the resources of the completed cycle (through the real routes) ----------------------------
$p36_at('2026-03-02 10:00:00');
$p36_ok($p36_request($sam, 'POST', '/cycles/2/resources?team=CYC', ['type' => 'link', 'name' => 'Retro notes', 'url' => 'https://example.com/retro']), 'POST link');
$p36_at('2026-03-02 10:05:00');
$p36_ok($p36_request($mia, 'POST', '/cycles/2/resources?team=CYC', ['type' => 'file'], [
    'file' => UploadedFile::fake()->create('report.pdf', 12, 'application/pdf'),
]), 'POST file');

// ---- the pages ---------------------------------------------------------------------------------
$p36_at('2026-03-04 12:00:00');
$p36_dump('inertia-cycles-index.json', $sam, '/cycles');
$p36_dump('inertia-cycles-index-design.json', $sam, '/cycles?team=dsg');
$p36_dump('inertia-cycles-index-view-current.json', $sam, '/cycles?view=current');
$p36_dump('inertia-cycles-index-view-upcoming.json', $sam, '/cycles?view=upcoming');
$p36_dump('inertia-cycles-index-view-completed.json', $sam, '/cycles?view=completed');
$p36_dump('inertia-cycles-index-view-bogus.json', $sam, '/cycles?view=whatever');
$p36_dump('inertia-cycles-index-sort-number-desc.json', $sam, '/cycles?sort=number_desc&team=CYC');
$p36_dump('inertia-cycles-index-sort-bogus.json', $sam, '/cycles?sort=name');
$p36_dump('inertia-cycles-index-unknown-team.json', $sam, '/cycles?team=nope');
$p36_dump('inertia-cycles-index-empty-team.json', $sam, '/cycles?team=EMP');
$p36_dump('inertia-cycles-index-no-team.json', $lone, '/cycles');

$p36_dump('inertia-cycles-show.json', $sam, '/cycles/3?team=CYC');
$p36_dump('inertia-cycles-show-past.json', $mia, '/cycles/1?team=cyc');
$p36_dump('inertia-cycles-show-completed.json', $sam, '/cycles/2?team=CYC');
$p36_dump('inertia-cycles-show-upcoming.json', $sam, '/cycles/4?team=CYC');
$p36_dump('inertia-cycles-show-empty.json', $sam, '/cycles/5?team=CYC');
$p36_dump('inertia-cycles-show-design.json', $sam, '/cycles/1?team=DSG');

$p36_errors = [];
foreach ([
    'show_without_team' => ['/cycles/3', $sam],
    'show_blank_team' => ['/cycles/3?team=', $sam],
    'show_unknown_team' => ['/cycles/3?team=NOPE', $sam],
    'show_team_of_another_workspace' => ['/cycles/1?team=OTH', $sam],
    'show_unknown_number' => ['/cycles/99?team=CYC', $sam],
    'show_number_of_another_team' => ['/cycles/1?team=EMP', $sam],
    'show_number_zero' => ['/cycles/0?team=CYC', $sam],
    'show_leading_zeros' => ['/cycles/0003?team=CYC', $sam],
    'show_not_a_number' => ['/cycles/abc?team=CYC', $sam],
    'show_number_beyond_u32' => ['/cycles/4294967296?team=CYC', $sam],
    'show_number_beyond_i64' => ['/cycles/99999999999999999999?team=CYC', $sam],
    'show_team_array' => ['/cycles/3?team[]=CYC', $sam],
] as $name => [$uri, $as]) {
    $response = $p36_request($as, 'GET', $uri);
    $body = json_decode((string) $response->getContent());
    $p36_errors[] = [
        'name' => $name, 'uri' => $uri, 'status' => $response->getStatusCode(),
        'body' => $response->getStatusCode() === 200 ? 'page' : normalize_document($body, 'root'),
    ];
}
write_fixture($outDir, 'cycles-show-errors.json', $p36_errors);

// ---- the writes --------------------------------------------------------------------------------
$p36_iso = static fn (?string $raw): ?string => $raw;
$p36_snap = static function (string $key) use ($p36_ws, $p36_iso): array {
    $team = App\Modules\Teams\Models\Team::query()->withoutGlobalScopes()->where('workspace_id', $p36_ws->id)->where('key', $key)->firstOrFail();

    return DB::table('cycles')->where('team_id', $team->id)->orderBy('number')->get()
        ->map(fn ($row): array => [
            'number' => (int) $row->number,
            'name' => $row->name,
            'description' => $row->description,
            'starts_at' => $p36_iso($row->starts_at),
            'ends_at' => $p36_iso($row->ends_at),
            'completed_at' => $p36_iso($row->completed_at),
            'created_at' => $p36_iso($row->created_at),
            'updated_at' => $p36_iso($row->updated_at),
        ])->all();
};
$p36_cases = [];
$p36_minute = 0;
$p36_who = ['sam' => $sam, 'dan' => $dan, 'mia' => $mia, 'gus' => $gus];
$p36_send = static function (string $name, string $who, string $method, string $uri, ?array $body, array $options = []) use (&$p36_cases, &$p36_minute, $p36_who, $p36_snap, $p36_request, $p36_at): void {
    $p36_at('2026-03-04 13:00:00');
    Carbon::setTestNow(Carbon::now()->addMinutes(++$p36_minute));
    $inertia = $options['inertia'] ?? false;
    $headers = $inertia ? ['HTTP_X_INERTIA' => 'true', 'HTTP_ACCEPT' => 'text/html, application/xhtml+xml'] : [];
    $response = $p36_request($p36_who[$who], $method, $uri, [], [], $headers, $body === null ? null : json_encode($body, JSON_THROW_ON_ERROR));

    $entry = ['name' => $name, 'as' => $who, 'at' => Carbon::now()->utc()->format('Y-m-d\TH:i:s\Z'), 'method' => $method, 'uri' => $uri,
        'inertia' => $inertia, 'body' => $body, 'status' => $response->getStatusCode()];
    if ($response->isRedirection()) {
        $entry['location'] = $response->headers->get('Location');
    } else {
        $json = json_decode((string) $response->getContent(), true);
        $entry['response'] = is_array($json) ? array_intersect_key($json, ['message' => 1, 'errors' => 1]) : '';
    }
    $entry['snapshots'] = [];
    foreach ($options['snap'] ?? ['CYC'] as $key) {
        $entry['snapshots'][$key] = $p36_snap($key);
    }
    $p36_cases[] = $entry;
};
$store = static fn (string $name, array $body, string $team = 'CYC', string $who = 'sam', array $options = []) => $p36_send($name, $who, 'POST', '/cycles'.($team === '' ? '' : "?team={$team}"), $body, $options + ['snap' => ['CYC', 'EMP']]);
$patch = static fn (string $name, int $number, array $body, string $team = 'CYC', string $who = 'sam', array $options = []) => $p36_send($name, $who, 'PATCH', "/cycles/{$number}".($team === '' ? '' : "?team={$team}"), $body, $options + ['snap' => ['CYC']]);
$dates = ['starts_at' => '2026-05-01', 'ends_at' => '2026-05-15'];

// Store.
$store('store_first_number_of_a_team', $dates, 'EMP');
$store('store_next_number', $dates);
$store('store_explicit_number_and_everything', $dates + ['name' => 'Explicit', 'number' => 20, 'description' => "Two\nlines"]);
$store('store_numbers_follow_the_highest', $dates);
$store('store_lowercase_team_key', $dates + ['name' => 'Lower'], 'cyc');
$store('store_blank_name_and_description_default', $dates + ['name' => '', 'description' => '']);
$store('store_name_255_is_accepted', $dates + ['name' => str_repeat('n', 255)]);
$store('store_same_day_is_accepted', ['starts_at' => '2026-06-01', 'ends_at' => '2026-06-01']);
$store('store_as_admin', $dates, 'CYC', 'dan');
$store('store_as_member', $dates, 'CYC', 'mia');
$store('store_as_guest', $dates, 'CYC', 'gus');
$store('store_numeric_string_number_is_accepted', $dates + ['number' => '40']);
$store('store_into_the_team_of_the_design_cycle', $dates, 'DSG', 'sam', ['snap' => ['CYC', 'DSG']]);
$p36_send('store_inertia_redirects_to_the_cycle', 'sam', 'POST', '/cycles?team=CYC', $dates, ['inertia' => true]);
$p36_send('store_inertia_invalid_goes_back', 'sam', 'POST', '/cycles?team=CYC', ['starts_at' => '2026-05-15', 'ends_at' => '2026-05-01'], ['inertia' => true]);
$store('store_without_team', $dates, '');
$store('store_blank_team', $dates, '%20');
$store('store_unknown_team', $dates, 'NOPE');
$store('store_team_of_another_workspace', $dates, 'OTH');
$store('store_team_missing_wins_over_invalid_body', [], '');
$store('store_unknown_team_wins_over_invalid_body', ['ends_at' => 'x'], 'NOPE');
$store('store_missing_dates', []);
$store('store_ends_before_starts', ['starts_at' => '2026-05-15', 'ends_at' => '2026-05-01']);
$store('store_dates_not_dates', ['starts_at' => 'someday', 'ends_at' => 'never']);
$store('store_starts_ok_ends_not_a_date', ['starts_at' => '2026-05-15', 'ends_at' => 'never']);
$store('store_impossible_day', ['starts_at' => '2026-02-30', 'ends_at' => '2026-03-15']);
$store('store_dates_null', ['starts_at' => null, 'ends_at' => null]);
$store('store_dates_arrays', ['starts_at' => ['2026-05-01'], 'ends_at' => ['2026-05-15']]);
$store('store_name_256', $dates + ['name' => str_repeat('n', 256)]);
$store('store_name_a_number', $dates + ['name' => 5]);
$store('store_description_a_number', $dates + ['description' => 5]);
$store('store_number_zero', $dates + ['number' => 0]);
$store('store_number_negative', $dates + ['number' => -3]);
$store('store_number_text', $dates + ['number' => 'abc']);
$store('store_number_fraction', $dates + ['number' => 2.5]);
$store('store_number_null_is_auto', $dates + ['number' => null]);
$store('store_all_invalid_at_once', ['name' => str_repeat('n', 256), 'number' => 0, 'starts_at' => 'x', 'ends_at' => 'y', 'description' => 7]);
// Where PHP is more permissive or fails, and the port answers differently (D33, the date rule, ranges).
$store('store_duplicate_number_is_a_500_in_php', $dates + ['number' => 3], 'CYC', 'sam', ['snap' => ['CYC']]);
$store('store_duplicate_number_of_another_team_is_fine', $dates + ['number' => 3], 'EMP', 'sam', ['snap' => ['EMP']]);
$store('store_date_with_a_time_is_accepted_by_php', ['starts_at' => '2026-07-01 10:00', 'ends_at' => '2026-07-15 18:30:15']);
$store('store_date_beyond_the_column_is_a_500_in_php', ['starts_at' => '2040-01-01', 'ends_at' => '2040-01-15']);
$store('store_number_beyond_u32_is_a_500_in_php', $dates + ['number' => 4294967296]);
$store('store_other_date_spellings_are_accepted_by_php', ['starts_at' => 'Aug 3 2026', 'ends_at' => '2026/08/17']);

// Update.
$patch('update_name', 3, ['name' => 'Renamed']);
$patch('update_noop_keeps_updated_at', 3, ['name' => 'Renamed']);
$patch('update_empty_body', 3, []);
$patch('update_description', 3, ['description' => 'Now with a description']);
$patch('update_description_null', 3, ['description' => null]);
$patch('update_description_blank_is_null', 3, ['description' => '']);
$patch('update_starts_at', 3, ['starts_at' => '2026-03-03']);
$patch('update_ends_at', 3, ['ends_at' => '2026-03-20']);
$patch('update_ends_before_starts_is_accepted', 3, ['starts_at' => '2026-04-01', 'ends_at' => '2026-03-01']);
$patch('update_completed_at', 1, ['completed_at' => '2026-02-16']);
$patch('update_completed_at_null', 1, ['completed_at' => null]);
$patch('update_everything_at_once', 4, ['name' => 'All', 'description' => 'D', 'starts_at' => '2026-04-02', 'ends_at' => '2026-04-16', 'completed_at' => '2026-04-10']);
$patch('update_lowercase_team_key', 5, ['name' => 'Fifth'], 'cyc');
$patch('update_number_and_team_are_ignored', 5, ['name' => 'Still fifth', 'number' => 99, 'team_id' => 99999, 'id' => 1]);
$patch('update_as_member', 5, ['name' => 'By a member'], 'CYC', 'mia');
$patch('update_as_guest', 5, ['name' => 'By a guest'], 'CYC', 'gus');
$patch('update_leading_zeros', 5, ['name' => 'Zeros']);
$p36_send('update_inertia_goes_back', 'sam', 'PATCH', '/cycles/5?team=CYC', ['name' => 'Back'], ['inertia' => true, 'snap' => ['CYC']]);
$p36_send('update_inertia_invalid_goes_back', 'sam', 'PATCH', '/cycles/5?team=CYC', ['name' => ''], ['inertia' => true, 'snap' => ['CYC']]);
$patch('update_name_null', 5, ['name' => null]);
$patch('update_name_blank', 5, ['name' => '']);
$patch('update_name_256', 5, ['name' => str_repeat('n', 256)]);
$patch('update_name_255', 5, ['name' => str_repeat('n', 255)]);
$patch('update_starts_at_null', 5, ['starts_at' => null]);
$patch('update_ends_at_not_a_date', 5, ['ends_at' => 'never']);
$patch('update_completed_at_not_a_date', 5, ['completed_at' => 'never']);
$patch('update_description_a_number', 5, ['description' => 5]);
$patch('update_all_invalid_at_once', 5, ['name' => '', 'starts_at' => 'x', 'ends_at' => 'y', 'completed_at' => 'z', 'description' => 7]);
$patch('update_unknown_number_with_invalid_body', 99, ['name' => '', 'starts_at' => 'x']);
$patch('update_number_of_another_team', 1, ['name' => 'x'], 'EMP');
$patch('update_without_team', 5, ['name' => 'x'], '');
$patch('update_unknown_team', 5, ['name' => 'x'], 'NOPE');
$patch('update_team_of_another_workspace', 1, ['name' => 'x'], 'OTH');
$patch('update_number_zero', 0, ['name' => 'x']);
$patch('update_date_with_a_time_is_accepted_by_php', 5, ['starts_at' => '2026-04-01 10:00:00']);
$patch('update_date_beyond_the_column_is_a_500_in_php', 5, ['ends_at' => '2040-01-01']);
$p36_send('update_number_beyond_i64', 'sam', 'PATCH', '/cycles/99999999999999999999?team=CYC', ['name' => 'x'], ['snap' => []]);
$p36_send('update_number_beyond_u32', 'sam', 'PATCH', '/cycles/4294967296?team=CYC', ['name' => 'x'], ['snap' => []]);
$p36_send('update_not_a_number', 'sam', 'PATCH', '/cycles/abc?team=CYC', ['name' => 'x'], ['snap' => []]);

write_fixture($outDir, 'cycles-write.json', $p36_cases);

DB::rollBack();
app()->forgetInstance('current.workspace');
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow('2026-01-15 12:00:00');
