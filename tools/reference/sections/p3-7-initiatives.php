<?php

declare(strict_types=1);

/*
 * Phase 3, Task 3.7: the initiatives web routes. PHP has no test for them, so these fixtures are
 * the whole contract.
 *
 *   GET    /initiatives                          (Inertia `initiatives/Index`)
 *   GET    /initiatives/{slug}                   (Inertia `initiatives/Show`)
 *   POST   /initiatives
 *   PATCH  /initiatives/{slug}
 *   POST   /initiatives/{slug}/projects
 *   DELETE /initiatives/{slug}/projects/{project}
 *
 * Fixtures:
 *   inertia-initiatives-index.json        pages of the index, one entry per query string
 *   inertia-initiatives-show.json         pages of the show route, every tab, with every kind of row
 *   inertia-initiatives-left.json         the same pages after a member left (PHP still shows them)
 *   initiatives-read-errors.json          the 404s
 *   initiatives-write.json                every write: the answer and the rows left behind
 *   inertia-initiatives-after-writes.json the show page of an initiative the writes re-ordered
 *
 * The Rust tests (tests/initiatives.rs) rebuild the same data step by step at the same instants:
 * keep the two in sync. Ids never reach a fixture: a request body names what it points at as
 * `@user.<who>`, `@init.<slug>` and `@project.<slug>`, and a snapshot reads every row back by names.
 * The random suffix of a new slug is written `<rand>`.
 */

use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;
use Symfony\Component\HttpFoundation\Response as HttpResponse;

DB::beginTransaction();
$p37_base = Carbon::parse('2026-03-02 09:00:00', 'UTC');
$p37_at = static function (int $minute) use ($p37_base): void {
    Carbon::setTestNow($p37_base->copy()->addMinutes($minute));
};
$p37_at(0);

// ---- the world --------------------------------------------------------------------------------
$p37_user = static function (string $name, string $email): App\Models\User {
    $user = new App\Models\User(['name' => $name, 'email' => $email, 'password' => 'password']);
    $user->forceFill(['email_verified_at' => Carbon::now()])->save();

    return $user;
};
$p37_at(1);
$p37_users = [
    'ola' => $p37_user('Ola Owner', 'ola@init.test'),
    'mia' => $p37_user('Mia Member', 'mia@init.test'),
    'leo' => $p37_user('Leo Leaver', 'leo@init.test'),
    'gus' => $p37_user('Gus Guest', 'gus@init.test'),
    'dan' => $p37_user('Dan Admin', 'dan@init.test'),
    'eve' => $p37_user('Eve Elsewhere', 'eve@init.test'),
    'ben' => $p37_user('Ben Beta', 'ben@init.test'),
    'zed' => $p37_user('Zed Empty', 'zed@init.test'),
];
$p37_at(2);
$p37_workspace = static function (string $name, string $slug, App\Models\User $owner, array $members): App\Modules\Workspaces\Models\Workspace {
    $workspace = App\Modules\Workspaces\Models\Workspace::create([
        'name' => $name, 'slug' => $slug, 'owner_user_id' => $owner->id, 'join_policy' => 'request',
    ]);
    foreach ($members as [$member, $role]) {
        App\Modules\Workspaces\Models\WorkspaceMember::create([
            'workspace_id' => $workspace->id, 'user_id' => $member->id, 'role' => $role, 'joined_at' => Carbon::now(),
        ]);
    }

    return $workspace;
};
$p37_a = $p37_workspace('Init Lab', 'p37-init-lab', $p37_users['ola'], [
    [$p37_users['ola'], 'owner'], [$p37_users['mia'], 'member'], [$p37_users['leo'], 'member'],
    [$p37_users['gus'], 'guest'], [$p37_users['dan'], 'admin'],
]);
$p37_b = $p37_workspace('Beta Init', 'p37-beta-init', $p37_users['ben'], [[$p37_users['ben'], 'owner'], [$p37_users['eve'], 'member']]);
$p37_c = $p37_workspace('Empty Init', 'p37-empty-init', $p37_users['zed'], [[$p37_users['zed'], 'owner']]);

$p37_at(3);
app()->instance('current.workspace', $p37_a);
$p37_core = app(App\Modules\Teams\Support\TeamProvisioner::class)->create($p37_a, 'Core', 'PRJ');
app()->instance('current.workspace', $p37_b);
$p37_ops = app(App\Modules\Teams\Support\TeamProvisioner::class)->create($p37_b, 'Ops', 'OPS');
app()->forgetInstance('current.workspace');
$p37_states = App\Modules\Teams\Models\WorkflowState::query()->where('team_id', $p37_core->id)->get()->keyBy('name');

$p37_at(4);
$p37_project = static function (App\Modules\Workspaces\Models\Workspace $workspace, array $fields): App\Modules\Projects\Models\Project {
    $project = new App\Modules\Projects\Models\Project();
    $project->forceFill($fields + ['workspace_id' => $workspace->id, 'creator_user_id' => $workspace->owner_user_id])->save();

    return $project;
};
$p37_projects = [
    'alpha' => $p37_project($p37_a, ['name' => 'Alpha', 'slug' => 'alpha', 'state' => 'started', 'lead_user_id' => $p37_users['mia']->id, 'color' => '#0ea5e9', 'icon' => 'rocket', 'target_date' => '2026-04-01']),
    'beta' => $p37_project($p37_a, ['name' => 'Beta', 'slug' => 'beta', 'state' => 'planned', 'lead_user_id' => $p37_users['leo']->id, 'color' => '#f97316']),
    'gamma' => $p37_project($p37_a, ['name' => 'Gamma', 'slug' => 'gamma']),
    'delta' => $p37_project($p37_a, ['name' => 'Delta', 'slug' => 'delta', 'state' => 'started']),
    'free' => $p37_project($p37_a, ['name' => 'Free', 'slug' => 'free', 'color' => '#a855f7', 'icon' => 'globe']),
    'zeta' => $p37_project($p37_a, ['name' => 'Zeta', 'slug' => 'zeta', 'lead_user_id' => $p37_users['ola']->id]),
    'bproj' => $p37_project($p37_b, ['name' => 'B Project', 'slug' => 'p37-bproj', 'lead_user_id' => $p37_users['ben']->id]),
];

$p37_at(5);
$p37_number = 0;
$p37_issue = static function (App\Modules\Projects\Models\Project $project, string $state, array $extra = []) use (&$p37_number, $p37_core, $p37_states, $p37_a, $p37_users): App\Modules\Issues\Models\Issue {
    $issue = new App\Modules\Issues\Models\Issue();
    $issue->forceFill([
        'workspace_id' => $p37_a->id, 'team_id' => $p37_core->id, 'number' => ++$p37_number, 'title' => "Issue {$p37_number}",
        'workflow_state_id' => $p37_states[$state]->id, 'creator_user_id' => $p37_users['ola']->id, 'project_id' => $project->id,
    ] + $extra)->save();

    return $issue;
};
$p37_issue($p37_projects['alpha'], 'Done', ['completed_at' => '2026-03-01 10:00:00']);
$p37_issue($p37_projects['alpha'], 'Done', ['completed_at' => '2026-03-01 11:00:00', 'archived_at' => '2026-03-01 12:00:00']);
$p37_issue($p37_projects['alpha'], 'Todo');
$p37_issue($p37_projects['alpha'], 'Todo')->delete();
$p37_issue($p37_projects['beta'], 'Done', ['completed_at' => '2026-03-01 10:00:00']);
$p37_issue($p37_projects['beta'], 'Todo');
$p37_issue($p37_projects['beta'], 'In Progress');
$p37_issue($p37_projects['zeta'], 'Done', ['completed_at' => '2026-03-01 10:00:00']);
for ($p37_i = 0; $p37_i < 7; $p37_i++) {
    $p37_issue($p37_projects['zeta'], 'Todo');
}
$p37_core->update(['issue_counter' => $p37_number]);

$p37_at(6);
$p37_initiative = static function (App\Modules\Workspaces\Models\Workspace $workspace, array $fields): App\Modules\Initiatives\Models\Initiative {
    $initiative = new App\Modules\Initiatives\Models\Initiative();
    $initiative->forceFill($fields + ['workspace_id' => $workspace->id])->save();

    return $initiative;
};
$p37_long = 'Crecimiento del ñandú <b>sin límites</b>: '.str_repeat('una descripción larguísima que sigue y sigue. ', 8).'El final.';
$p37_inits = [];
$p37_inits['binit'] = $p37_initiative($p37_b, ['name' => 'B Init', 'slug' => 'b-init', 'state' => 'active', 'owner_user_id' => $p37_users['ben']->id]);
$p37_inits['growth'] = $p37_initiative($p37_a, [
    'name' => 'Growth', 'slug' => 'growth', 'description' => $p37_long, 'state' => 'active', 'owner_user_id' => $p37_users['ola']->id,
    'color' => '#0ea5e9', 'icon' => 'rocket', 'start_date' => '2026-01-01', 'target_date' => '2026-12-31', 'sort_order' => 0,
]);
$p37_inits['platform'] = $p37_initiative($p37_a, [
    'name' => 'Platform', 'slug' => 'platform', 'description' => 'Short', 'state' => 'planned', 'owner_user_id' => $p37_users['leo']->id,
    'parent_initiative_id' => $p37_inits['growth']->id, 'sort_order' => 1,
]);
$p37_inits['sub'] = $p37_initiative($p37_a, ['name' => 'Platform Sub', 'slug' => 'sub', 'state' => 'active', 'parent_initiative_id' => $p37_inits['platform']->id]);
$p37_inits['retro'] = $p37_initiative($p37_a, [
    'name' => 'Retro', 'slug' => 'retro', 'description' => '', 'state' => 'completed', 'color' => '#64748b',
    'completed_at' => '2026-02-20 10:00:00',
]);
$p37_inits['dropped'] = $p37_initiative($p37_a, [
    'name' => 'Dropped', 'slug' => 'dropped', 'state' => 'canceled', 'owner_user_id' => $p37_users['mia']->id,
    'completed_at' => '2026-02-10 08:30:00', 'sort_order' => 5,
]);
$p37_inits['another'] = $p37_initiative($p37_a, ['name' => 'Another', 'slug' => 'another', 'state' => 'active', 'owner_user_id' => $p37_users['mia']->id]);
$p37_inits['half'] = $p37_initiative($p37_a, ['name' => 'Half', 'slug' => 'half', 'state' => 'planned', 'sort_order' => 3]);
$p37_inits['orphan'] = $p37_initiative($p37_a, [
    'name' => 'Orphan', 'slug' => 'orphan', 'state' => 'active', 'owner_user_id' => $p37_users['eve']->id,
    'parent_initiative_id' => $p37_inits['binit']->id, 'sort_order' => 2,
]);
$p37_inits['zkid'] = $p37_initiative($p37_a, ['name' => 'Zed Kid', 'slug' => 'zkid', 'state' => 'planned', 'parent_initiative_id' => $p37_inits['growth']->id, 'color' => '#ec4899', 'icon' => 'star']);
$p37_inits['att'] = $p37_initiative($p37_a, ['name' => 'Att', 'slug' => 'att', 'state' => 'planned']);
$p37_inits['upd'] = $p37_initiative($p37_a, ['name' => 'Upd', 'slug' => 'upd', 'state' => 'planned']);
$p37_inits['finished'] = $p37_initiative($p37_a, ['name' => 'Finished', 'slug' => 'finished', 'state' => 'completed', 'completed_at' => '2026-01-10 08:00:00']);

$p37_at(7);
$p37_link = static function (string $initiative, string $project, int $order) use ($p37_inits, $p37_projects): void {
    DB::table('initiative_projects')->insert([
        'initiative_id' => $p37_inits[$initiative]->id, 'project_id' => $p37_projects[$project]->id, 'sort_order' => $order,
        'created_at' => Carbon::now(), 'updated_at' => Carbon::now(),
    ]);
};
// The trashed project and B's project are linked on purpose: the pages must show neither.
foreach ([['growth', 'alpha', 1], ['growth', 'beta', 2], ['growth', 'gamma', 3], ['growth', 'delta', 9], ['growth', 'bproj', 20],
    ['platform', 'beta', 1], ['platform', 'alpha', 1], ['half', 'zeta', 1], ['dropped', 'free', 0]] as [$p37_i, $p37_p, $p37_o]) {
    $p37_link($p37_i, $p37_p, $p37_o);
}

$p37_at(8);
foreach ([['mia', 'lead'], ['leo', 'member'], ['eve', 'member']] as [$p37_who, $p37_role]) {
    $p37_member = new App\Modules\Initiatives\Models\InitiativeMember();
    $p37_member->forceFill(['initiative_id' => $p37_inits['growth']->id, 'user_id' => $p37_users[$p37_who]->id, 'role' => $p37_role, 'joined_at' => Carbon::now()])->save();
}

$p37_at(9);
$p37_projects['delta']->delete();

// ---- requests ---------------------------------------------------------------------------------
$p37_start = Carbon::parse('2026-03-10 12:00:00', 'UTC');
Carbon::setTestNow($p37_start);

$p37_resolve = static function (mixed $value) use (&$p37_resolve, $p37_users, $p37_inits, $p37_projects): mixed {
    if (is_array($value)) {
        return array_map($p37_resolve, $value);
    }
    // `#@kind.name` is the id as text.
    if (is_string($value) && str_starts_with($value, '#@')) {
        return (string) $p37_resolve(substr($value, 1));
    }
    if (! is_string($value) || ! str_starts_with($value, '@')) {
        return $value;
    }
    [$kind, $name] = explode('.', substr($value, 1), 2);

    return match ($kind) {
        'user' => $p37_users[$name]->id,
        'init' => $p37_inits[$name]->id,
        'project' => $p37_projects[$name]->id,
    };
};
$p37_text = static fn (string $uri): string => preg_replace_callback('~@(user|init|project)\.([a-z]+)~', static fn (array $m): string => (string) $p37_resolve($m[0]), $uri);

$p37_request = static function (App\Models\User $user, string $method, string $uri, ?array $body = null, array $headers = []) use ($kernel, $p37_resolve, $p37_text): HttpResponse {
    app('session.store')->flush();
    $auth = app('auth');
    $auth->shouldUse('web');
    $auth->guard('web')->setUser(App\Models\User::findOrFail($user->id));
    $server = ['HTTP_REFERER' => BASE_URL.'/initiatives/growth'] + $headers;
    $payload = null;
    if ($body !== null) {
        $server['CONTENT_TYPE'] = 'application/json';
        $payload = json_encode($p37_resolve($body), JSON_THROW_ON_ERROR);
    }

    return http($kernel, $method, $p37_text($uri), $server, $payload);
};
$p37_page_headers = ['HTTP_ACCEPT' => 'text/html, application/xhtml+xml', 'HTTP_X_INERTIA' => 'true', 'HTTP_X_INERTIA_VERSION' => $inertiaVersion, 'HTTP_X_REQUESTED_WITH' => 'XMLHttpRequest'];

/** A page as `{name, uri, status, page}`; `owner=<id>` and the `filters.owner` id are named by the user. */
$p37_page = static function (string $name, App\Models\User $user, string $uri) use ($p37_request, $p37_page_headers, $p37_users): array {
    $response = $p37_request($user, 'GET', $uri, null, $p37_page_headers);
    if ($response->getStatusCode() !== 200) {
        throw new RuntimeException("GET {$uri} answered HTTP {$response->getStatusCode()}");
    }
    $page = json_decode((string) $response->getContent());
    $shown = preg_replace_callback('~@user\.([a-z]+)~', static fn (array $m): string => $m[0], $uri);
    foreach ($p37_users as $who => $u) {
        if (isset($page->props->filters->owner) && $page->props->filters->owner === $u->id) {
            $page->props->filters->owner = "<user:{$who}>";
        }
    }
    $page->url = preg_replace('~owner=\d+~', 'owner=<id>', $page->url);
    // The random suffix of a slug the writes made is not stable.
    $scrub = static function (mixed $value) use (&$scrub): mixed {
        if (is_array($value)) {
            return array_map($scrub, $value);
        }
        if ($value instanceof stdClass) {
            foreach (get_object_vars($value) as $k => $v) {
                $value->{$k} = $k === 'slug' && is_string($v) ? preg_replace('~-[a-z0-9]{6}$~', '-<rand>', $v) : $scrub($v);
            }
        }

        return $value;
    };
    $page->props = $scrub($page->props);

    return ['name' => $name, 'uri' => $shown, 'status' => 200, 'page' => normalize_document((object) ['component' => $page->component, 'props' => $page->props, 'url' => $page->url], 'root')];
};
$p37_error = static function (string $name, App\Models\User $user, string $uri) use ($p37_request): array {
    $response = $p37_request($user, 'GET', $uri, null, ['HTTP_ACCEPT' => 'application/json']);
    $json = json_decode((string) $response->getContent(), true);

    return ['name' => $name, 'uri' => $uri, 'status' => $response->getStatusCode(), 'body' => is_array($json) ? array_intersect_key($json, ['message' => 1]) : $json];
};

$ola = $p37_users['ola'];
$p37_index = [];
foreach ([
    'all' => '/initiatives',
    'state_active' => '/initiatives?state=active',
    'state_upper_case' => '/initiatives?state=ACTIVE',
    'state_unknown' => '/initiatives?state=bogus',
    'state_empty' => '/initiatives?state=',
    'state_completed_owner_nobody_matches' => '/initiatives?state=completed&owner=@user.ola',
    'owner_mia' => '/initiatives?owner=@user.mia',
    'owner_not_digits' => '/initiatives?owner=abc',
    'owner_negative' => '/initiatives?owner=-1',
    'owner_fraction' => '/initiatives?owner=1.5',
    'owner_empty' => '/initiatives?owner=',
    'owner_zero' => '/initiatives?owner=0',
    'owner_huge' => '/initiatives?owner=99999999999999999999',
    'state_and_owner_as_arrays' => '/initiatives?state[]=active&owner[]=1',
    'state_planned_owner_leo' => '/initiatives?state=planned&owner=@user.leo',
] as $p37_name => $p37_uri) {
    $p37_index[] = $p37_page($p37_name, $ola, $p37_uri);
}
$p37_index[] = $p37_page('empty_workspace', $p37_users['zed'], '/initiatives');
$p37_index[] = $p37_page('as_guest', $p37_users['gus'], '/initiatives');
write_fixture($outDir, 'inertia-initiatives-index.json', $p37_index);

$p37_show = [];
foreach ([
    'growth' => '/initiatives/growth',
    'growth_projects_tab' => '/initiatives/growth?tab=projects',
    'growth_activity_tab' => '/initiatives/growth?tab=activity',
    'growth_overview_tab' => '/initiatives/growth?tab=overview',
    'growth_unknown_tab' => '/initiatives/growth?tab=bogus',
    'growth_tab_as_array' => '/initiatives/growth?tab[]=projects',
    'platform' => '/initiatives/platform',
    'sub' => '/initiatives/sub',
    'retro' => '/initiatives/retro',
    'dropped' => '/initiatives/dropped',
    'half' => '/initiatives/half',
    'orphan' => '/initiatives/orphan',
    'zkid' => '/initiatives/zkid',
    'att' => '/initiatives/att',
] as $p37_name => $p37_uri) {
    $p37_show[] = $p37_page($p37_name, $ola, $p37_uri);
}
$p37_show[] = $p37_page('growth_as_guest', $p37_users['gus'], '/initiatives/growth');
write_fixture($outDir, 'inertia-initiatives-show.json', $p37_show);

$p37_errors = [];
foreach ([
    'unknown' => '/initiatives/nope',
    'of_another_workspace' => '/initiatives/b-init',
    'upper_case_slug' => '/initiatives/GROWTH',
    'sub_path_is_not_a_route' => '/initiatives/growth/projects',
] as $p37_name => $p37_uri) {
    $p37_errors[] = $p37_error($p37_name, $ola, $p37_uri);
}
$p37_errors[] = $p37_error('own_slug_in_an_empty_workspace', $p37_users['zed'], '/initiatives/growth');
write_fixture($outDir, 'initiatives-read-errors.json', $p37_errors);

// ---- the leaver: a member who left shows nowhere in the port (D46); PHP still shows the user --
App\Modules\Workspaces\Models\WorkspaceMember::query()->where('workspace_id', $p37_a->id)->where('user_id', $p37_users['leo']->id)->delete();
$p37_left = [
    $p37_page('index', $ola, '/initiatives'),
    $p37_page('index_filtered_by_the_leaver', $ola, '/initiatives?owner=@user.leo'),
    $p37_page('growth', $ola, '/initiatives/growth'),
    $p37_page('platform', $ola, '/initiatives/platform'),
    $p37_page('orphan', $ola, '/initiatives/orphan'),
];
write_fixture($outDir, 'inertia-initiatives-left.json', $p37_left);

// ---- the writes -------------------------------------------------------------------------------
$p37_iso = static fn ($date): ?string => $date === null ? null : Carbon::parse($date, 'UTC')->utc()->format('Y-m-d\TH:i:s\Z');
$p37_slug = static fn (?string $slug): ?string => $slug === null ? null : preg_replace('~-[a-z0-9]{6}$~', '-<rand>', $slug);
$p37_email = static fn (?int $id): ?string => $id === null ? null : DB::table('users')->where('id', $id)->value('email');
$p37_snap = static function () use ($p37_a, $p37_b, $p37_iso, $p37_slug, $p37_email): array {
    $slugOf = static fn (?int $id): ?string => $id === null ? null : DB::table('initiatives')->where('id', $id)->value('slug');
    $rows = DB::table('initiatives')->whereIn('workspace_id', [$p37_a->id, $p37_b->id])->orderBy('id')->get()
        ->map(fn ($r): array => [
            'workspace' => $r->workspace_id === $p37_a->id ? 'a' : 'b',
            'slug' => $p37_slug($r->slug),
            'name' => $r->name,
            'description' => $r->description,
            'color' => $r->color,
            'icon' => $r->icon,
            'state' => $r->state,
            'owner' => $p37_email($r->owner_user_id),
            'parent' => $p37_slug($slugOf($r->parent_initiative_id)),
            'start_date' => $r->start_date,
            'target_date' => $r->target_date,
            'completed_at' => $p37_iso($r->completed_at),
            'sort_order' => (int) $r->sort_order,
            'created_at' => $p37_iso($r->created_at),
            'updated_at' => $p37_iso($r->updated_at),
        ])->all();
    $position = array_flip(DB::table('initiatives')->whereIn('workspace_id', [$p37_a->id, $p37_b->id])->orderBy('id')->pluck('id')->all());
    $links = DB::table('initiative_projects')->orderBy('id')->get()
        ->map(fn ($l): array => [
            'initiative' => $position[$l->initiative_id] ?? null,
            'project' => DB::table('projects')->where('id', $l->project_id)->value('slug'),
            'sort_order' => (int) $l->sort_order,
            'created_at' => $p37_iso($l->created_at),
            'updated_at' => $p37_iso($l->updated_at),
        ])->all();
    $members = DB::table('initiative_members')->count();

    return ['initiatives' => $rows, 'links' => $links, 'members' => $members];
};

/** What changed since the last snapshot: the rows (by position) that are new or differ, the links likewise (by initiative position and project), and the keys of the links removed. */
$p37_before = $p37_snap();
$p37_baseline = $p37_before;
$p37_delta = static function () use (&$p37_before, $p37_snap): array {
    $now = $p37_snap();
    $rows = [];
    foreach ($now['initiatives'] as $i => $row) {
        if (! isset($p37_before['initiatives'][$i]) || $p37_before['initiatives'][$i] !== $row) {
            $rows[] = [$i, $row];
        }
    }
    $key = static fn (array $l): string => $l['initiative'].'|'.$l['project'];
    $was = array_column(array_map(static fn (array $l): array => [$key($l), $l], $p37_before['links']), 1, 0);
    $is = array_column(array_map(static fn (array $l): array => [$key($l), $l], $now['links']), 1, 0);
    $links = [];
    foreach ($is as $k => $l) {
        if (! isset($was[$k]) || $was[$k] !== $l) {
            $links[] = $l;
        }
    }
    $removed = array_values(array_diff(array_keys($was), array_keys($is)));
    $delta = ['initiatives' => $rows, 'links' => $links, 'links_removed' => $removed, 'members' => $now['members']];
    $p37_before = $now;

    return $delta;
};

$p37_cases = [];
$p37_minute = 0;
$p37_send = static function (string $name, string $who, string $method, string $uri, ?array $body, array $options = []) use (&$p37_cases, &$p37_minute, $p37_start, $p37_users, $p37_request, $p37_slug, $p37_delta, $flashErrors, $p37_page_headers): void {
    Carbon::setTestNow($p37_start->copy()->addMinutes(++$p37_minute));
    $inertia = $options['inertia'] ?? false;
    $headers = $inertia ? $p37_page_headers : ['HTTP_ACCEPT' => 'application/json'];
    $response = $p37_request($p37_users[$who], $method, $uri, $body, $headers);
    $raw = (string) $response->getContent();

    $entry = ['name' => $name, 'as' => $who, 'at' => Carbon::now()->utc()->format('Y-m-d\TH:i:s\Z'), 'method' => $method, 'uri' => $uri,
        'inertia' => $inertia, 'body' => $body, 'status' => $response->getStatusCode()];
    if ($response->isRedirection()) {
        $entry['location'] = $p37_slug((string) $response->headers->get('Location'));
        $flashed = app('session.store')->get('errors');
        if ($flashed !== null) {
            $entry['errors'] = $flashErrors($flashed);
        }
    } else {
        $json = json_decode($raw, true);
        $entry['response'] = is_array($json) ? array_intersect_key($json, ['message' => 1, 'errors' => 1]) : '';
    }
    $entry['changes'] = $p37_delta();
    $p37_cases[] = $entry;
};
$p37_store = static fn (string $name, array $body, string $who = 'ola', array $options = []) => $p37_send($name, $who, 'POST', '/initiatives', $body, $options);
$p37_patch = static fn (string $name, string $slug, array $body, string $who = 'ola', array $options = []) => $p37_send($name, $who, 'PATCH', "/initiatives/{$slug}", $body, $options);
$p37_attach = static fn (string $name, string $slug, array $body, string $who = 'ola', array $options = []) => $p37_send($name, $who, 'POST', "/initiatives/{$slug}/projects", $body, $options);
$p37_detach = static fn (string $name, string $slug, string $project, string $who = 'ola', array $options = []) => $p37_send($name, $who, 'DELETE', "/initiatives/{$slug}/projects/{$project}", null, $options);

// Create.
$p37_store('create_minimal', ['name' => 'Minimal']);
$p37_store('create_name_slugged', ['name' => '  Ünï Cödé & Co.  ']);
$p37_store('create_symbols_only_name_slugs_to_initiative', ['name' => '!!!']);
$p37_store('create_full', ['name' => 'Full', 'description' => "Line one\nLine two", 'state' => 'active', 'owner_user_id' => '@user.mia',
    'parent_initiative_id' => '@init.growth', 'color' => '#112233', 'icon' => 'bolt', 'start_date' => '2026-03-01', 'target_date' => '2026-06-30']);
$p37_store('create_completed_stamps', ['name' => 'Completed at birth', 'state' => 'completed']);
$p37_store('create_canceled_stamps', ['name' => 'Canceled at birth', 'state' => 'canceled']);
$p37_store('create_active_does_not_stamp', ['name' => 'Active', 'state' => 'active']);
$p37_store('create_planned_does_not_stamp', ['name' => 'Planned', 'state' => 'planned']);
$p37_store('create_blank_optional_fields_are_null', ['name' => 'Blank', 'description' => '', 'color' => '', 'icon' => '', 'state' => '', 'owner_user_id' => '', 'parent_initiative_id' => '', 'start_date' => '', 'target_date' => '']);
$p37_store('create_nulls', ['name' => 'Nulls', 'description' => null, 'color' => null, 'icon' => null, 'state' => null, 'owner_user_id' => null, 'parent_initiative_id' => null]);
$p37_store('create_parent_of_another_workspace_is_stored_null', ['name' => 'Foreign parent', 'parent_initiative_id' => '@init.binit']);
$p37_store('create_parent_unknown_is_stored_null', ['name' => 'Unknown parent', 'parent_initiative_id' => 999999]);
$p37_store('create_parent_negative_is_stored_null', ['name' => 'Negative parent', 'parent_initiative_id' => -5]);
$p37_store('create_parent_as_text_number', ['name' => 'Text parent', 'parent_initiative_id' => '#@init.platform']);
$p37_store('create_owner_as_text_number', ['name' => 'Text owner', 'owner_user_id' => '#@user.mia']);
$p37_store('create_as_guest', ['name' => 'By a guest'], 'gus');
$p37_store('create_as_admin', ['name' => 'By an admin'], 'dan');
$p37_store('create_as_member', ['name' => 'By a member'], 'mia');
$p37_store('create_the_same_name_twice', ['name' => 'Minimal']);
$p37_store('create_name_200_is_accepted', ['name' => str_repeat('n', 200)]);
$p37_store('create_color_9_icon_64_are_accepted', ['name' => 'Limits', 'color' => str_repeat('c', 9), 'icon' => str_repeat('i', 64)]);
$p37_store('create_slug_and_the_rest_in_the_body_are_ignored', ['name' => 'Sneaky', 'slug' => 'chosen', 'workspace_id' => 99999, 'sort_order' => 7, 'completed_at' => '2026-01-01']);
$p37_send('create_inertia_redirects_to_the_initiative', 'ola', 'POST', '/initiatives', ['name' => 'From the page'], ['inertia' => true]);
$p37_send('create_inertia_invalid_goes_back', 'ola', 'POST', '/initiatives', [], ['inertia' => true]);
// Create, refused.
$p37_store('create_missing_name', []);
$p37_store('create_blank_name', ['name' => '']);
$p37_store('create_name_201', ['name' => str_repeat('n', 201)]);
$p37_store('create_name_not_a_string', ['name' => ['a']]);
$p37_store('create_name_a_number', ['name' => 12345]);
$p37_store('create_description_not_a_string', ['name' => 'x', 'description' => ['a']]);
$p37_store('create_bad_state', ['name' => 'x', 'state' => 'done']);
$p37_store('create_state_upper_case', ['name' => 'x', 'state' => 'ACTIVE']);
$p37_store('create_color_10', ['name' => 'x', 'color' => str_repeat('c', 10)]);
$p37_store('create_icon_65', ['name' => 'x', 'icon' => str_repeat('i', 65)]);
$p37_store('create_bad_start_date', ['name' => 'x', 'start_date' => 'someday']);
$p37_store('create_bad_target_date', ['name' => 'x', 'target_date' => 'someday']);
$p37_store('create_owner_not_an_integer', ['name' => 'x', 'owner_user_id' => 'mia']);
$p37_store('create_owner_a_fraction', ['name' => 'x', 'owner_user_id' => 1.5]);
$p37_store('create_parent_not_an_integer', ['name' => 'x', 'parent_initiative_id' => 'growth']);
$p37_store('create_parent_a_fraction', ['name' => 'x', 'parent_initiative_id' => 1.5]);
$p37_store('create_several_invalid_fields', ['name' => '', 'state' => 'done', 'color' => str_repeat('c', 10), 'owner_user_id' => 'x']);
// Create, where PHP accepts any user as the owner (decision D22: here only a member of the workspace).
$p37_store('create_owner_of_no_user', ['name' => 'x', 'owner_user_id' => 999999]);
$p37_store('create_owner_who_is_not_a_member_is_accepted_by_php', ['name' => 'D22 eve', 'owner_user_id' => '@user.eve']);
$p37_store('create_owner_of_another_workspace_is_accepted_by_php', ['name' => 'D22 ben', 'owner_user_id' => '@user.ben']);
$p37_store('create_owner_zero', ['name' => 'x', 'owner_user_id' => 0]);
$p37_store('create_owner_negative', ['name' => 'x', 'owner_user_id' => -1]);

// Update, one field at a time.
$p37_patch('update_name', 'upd', ['name' => 'Upd renamed']);
$p37_patch('update_name_noop_writes_nothing', 'upd', ['name' => 'Upd renamed']);
$p37_patch('update_empty_body', 'upd', []);
$p37_patch('update_description', 'upd', ['description' => 'A body']);
$p37_patch('update_description_cleared', 'upd', ['description' => null]);
$p37_patch('update_description_blank_is_null', 'upd', ['description' => '']);
$p37_patch('update_color', 'upd', ['color' => '#00ff00']);
$p37_patch('update_icon', 'upd', ['icon' => 'star']);
$p37_patch('update_icon_cleared', 'upd', ['icon' => null]);
$p37_patch('update_start_date', 'upd', ['start_date' => '2026-03-01']);
$p37_patch('update_target_date', 'upd', ['target_date' => '2026-06-30']);
$p37_patch('update_dates_cleared', 'upd', ['start_date' => null, 'target_date' => null]);
$p37_patch('update_owner', 'upd', ['owner_user_id' => '@user.mia']);
$p37_patch('update_owner_cleared', 'upd', ['owner_user_id' => null]);
$p37_patch('update_slug_and_the_rest_in_the_body_are_ignored', 'upd', ['slug' => 'hijack', 'workspace_id' => 99999, 'sort_order' => 5, 'name' => 'Upd 2']);
$p37_patch('update_many_fields_at_once', 'upd', ['name' => 'Everything', 'description' => 'All of it', 'state' => 'active', 'owner_user_id' => '@user.dan',
    'color' => '#abcdef', 'icon' => 'bolt', 'start_date' => '2026-04-01', 'target_date' => '2026-09-01']);
// The completion rule.
$p37_patch('update_state_planned', 'upd', ['state' => 'planned']);
$p37_patch('update_state_completed_stamps', 'upd', ['state' => 'completed']);
$p37_patch('update_state_canceled_keeps_the_existing_stamp', 'upd', ['state' => 'canceled']);
$p37_patch('update_state_completed_again_keeps_the_stamp', 'upd', ['state' => 'completed']);
$p37_patch('update_back_to_active_clears_the_stamp', 'upd', ['state' => 'active']);
$p37_patch('update_state_canceled_stamps', 'upd', ['state' => 'canceled']);
$p37_patch('update_back_to_planned_clears_the_stamp', 'upd', ['state' => 'planned']);
$p37_patch('update_same_state_clears_a_stamp_nobody_set', 'upd', ['state' => 'planned']);
$p37_patch('update_finished_to_canceled_keeps_its_old_stamp', 'finished', ['state' => 'canceled']);
$p37_patch('update_finished_back_to_planned_clears_it', 'finished', ['state' => 'planned']);
$p37_patch('update_explicit_completed_at_with_a_state_wins', 'upd', ['state' => 'active', 'completed_at' => '2026-03-05']);
$p37_patch('update_explicit_completed_at_alone', 'upd', ['completed_at' => '2026-03-06 07:08:09']);
$p37_patch('update_explicit_completed_at_null_with_completed', 'upd', ['state' => 'completed', 'completed_at' => null]);
$p37_patch('update_explicit_completed_at_cleared', 'upd', ['completed_at' => null]);
$p37_patch('update_explicit_completed_at_iso', 'upd', ['completed_at' => '2026-03-07T08:09:10Z']);
// Parents.
$p37_patch('update_parent_own_workspace', 'upd', ['parent_initiative_id' => '@init.growth']);
$p37_patch('update_parent_itself_is_null', 'upd', ['parent_initiative_id' => '@init.upd']);
$p37_patch('update_parent_again', 'upd', ['parent_initiative_id' => '@init.platform']);
$p37_patch('update_parent_of_another_workspace_is_null', 'upd', ['parent_initiative_id' => '@init.binit']);
$p37_patch('update_parent_unknown_is_null', 'upd', ['parent_initiative_id' => 999999]);
$p37_patch('update_parent_negative_is_null', 'upd', ['parent_initiative_id' => -1]);
$p37_patch('update_parent_set_then_cleared', 'upd', ['parent_initiative_id' => '@init.growth']);
$p37_patch('update_parent_cleared', 'upd', ['parent_initiative_id' => null]);
$p37_patch('update_a_cycle_a_to_b', 'att', ['parent_initiative_id' => '@init.upd']);
$p37_patch('update_a_cycle_b_to_a_is_accepted', 'upd', ['parent_initiative_id' => '@init.att']);
$p37_patch('update_a_cycle_through_growth_and_its_child', 'growth', ['parent_initiative_id' => '@init.platform']);
// Roles and the page's own requests.
$p37_patch('update_as_guest', 'finished', ['icon' => 'guest'], 'gus');
$p37_patch('update_as_admin', 'finished', ['icon' => 'admin'], 'dan');
$p37_patch('update_as_member', 'finished', ['icon' => 'member'], 'mia');
$p37_send('update_inertia_goes_back', 'ola', 'PATCH', '/initiatives/finished', ['icon' => 'page'], ['inertia' => true]);
$p37_send('update_inertia_invalid_goes_back', 'ola', 'PATCH', '/initiatives/finished', ['state' => 'done'], ['inertia' => true]);
// Update, refused or odd.
$p37_patch('update_name_null', 'upd', ['name' => null]);
$p37_patch('update_name_blank', 'upd', ['name' => '']);
$p37_patch('update_name_201', 'upd', ['name' => str_repeat('n', 201)]);
$p37_patch('update_bad_state', 'upd', ['state' => 'done']);
$p37_patch('update_state_null', 'upd', ['state' => null]);
$p37_patch('update_color_null', 'upd', ['color' => null]);
$p37_patch('update_color_blank', 'upd', ['color' => '']);
$p37_patch('update_color_10', 'upd', ['color' => str_repeat('c', 10)]);
$p37_patch('update_icon_65', 'upd', ['icon' => str_repeat('i', 65)]);
$p37_patch('update_bad_start_date', 'upd', ['start_date' => 'someday']);
$p37_patch('update_bad_completed_at', 'upd', ['completed_at' => 'someday']);
$p37_patch('update_owner_not_an_integer', 'upd', ['owner_user_id' => 'mia']);
$p37_patch('update_parent_not_an_integer', 'upd', ['parent_initiative_id' => 'growth']);
$p37_patch('update_several_invalid_fields', 'upd', ['name' => '', 'state' => 'done', 'color' => str_repeat('c', 10)]);
$p37_patch('update_unknown_slug_with_an_invalid_body_is_not_found_first', 'nope', ['name' => '']);
$p37_patch('update_unknown_slug', 'nope', ['name' => 'x']);
$p37_patch('update_initiative_of_another_workspace', 'b-init', ['name' => 'x']);
$p37_patch('update_owner_of_no_user', 'upd', ['owner_user_id' => 999999]);
$p37_patch('update_owner_who_is_not_a_member_is_accepted_by_php', 'upd', ['owner_user_id' => '@user.eve']);
$p37_patch('update_owner_of_another_workspace_is_accepted_by_php', 'upd', ['owner_user_id' => '@user.ben']);
$p37_patch('update_owner_who_left_is_accepted_by_php', 'upd', ['owner_user_id' => '@user.leo']);
$p37_patch('update_owner_zero', 'upd', ['owner_user_id' => 0]);

// Attach.
$p37_attach('attach_new', 'att', ['project_id' => '@project.alpha']);
$p37_attach('attach_a_second', 'att', ['project_id' => '@project.beta']);
$p37_attach('attach_twice_moves_it_last', 'att', ['project_id' => '@project.alpha']);
$p37_attach('attach_the_last_one_again_moves_it_one_further', 'att', ['project_id' => '@project.alpha']);
$p37_attach('attach_with_the_id_as_text', 'att', ['project_id' => '#@project.gamma']);
$p37_attach('attach_ignores_the_trashed_and_foreign_links_in_the_maximum', 'growth', ['project_id' => '@project.zeta']);
$p37_attach('attach_to_an_initiative_without_projects', 'retro', ['project_id' => '@project.free']);
$p37_attach('attach_as_guest', 'finished', ['project_id' => '@project.free'], 'gus');
$p37_attach('attach_as_admin', 'finished', ['project_id' => '@project.zeta'], 'dan');
$p37_attach('attach_as_member', 'finished', ['project_id' => '@project.gamma'], 'mia');
$p37_send('attach_inertia_goes_back', 'ola', 'POST', '/initiatives/sub/projects', ['project_id' => '@project.free'], ['inertia' => true]);
$p37_attach('attach_a_project_of_another_workspace', 'att', ['project_id' => '@project.bproj']);
$p37_attach('attach_a_trashed_project', 'att', ['project_id' => '@project.delta']);
$p37_attach('attach_an_unknown_project', 'att', ['project_id' => 999999]);
$p37_attach('attach_project_zero', 'att', ['project_id' => 0]);
$p37_attach('attach_project_negative', 'att', ['project_id' => -3]);
$p37_attach('attach_missing_project_id', 'att', []);
$p37_attach('attach_project_id_null', 'att', ['project_id' => null]);
$p37_attach('attach_project_id_not_an_integer', 'att', ['project_id' => 'alpha']);
$p37_attach('attach_project_id_a_fraction', 'att', ['project_id' => 1.5]);
$p37_attach('attach_project_id_an_array', 'att', ['project_id' => ['x']]);
$p37_attach('attach_to_an_unknown_initiative_with_an_invalid_body_is_not_found_first', 'nope', []);
$p37_attach('attach_to_an_unknown_initiative', 'nope', ['project_id' => '@project.alpha']);
$p37_attach('attach_to_an_initiative_of_another_workspace', 'b-init', ['project_id' => '@project.alpha']);
$p37_attach('attach_to_an_initiative_of_another_workspace_with_its_own_project', 'b-init', ['project_id' => '@project.bproj']);

// Detach.
$p37_detach('detach_attached', 'att', '@project.beta');
$p37_detach('detach_again_is_a_noop', 'att', '@project.beta');
$p37_detach('detach_a_project_that_was_never_attached', 'att', '@project.free');
$p37_detach('detach_an_unknown_project', 'att', '999999');
$p37_detach('detach_zero', 'att', '0');
$p37_detach('detach_negative', 'att', '-1');
$p37_detach('detach_a_trashed_project_link', 'growth', '@project.delta');
$p37_detach('detach_a_link_of_another_workspaces_project', 'growth', '@project.bproj');
$p37_detach('detach_as_guest', 'finished', '@project.free', 'gus');
$p37_detach('detach_as_member', 'finished', '@project.gamma', 'mia');
$p37_send('detach_inertia_goes_back', 'ola', 'DELETE', '/initiatives/sub/projects/@project.free', null, ['inertia' => true]);
$p37_detach('detach_not_numeric', 'att', 'abc');
$p37_detach('detach_a_fraction', 'att', '1.5');
$p37_detach('detach_from_an_unknown_initiative', 'nope', '@project.alpha');
$p37_detach('detach_from_an_unknown_initiative_not_numeric', 'nope', 'abc');
$p37_detach('detach_from_an_initiative_of_another_workspace', 'b-init', '@project.bproj');

write_fixture($outDir, 'initiatives-write.json', ['baseline' => $p37_baseline, 'cases' => $p37_cases]);

// The page of an initiative the writes re-ordered (attached twice, one detached).
Carbon::setTestNow($p37_start->copy()->addMinutes(++$p37_minute));
write_fixture($outDir, 'inertia-initiatives-after-writes.json', [
    $p37_page('att', $ola, '/initiatives/att'),
    $p37_page('growth', $ola, '/initiatives/growth'),
]);

// Review 3.7 M4 (Phase 3 close-out): the order of `initiative.members` on the page. PHP's eager load
// has no ORDER BY; members inserted in DESCENDING user-id order tell the insertion (row id) order
// from the user-id order. Only the members' names are written.
Carbon::setTestNow($p37_start->copy()->addMinutes(++$p37_minute));
$p37_order = $p37_initiative($p37_a, ['name' => 'Order', 'slug' => 'order', 'state' => 'planned']);
$p37_inserted = ['dan', 'gus', 'mia'];
foreach ($p37_inserted as $p37_who) {
    $p37_member = new App\Modules\Initiatives\Models\InitiativeMember();
    $p37_member->forceFill(['initiative_id' => $p37_order->id, 'user_id' => $p37_users[$p37_who]->id, 'role' => 'member', 'joined_at' => Carbon::now()])->save();
}
$p37_shown = json_decode((string) $p37_request($ola, 'GET', '/initiatives/order', null, $p37_page_headers)->getContent(), true);
write_fixture($outDir, 'initiatives-members-order.json', [
    'inserted' => array_map(static fn (string $who): string => $p37_users[$who]->name, $p37_inserted),
    'user_ids_descending' => $p37_users['dan']->id > $p37_users['gus']->id && $p37_users['gus']->id > $p37_users['mia']->id,
    'shown' => array_column($p37_shown['props']['initiative']['members'], 'name'),
]);

DB::rollBack();
app()->forgetInstance('current.workspace');
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow('2026-01-15 12:00:00');
