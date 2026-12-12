<?php

declare(strict_types=1);

/*
 * Phase 3, Task 3.8: saved views and favourites as PHP answers them.
 *
 * Fixtures: inertia-views-index.json (and -scope-personal, -scope-team, -scope-workspace,
 * -scope-bogus, -team-core, -team-lowercase, -team-unknown, -team-blank, -scope-and-team,
 * -as-mia, -as-gus, -as-lone, -scope-array, -corrupt: a row whose owner left), views-calls.json and
 * favourites-calls.json (every route: status, redirect, flash, validation errors and the rows of
 * `issue_views` and `user_favourites` afterwards).
 *
 * The data is built by the models at the minutes below; tests/views.rs rebuilds the same data step
 * by step: keep the two in sync. Ids never reach a fixture: a case names a view as `@view.<name>`
 * and a favourite as `@fav.<name>`, and the rows afterwards carry owners, teams and targets by name.
 */

use Illuminate\Http\Request;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;
use Symfony\Component\HttpFoundation\Response as HttpResponse;

// MySQL does not roll AUTO_INCREMENT back, and later sections' fixtures carry raw ids: the counters
// are put back as they were after the rollback, so this section shifts no id another section records.
DB::statement('SET SESSION information_schema_stats_expiry = 0');
$p38_counters = collect(DB::select('SELECT TABLE_NAME AS name, AUTO_INCREMENT AS next FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() AND AUTO_INCREMENT IS NOT NULL'))
    ->mapWithKeys(fn ($row): array => [$row->name => (int) $row->next])->all();

DB::beginTransaction();
$p38_at = static function (string $time): void {
    Carbon::setTestNow(Carbon::parse($time, 'UTC'));
};
$p38_at('2026-03-02 09:00:00');

$p38_user = static function (string $name, string $email): App\Models\User {
    $user = new App\Models\User(['name' => $name, 'email' => $email, 'password' => 'password']);
    $user->forceFill(['email_verified_at' => Carbon::now()])->save();

    return $user;
};

// ---- the people and workspaces -----------------------------------------------------------------
$sam = $p38_user('Sam Owner', 'sam@views.test');
$dan = $p38_user('Dan Admin', 'dan@views.test');
$mia = $p38_user('Mia Member', 'mia@views.test');
$gus = $p38_user('Gus Guest', 'gus@views.test');
$ben = $p38_user('Ben Other', 'ben@views.test');
$lone = $p38_user('Lone Owner', 'lone@views.test');
$ex = $p38_user('Ex Member', 'ex@views.test');
$p38_workspace = static function (string $name, string $slug, App\Models\User $owner, array $members = []): App\Modules\Workspaces\Models\Workspace {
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
$p38_ws = $p38_workspace('View Lab', 'view-lab', $sam, [1 => [$dan, 'admin'], 2 => [$mia, 'member'], 3 => [$gus, 'guest']]);
$p38_other = $p38_workspace('Other Lab', 'other-lab', $ben);
$p38_lone = $p38_workspace('Lone Lab', 'lone-lab', $lone);

// ---- teams -------------------------------------------------------------------------------------
$p38_at('2026-03-02 09:01:00');
app()->instance('current.workspace', $p38_ws);
$core = app(App\Modules\Teams\Support\TeamProvisioner::class)->create($p38_ws, 'Core', 'VWC');
$core->update(['color' => '#6366f1']);
$design = app(App\Modules\Teams\Support\TeamProvisioner::class)->create($p38_ws, 'Design', 'VWD');
$design->update(['color' => '#ec4899']);
$gone = app(App\Modules\Teams\Support\TeamProvisioner::class)->create($p38_ws, 'Gone', 'GON');
app()->instance('current.workspace', $p38_other);
$otherTeam = app(App\Modules\Teams\Support\TeamProvisioner::class)->create($p38_other, 'Elsewhere', 'OVW');
$otherTeam->update(['color' => '#f59e0b']);
app()->instance('current.workspace', $p38_ws);

// ---- views -------------------------------------------------------------------------------------
$p38_views = [];
$p38_view = static function (string $name, App\Modules\Workspaces\Models\Workspace $workspace, App\Models\User $owner, string $scope, ?App\Modules\Teams\Models\Team $team, array $filters, string $grouping = 'status', string $sorting = 'priority', bool $favorite = false, int $order = 0, ?string $description = null) use (&$p38_views): App\Modules\Views\Models\IssueView {
    $view = App\Modules\Views\Models\IssueView::create([
        'workspace_id' => $workspace->id, 'name' => $name, 'description' => $description, 'owner_user_id' => $owner->id,
        'scope' => $scope, 'team_id' => $team?->id, 'filters' => $filters, 'grouping' => $grouping,
        'sorting' => $sorting, 'is_favorite' => $favorite, 'sort_order' => $order,
    ]);
    $p38_views[$name] = $view->id;

    return $view;
};
$p38_at('2026-03-02 10:00:00');
$p38_view('mine', $p38_ws, $sam, 'personal', null, ['assignee' => 'me', 'state' => 'In Progress', 'priority' => 2], description: 'My own work');
$p38_view('mia_private', $p38_ws, $mia, 'personal', null, ['state' => 'Todo']);
$p38_view('dan_private', $p38_ws, $dan, 'personal', null, []);
$p38_at('2026-03-02 10:01:00');
$p38_view('core_team', $p38_ws, $mia, 'team', $core, ['team' => 'IGNORED', 'assignee' => 'me', 'state' => 'Todo', 'priority' => 3, 'project' => 12, 'labels' => [1, 2, 3]], 'assignee', 'updated', true, 1, 'Core work');
$p38_view('design_team', $p38_ws, $sam, 'team', $design, ['unknown_key' => ['deep' => [1, 2]], 'priority' => 0], 'cycle', 'created');
$p38_view('team_without_team', $p38_ws, $dan, 'team', null, ['team' => 'OVW', 'state' => 'Done']);
$p38_at('2026-03-02 10:02:00');
$p38_view('ws_wide', $p38_ws, $dan, 'workspace', null, ['team' => 'VWD', 'assignee' => 'me', 'state' => 'a b&c=d/é', 'labels' => [1, 'x', 3, '4', null, true, 5.9, ' 6', '7 ', '1e3', '0x1A', '.5', [8], '99999999999999999999']]);
$p38_view('ws_defaults', $p38_ws, $sam, 'workspace', null, []);
$p38_view('ws_empty_filters', $p38_ws, $mia, 'workspace', null, [], 'status', 'priority', false, 5);
$p38_view('ws_odd_filters', $p38_ws, $dan, 'workspace', null, ['team' => ['VWC'], 'assignee' => 0, 'state' => '0', 'priority' => '2.7', 'project' => 'x', 'labels' => 'not-a-list'], 'project', 'due_date');
$p38_view('ws_numbers', $p38_ws, $dan, 'workspace', null, ['priority' => 0, 'project' => 7.9, 'assignee' => '', 'team' => ''], '', '');
$p38_view('ws_big', $p38_ws, $dan, 'workspace', null, ['priority' => 1e30, 'project' => '1e30', 'labels' => [-3, '-4', 1e30]]);
$p38_view('ws_text', $p38_ws, $dan, 'workspace', null, ['priority' => '  5', 'project' => '5  ', 'state' => 'x', 'assignee' => '~*()!\'"%'], 'group by', 'sort+by');
$p38_view('ws_alpha_late', $p38_ws, $sam, 'workspace', null, [], 'status', 'priority', false, 5);
$p38_view('ws_alpha_early', $p38_ws, $sam, 'workspace', null, [], 'status', 'priority', false, 5);
$p38_at('2026-03-02 10:03:00');
$p38_view('b_team', $p38_other, $ben, 'team', $otherTeam, ['state' => 'B'], 'status', 'priority', true);
$p38_view('b_workspace', $p38_other, $ben, 'workspace', null, ['state' => 'B']);
$p38_view('b_personal', $p38_other, $ben, 'personal', null, ['state' => 'B']);

// ---- favourites --------------------------------------------------------------------------------
$p38_favs = [];
$p38_fav = static function (string $name, App\Models\User $user, App\Modules\Workspaces\Models\Workspace $workspace, string $kind, string $label, string $href, ?string $targetType = null, ?int $targetId = null, int $order = 0) use (&$p38_favs): void {
    $fav = App\Modules\Favourites\Models\UserFavourite::create([
        'user_id' => $user->id, 'workspace_id' => $workspace->id, 'kind' => $kind, 'target_type' => $targetType,
        'target_id' => $targetId, 'label' => $label, 'icon' => 'Star', 'color' => null, 'href' => $href, 'sort_order' => $order,
    ]);
    $p38_favs[$name] = $fav->id;
};
$p38_at('2026-03-02 10:10:00');
$p38_fav('sam_page', $sam, $p38_ws, 'inbox', 'Inbox', '/inbox');
$p38_fav('sam_view_team', $sam, $p38_ws, 'view', 'Core work', '/views/'.$p38_views['core_team'], App\Modules\Views\Models\IssueView::class, $p38_views['core_team'], 2);
$p38_fav('mia_page', $mia, $p38_ws, 'inbox', 'Inbox', '/inbox');
$p38_fav('ben_page', $ben, $p38_other, 'inbox', 'Inbox', '/inbox');
$p38_fav('ben_view', $ben, $p38_other, 'view', 'B view', '/views/'.$p38_views['b_team'], App\Modules\Views\Models\IssueView::class, $p38_views['b_team']);
// A favourite whose row names a workspace the user is a member of, but a view of the other: copied data.
$p38_fav('sam_dangling', $sam, $p38_ws, 'view', 'Dangling', '/views/999999', App\Modules\Views\Models\IssueView::class, 999999, 3);

$p38_ids = ['view' => &$p38_views, 'fav' => &$p38_favs];
$p38_users = ['sam' => $sam, 'dan' => $dan, 'mia' => $mia, 'gus' => $gus, 'ben' => $ben, 'lone' => $lone];
$p38_userKey = [$sam->id => 'sam', $dan->id => 'dan', $mia->id => 'mia', $gus->id => 'gus', $ben->id => 'ben', $lone->id => 'lone', $ex->id => 'ex'];
$p38_teamKey = [$core->id => 'VWC', $design->id => 'VWD', $gone->id => 'GON', $otherTeam->id => 'OVW'];
$p38_wsKey = [$p38_ws->id => 'A', $p38_other->id => 'B', $p38_lone->id => 'L'];
$p38_resolve = static function (mixed $value) use (&$p38_views, &$p38_favs): mixed {
    if (is_string($value) && preg_match('/^@(view|fav)\.(\w+)$/', $value, $m)) {
        return $m[1] === 'view' ? $p38_views[$m[2]] : $p38_favs[$m[2]];
    }

    return $value;
};

// ---- requests ----------------------------------------------------------------------------------
$p38_request = static function (App\Models\User $user, string $method, string $uri, array $headers = [], ?string $body = null) use ($kernel): HttpResponse {
    app('session.store')->flush();
    $auth = app('auth');
    $auth->shouldUse('web');
    $auth->guard('web')->setUser(App\Models\User::findOrFail($user->id));
    app()->forgetInstance('current.workspace');
    $server = ['HTTP_REFERER' => BASE_URL.'/views'] + $headers;
    if ($body !== null) {
        $server['CONTENT_TYPE'] = 'application/json';
    }

    return $kernel->handle(Request::create(BASE_URL.$uri, $method, [], [], [], $server, $body));
};
$p38_scrub = static function (mixed $value) use (&$p38_scrub): mixed {
    if (is_array($value)) {
        return array_map($p38_scrub, $value);
    }
    if ($value instanceof stdClass) {
        foreach (get_object_vars($value) as $k => $v) {
            $value->{$k} = $p38_scrub($v);
        }
    }

    return $value;
};
$p38_modes = [
    'json' => ['HTTP_ACCEPT' => 'application/json'],
    'inertia' => ['HTTP_ACCEPT' => 'text/html, application/xhtml+xml', 'HTTP_X_INERTIA' => 'true', 'HTTP_X_INERTIA_VERSION' => $inertiaVersion, 'HTTP_X_REQUESTED_WITH' => 'XMLHttpRequest'],
    'json_inertia' => ['HTTP_ACCEPT' => 'application/json', 'HTTP_X_INERTIA' => 'true', 'HTTP_X_INERTIA_VERSION' => $inertiaVersion, 'HTTP_X_REQUESTED_WITH' => 'XMLHttpRequest'],
    'browser' => ['HTTP_ACCEPT' => 'text/html'],
];
$p38_page = static function (App\Models\User $user, string $uri) use ($p38_request, $p38_modes): stdClass {
    $response = $p38_request($user, 'GET', $uri, $p38_modes['inertia']);
    if ($response->getStatusCode() !== 200) {
        throw new RuntimeException("GET {$uri} answered HTTP {$response->getStatusCode()}");
    }
    $page = json_decode((string) $response->getContent());

    return (object) ['component' => $page->component, 'props' => $page->props, 'url' => $page->url];
};
$p38_dump = static function (string $file, App\Models\User $user, string $uri) use ($p38_page, $p38_scrub, $outDir): void {
    write_fixture($outDir, $file, normalize_document($p38_scrub($p38_page($user, $uri)), 'root'));
};

// ---- the pages ---------------------------------------------------------------------------------
$p38_at('2026-03-04 12:00:00');
$p38_dump('inertia-views-index.json', $sam, '/views');
$p38_dump('inertia-views-index-scope-personal.json', $sam, '/views?scope=personal');
$p38_dump('inertia-views-index-scope-team.json', $sam, '/views?scope=team');
$p38_dump('inertia-views-index-scope-workspace.json', $sam, '/views?scope=workspace');
$p38_dump('inertia-views-index-scope-bogus.json', $sam, '/views?scope=everything');
$p38_dump('inertia-views-index-team-core.json', $sam, '/views?team=VWC');
$p38_dump('inertia-views-index-team-lowercase.json', $sam, '/views?team=vwd');
$p38_dump('inertia-views-index-team-unknown.json', $sam, '/views?team=nope');
$p38_dump('inertia-views-index-team-blank.json', $sam, '/views?team=');
$p38_dump('inertia-views-index-scope-and-team.json', $sam, '/views?scope=team&team=VWC');
$p38_dump('inertia-views-index-scope-array.json', $sam, '/views?scope[]=team&team[]=VWC');
$p38_dump('inertia-views-index-as-mia.json', $mia, '/views');
$p38_dump('inertia-views-index-as-gus.json', $gus, '/views?scope=personal');
$p38_dump('inertia-views-index-as-lone.json', $lone, '/views');

// One transient row PHP renders and the port does not: an owner who left the workspace and a team of
// another workspace (copied data). It sorts last, so leaving it out of both documents renumbers nothing.
$p38_at('2026-03-02 11:00:00');
$p38_probe = $p38_view('zz_probe', $p38_ws, $ex, 'workspace', $otherTeam, ['state' => 'Todo'], order: 99);
$p38_at('2026-03-04 12:00:00');
$p38_dump('inertia-views-index-corrupt.json', $sam, '/views');
$p38_probe->delete();
unset($p38_views['zz_probe']);

// ---- the cases ---------------------------------------------------------------------------------
$p38_short = static fn (?string $text): ?string => $text !== null && strlen($text) > 64 ? substr($text, 0, 32).'~'.strlen($text) : $text;
$p38_snap = static function () use ($p38_short, $p38_userKey, $p38_teamKey, $p38_wsKey, &$p38_views, &$p38_favs): array {
    $viewName = array_flip($p38_views);
    $views = DB::table('issue_views')->whereIn('workspace_id', array_keys($p38_wsKey))->orderBy('id')->get()->map(fn ($row): array => [
        'workspace' => $p38_wsKey[$row->workspace_id],
        'name' => $p38_short($row->name),
        'description' => $p38_short($row->description),
        'owner' => $p38_userKey[$row->owner_user_id] ?? 'other',
        'scope' => $row->scope,
        'team' => $row->team_id === null ? null : ($p38_teamKey[$row->team_id] ?? 'other'),
        'filters' => json_decode($row->filters),
        'grouping' => $row->grouping,
        'sorting' => $row->sorting,
        'is_favorite' => (bool) $row->is_favorite,
        'sort_order' => (int) $row->sort_order,
        'created_at' => $row->created_at,
        'updated_at' => $row->updated_at,
    ])->all();
    $favourites = DB::table('user_favourites')->whereIn('workspace_id', array_keys($p38_wsKey))->orderBy('id')->get()->map(fn ($row): array => [
        'workspace' => $p38_wsKey[$row->workspace_id],
        'user' => $p38_userKey[$row->user_id] ?? 'other',
        'kind' => $row->kind,
        'target_type' => $p38_short($row->target_type),
        'target_id' => $row->target_id === null ? null : (isset($viewName[$row->target_id]) && $row->kind === 'view' ? '@view.'.$viewName[$row->target_id] : (int) $row->target_id),
        'label' => $p38_short($row->label),
        'icon' => $row->icon,
        'color' => $row->color,
        'href' => $p38_short(preg_replace_callback('#^/views/(\d+)$#', static fn (array $m): string => isset($viewName[(int) $m[1]]) ? '/views/@view.'.$viewName[(int) $m[1]] : $m[0], $row->href)),
        'sort_order' => (int) $row->sort_order,
        'created_at' => $row->created_at,
        'updated_at' => $row->updated_at,
    ])->all();

    // Rows are identified by what they are, not by their id or position: the Rust test finds the
    // same row by the same key.
    $keyed = static function (array $items, Closure $key): array {
        $out = [];
        foreach ($items as $item) {
            $base = $key($item);
            $n = 1;
            $name = $base;
            while (isset($out[$name])) {
                $name = $base.'#'.++$n;
            }
            $out[$name] = $item;
        }

        return $out;
    };

    return [
        'views' => $keyed($views, static fn (array $v): string => $v['workspace'].'/'.$v['name']),
        'favourites' => $keyed($favourites, static fn (array $f): string => implode('/', [$f['workspace'], $f['user'], $f['kind'], $f['target_id'] ?? '-', $f['href']])),
    ];
};
$p38_location = static function (string $location) use (&$p38_views): string {
    $parts = parse_url($location);
    $path = ($parts['path'] ?? '').(isset($parts['query']) ? '?'.$parts['query'] : '');
    $names = array_flip($p38_views);

    return preg_replace_callback('#^/views/(\d+)#', static fn (array $m): string => '/views/'.(isset($names[(int) $m[1]]) ? '@view.'.$names[(int) $m[1]] : '@new'), $path);
};
$p38_minute = 0;
$p38_run = static function (string $file) use (&$p38_minute, $p38_request, $p38_modes, $p38_users, $p38_resolve, $p38_snap, $p38_location, $p38_at): Closure {
    $cases = [];
    $last = null;

    return static function (string $name, string $who, string $method, string $uri, ?array $body = null, string $mode = 'json') use (&$last, &$cases, &$p38_minute, $p38_request, $p38_modes, $p38_users, $p38_resolve, $p38_snap, $p38_location, $p38_at, $file): array {
        $p38_at('2026-03-04 13:00:00');
        Carbon::setTestNow(Carbon::now()->addMinutes(++$p38_minute));
        $realUri = preg_replace_callback('/@(view|fav)\.(\w+)/', static fn (array $m): string => (string) $p38_resolve($m[0]), $uri);
        $realBody = $body === null ? null : array_map($p38_resolve, $body);
        $response = $p38_request($p38_users[$who], $method, $realUri, $p38_modes[$mode], $realBody === null ? null : json_encode($realBody, JSON_THROW_ON_ERROR | JSON_PRESERVE_ZERO_FRACTION));

        $entry = ['name' => $name, 'as' => $who, 'at' => Carbon::now()->utc()->format('Y-m-d\TH:i:s\Z'), 'method' => $method, 'uri' => $uri,
            'mode' => $mode, 'body' => $body, 'status' => $response->getStatusCode()];
        if ($response->isRedirection()) {
            $entry['location'] = $p38_location((string) $response->headers->get('Location'));
        } else {
            $json = json_decode((string) $response->getContent(), true);
            $entry['response'] = is_array($json) ? array_intersect_key($json, ['message' => 1, 'errors' => 1, 'starred' => 1]) : '';
        }
        $store = app('session.store');
        $entry['flash'] = $store->has('favourite_starred') ? ['favourite_starred' => $store->get('favourite_starred')] : null;
        $errors = $store->get('errors');
        $entry['session_errors'] = $errors instanceof Illuminate\Support\ViewErrorBag ? $errors->getBag('default')->getMessages() : (is_array($errors) ? ($errors['default'] ?? $errors) : null);
        $rows = $p38_snap();
        // Only what changed since the case before: per list, the rows that are new or not what they
        // were, and the keys that are gone.
        $entry['rows'] = [];
        foreach ($rows as $list => $items) {
            $changed = [];
            foreach ($items as $key => $item) {
                if (! isset($last[$list][$key]) || $last[$list][$key] != $item) {
                    $changed[$key] = $item;
                }
            }
            $entry['rows'][$list] = ['changed' => (object) $changed, 'removed' => array_values(array_diff(array_keys($last[$list] ?? []), array_keys($items)))];
        }
        $last = $rows;
        $cases[] = $entry;

        return $entry;
    };
};

// The same two rows stay for the show cases.
$p38_at('2026-03-02 11:00:00');
$p38_view('left_owner', $p38_ws, $ex, 'workspace', null, ['state' => 'Todo']);
$p38_view('corrupt_team', $p38_ws, $dan, 'team', $otherTeam, ['team' => 'IGNORED', 'state' => 'Todo']);
$p38_views_calls = [];
$send = $p38_run('views-calls.json');
$p38_collect = static function (array $entry) use (&$p38_views_calls): void {
    $p38_views_calls[] = $entry;
};

// Show: the redirect of each view.
foreach (['mine', 'core_team', 'design_team', 'team_without_team', 'ws_wide', 'ws_defaults', 'ws_empty_filters', 'ws_odd_filters', 'ws_numbers', 'ws_big', 'ws_text', 'left_owner', 'corrupt_team'] as $p38_name) {
    $p38_collect($send("show_{$p38_name}", 'sam', 'GET', "/views/@view.{$p38_name}"));
}
$p38_collect($send('show_as_gus_workspace_view', 'gus', 'GET', '/views/@view.ws_wide'));
$p38_collect($send('show_own_personal_as_mia', 'mia', 'GET', '/views/@view.mia_private'));
$p38_collect($send('show_personal_of_another_member', 'sam', 'GET', '/views/@view.mia_private'));
$p38_collect($send('show_personal_of_another_member_as_admin', 'dan', 'GET', '/views/@view.mine'));
$p38_collect($send('show_view_of_another_workspace', 'sam', 'GET', '/views/@view.b_workspace'));
$p38_collect($send('show_personal_view_of_another_workspace', 'sam', 'GET', '/views/@view.b_personal'));
$p38_collect($send('show_unknown_id', 'sam', 'GET', '/views/99999999'));
$p38_collect($send('show_id_zero', 'sam', 'GET', '/views/0'));
$p38_collect($send('show_id_beyond_i64', 'sam', 'GET', '/views/99999999999999999999'));
$p38_collect($send('show_not_a_number', 'sam', 'GET', '/views/abc'));
$p38_collect($send('show_leading_zeros', 'sam', 'GET', '/views/00@view.ws_defaults'));
$p38_collect($send('show_inertia_redirect', 'sam', 'GET', '/views/@view.ws_wide', null, 'inertia'));

// Store.
$p38_collect($send('store_personal', 'sam', 'POST', '/views', ['name' => 'New personal', 'scope' => 'personal']));
$p38_collect($send('store_personal_with_everything', 'mia', 'POST', '/views', ['name' => 'Everything', 'description' => "Two\nlines", 'scope' => 'personal', 'filters' => ['state' => 'Todo', 'labels' => [1, 2]], 'grouping' => 'assignee', 'sorting' => 'updated']));
$p38_collect($send('store_team', 'sam', 'POST', '/views', ['name' => 'New team', 'scope' => 'team', 'team_key' => 'VWC']));
$p38_collect($send('store_team_lowercase_key', 'sam', 'POST', '/views', ['name' => 'Lower', 'scope' => 'team', 'team_key' => 'vwd']));
$p38_collect($send('store_team_unknown_key', 'sam', 'POST', '/views', ['name' => 'Unknown', 'scope' => 'team', 'team_key' => 'NOPE']));
$p38_collect($send('store_team_key_of_another_workspace', 'sam', 'POST', '/views', ['name' => 'Foreign', 'scope' => 'team', 'team_key' => 'OVW']));
$p38_collect($send('store_team_without_key', 'sam', 'POST', '/views', ['name' => 'No key', 'scope' => 'team']));
$p38_collect($send('store_team_blank_key', 'sam', 'POST', '/views', ['name' => 'Blank key', 'scope' => 'team', 'team_key' => '']));
$p38_collect($send('store_key_with_a_workspace_scope_is_ignored', 'sam', 'POST', '/views', ['name' => 'Ignored key', 'scope' => 'workspace', 'team_key' => 'VWC']));
$p38_collect($send('store_key_with_a_personal_scope_is_ignored', 'sam', 'POST', '/views', ['name' => 'Ignored key 2', 'scope' => 'personal', 'team_key' => 'VWC']));
$p38_collect($send('store_workspace', 'dan', 'POST', '/views', ['name' => 'Wide', 'scope' => 'workspace']));
$p38_collect($send('store_as_member', 'mia', 'POST', '/views', ['name' => 'By a member', 'scope' => 'workspace']));
$p38_collect($send('store_as_guest', 'gus', 'POST', '/views', ['name' => 'By a guest', 'scope' => 'workspace']));
$p38_collect($send('store_name_is_trimmed', 'sam', 'POST', '/views', ['name' => '  Padded  ', 'scope' => 'personal']));
$p38_collect($send('store_name_200', 'sam', 'POST', '/views', ['name' => str_repeat('n', 200), 'scope' => 'personal']));
$p38_collect($send('store_name_multibyte_200', 'sam', 'POST', '/views', ['name' => str_repeat('ñ', 200), 'scope' => 'personal']));
$p38_collect($send('store_description_blank_is_null', 'sam', 'POST', '/views', ['name' => 'Blank description', 'scope' => 'personal', 'description' => '']));
$p38_collect($send('store_filters_empty_object', 'sam', 'POST', '/views', ['name' => 'Empty object', 'scope' => 'personal', 'filters' => (object) []]));
$p38_collect($send('store_filters_null', 'sam', 'POST', '/views', ['name' => 'Null filters', 'scope' => 'personal', 'filters' => null]));
$p38_collect($send('store_filters_empty_list', 'sam', 'POST', '/views', ['name' => 'Empty list', 'scope' => 'personal', 'filters' => []]));
$p38_collect($send('store_filters_unknown_keys_and_order', 'sam', 'POST', '/views', ['name' => 'Odd filters', 'scope' => 'personal', 'filters' => ['zeta' => 1, 'alpha' => ['b' => 2, 'a' => [true, null, 1.5, 'x']], 'priority' => '3', 'é' => 'ü', 'long_key_name' => 0, 'k' => false]]));
$p38_collect($send('store_filters_a_list', 'sam', 'POST', '/views', ['name' => 'Filters list', 'scope' => 'personal', 'filters' => ['a', 'b', 3]]));
$p38_collect($send('store_filters_with_numeric_keys', 'sam', 'POST', '/views', ['name' => 'Numeric keys', 'scope' => 'personal', 'filters' => ['0' => 'a', '1' => 'b']]));
$p38_collect($send('store_filters_deeply_nested', 'sam', 'POST', '/views', ['name' => 'Deep', 'scope' => 'personal', 'filters' => ['a' => ['b' => ['c' => ['d' => ['e' => ['f' => ['g' => ['h' => 1]]]]]]]]]));
$p38_collect($send('store_filters_float_values', 'sam', 'POST', '/views', ['name' => 'Floats', 'scope' => 'personal', 'filters' => ['a' => 1.0, 'c' => 0.1, 'e' => -2.5]]));
$p38_collect($send('store_grouping_and_sorting_32', 'sam', 'POST', '/views', ['name' => 'Group 32', 'scope' => 'personal', 'grouping' => str_repeat('g', 32), 'sorting' => str_repeat('s', 32)]));
$p38_collect($send('store_grouping_and_sorting_blank', 'sam', 'POST', '/views', ['name' => 'Group blank', 'scope' => 'personal', 'grouping' => '', 'sorting' => '']));
$p38_collect($send('store_inertia_redirects_to_the_view', 'sam', 'POST', '/views', ['name' => 'By the page', 'scope' => 'personal'], 'inertia'));
$p38_collect($send('store_inertia_invalid_goes_back', 'sam', 'POST', '/views', ['scope' => 'personal'], 'inertia'));
$p38_collect($send('store_browser_invalid_goes_back', 'sam', 'POST', '/views', ['scope' => 'personal'], 'browser'));
$p38_collect($send('store_missing_everything', 'sam', 'POST', '/views', []));
$p38_collect($send('store_missing_name', 'sam', 'POST', '/views', ['scope' => 'personal']));
$p38_collect($send('store_missing_scope', 'sam', 'POST', '/views', ['name' => 'No scope']));
$p38_collect($send('store_name_201', 'sam', 'POST', '/views', ['name' => str_repeat('n', 201), 'scope' => 'personal']));
$p38_collect($send('store_name_a_number', 'sam', 'POST', '/views', ['name' => 5, 'scope' => 'personal']));
$p38_collect($send('store_name_an_array', 'sam', 'POST', '/views', ['name' => ['x'], 'scope' => 'personal']));
$p38_collect($send('store_name_blank', 'sam', 'POST', '/views', ['name' => '   ', 'scope' => 'personal']));
$p38_collect($send('store_scope_unknown', 'sam', 'POST', '/views', ['name' => 'Bad scope', 'scope' => 'everyone']));
$p38_collect($send('store_scope_uppercase', 'sam', 'POST', '/views', ['name' => 'Upper scope', 'scope' => 'PERSONAL']));
$p38_collect($send('store_scope_an_array', 'sam', 'POST', '/views', ['name' => 'Array scope', 'scope' => ['personal']]));
$p38_collect($send('store_description_a_number', 'sam', 'POST', '/views', ['name' => 'Num desc', 'scope' => 'personal', 'description' => 5]));
$p38_collect($send('store_description_an_array', 'sam', 'POST', '/views', ['name' => 'Arr desc', 'scope' => 'personal', 'description' => ['x']]));
$p38_collect($send('store_team_key_17', 'sam', 'POST', '/views', ['name' => 'Long key', 'scope' => 'team', 'team_key' => str_repeat('k', 17)]));
$p38_collect($send('store_team_key_a_number', 'sam', 'POST', '/views', ['name' => 'Num key', 'scope' => 'team', 'team_key' => 5]));
$p38_collect($send('store_filters_a_string', 'sam', 'POST', '/views', ['name' => 'Str filters', 'scope' => 'personal', 'filters' => 'priority=1']));
$p38_collect($send('store_filters_a_number', 'sam', 'POST', '/views', ['name' => 'Num filters', 'scope' => 'personal', 'filters' => 5]));
$p38_collect($send('store_filters_true', 'sam', 'POST', '/views', ['name' => 'Bool filters', 'scope' => 'personal', 'filters' => true]));
$p38_collect($send('store_grouping_33', 'sam', 'POST', '/views', ['name' => 'Group 33', 'scope' => 'personal', 'grouping' => str_repeat('g', 33)]));
$p38_collect($send('store_sorting_33', 'sam', 'POST', '/views', ['name' => 'Sort 33', 'scope' => 'personal', 'sorting' => str_repeat('s', 33)]));
$p38_collect($send('store_grouping_a_number', 'sam', 'POST', '/views', ['name' => 'Group num', 'scope' => 'personal', 'grouping' => 5]));
$p38_collect($send('store_all_invalid_at_once', 'sam', 'POST', '/views', ['name' => str_repeat('n', 201), 'scope' => 'x', 'description' => 5, 'team_key' => str_repeat('k', 17), 'filters' => 'x', 'grouping' => str_repeat('g', 33), 'sorting' => 5]));
$p38_collect($send('store_description_65536', 'sam', 'POST', '/views', ['name' => 'Huge description', 'scope' => 'personal', 'description' => str_repeat('d', 65536)]));
$p38_collect($send('store_description_65535', 'sam', 'POST', '/views', ['name' => 'Big description', 'scope' => 'personal', 'description' => str_repeat('d', 65535)]));

// Update.
$p38_collect($send('update_name', 'sam', 'PATCH', '/views/@view.mine', ['name' => 'Renamed']));
$p38_collect($send('update_noop_keeps_updated_at', 'sam', 'PATCH', '/views/@view.mine', ['name' => 'Renamed']));
$p38_collect($send('update_empty_body', 'sam', 'PATCH', '/views/@view.mine', []));
$p38_collect($send('update_description', 'sam', 'PATCH', '/views/@view.mine', ['description' => 'Now described']));
$p38_collect($send('update_description_null', 'sam', 'PATCH', '/views/@view.mine', ['description' => null]));
$p38_collect($send('update_description_blank_is_null', 'sam', 'PATCH', '/views/@view.mine', ['description' => '']));
$p38_collect($send('update_scope_to_workspace', 'sam', 'PATCH', '/views/@view.mine', ['scope' => 'workspace']));
$p38_collect($send('update_scope_to_team_with_key', 'sam', 'PATCH', '/views/@view.mine', ['scope' => 'team', 'team_key' => 'vwc']));
$p38_collect($send('update_team_key_unknown_clears_the_team', 'sam', 'PATCH', '/views/@view.design_team', ['team_key' => 'NOPE']));
$p38_collect($send('update_team_key_sets_the_team', 'sam', 'PATCH', '/views/@view.design_team', ['team_key' => 'vwc']));
$p38_collect($send('update_team_key_of_another_workspace', 'sam', 'PATCH', '/views/@view.design_team', ['team_key' => 'OVW']));
$p38_collect($send('update_team_key_null', 'sam', 'PATCH', '/views/@view.design_team', ['team_key' => null]));
$p38_collect($send('update_team_key_blank', 'sam', 'PATCH', '/views/@view.design_team', ['team_key' => 'VWD']));
$p38_collect($send('update_team_key_blank_clears', 'sam', 'PATCH', '/views/@view.design_team', ['team_key' => '']));
$p38_collect($send('update_personal_scope_keeps_the_team_key', 'sam', 'PATCH', '/views/@view.ws_defaults', ['team_key' => 'VWD']));
$p38_collect($send('update_filters', 'sam', 'PATCH', '/views/@view.ws_defaults', ['filters' => ['state' => 'Done', 'zzz' => [1]]]));
$p38_collect($send('update_filters_empty_list', 'sam', 'PATCH', '/views/@view.ws_defaults', ['filters' => []]));
$p38_collect($send('update_filters_null', 'sam', 'PATCH', '/views/@view.ws_defaults', ['filters' => null]));
$p38_collect($send('update_filters_a_string', 'sam', 'PATCH', '/views/@view.ws_defaults', ['filters' => 'x']));
$p38_collect($send('update_grouping_and_sorting', 'sam', 'PATCH', '/views/@view.ws_defaults', ['grouping' => 'project', 'sorting' => 'due']));
$p38_collect($send('update_grouping_blank', 'sam', 'PATCH', '/views/@view.ws_defaults', ['grouping' => '']));
$p38_collect($send('update_grouping_null', 'sam', 'PATCH', '/views/@view.ws_defaults', ['grouping' => null]));
$p38_collect($send('update_sorting_33', 'sam', 'PATCH', '/views/@view.ws_defaults', ['sorting' => str_repeat('s', 33)]));
$p38_collect($send('update_everything_at_once', 'sam', 'PATCH', '/views/@view.ws_alpha_late', ['name' => 'All', 'description' => 'D', 'scope' => 'team', 'team_key' => 'VWD', 'filters' => ['a' => 1], 'grouping' => 'g', 'sorting' => 's']));
$p38_collect($send('update_name_blank', 'sam', 'PATCH', '/views/@view.ws_alpha_early', ['name' => '']));
$p38_collect($send('update_name_null', 'sam', 'PATCH', '/views/@view.ws_alpha_early', ['name' => null]));
$p38_collect($send('update_name_201', 'sam', 'PATCH', '/views/@view.ws_alpha_early', ['name' => str_repeat('n', 201)]));
$p38_collect($send('update_scope_unknown', 'sam', 'PATCH', '/views/@view.ws_alpha_early', ['scope' => 'x']));
$p38_collect($send('update_scope_null', 'sam', 'PATCH', '/views/@view.ws_alpha_early', ['scope' => null]));
$p38_collect($send('update_team_key_17', 'sam', 'PATCH', '/views/@view.ws_alpha_early', ['team_key' => str_repeat('k', 17)]));
$p38_collect($send('update_description_an_array', 'sam', 'PATCH', '/views/@view.ws_alpha_early', ['description' => ['x']]));
$p38_collect($send('update_all_invalid_at_once', 'sam', 'PATCH', '/views/@view.ws_alpha_early', ['name' => '', 'scope' => 'x', 'description' => 5, 'team_key' => str_repeat('k', 17), 'filters' => 'x', 'grouping' => str_repeat('g', 33), 'sorting' => 5]));
$p38_collect($send('update_description_65536', 'sam', 'PATCH', '/views/@view.ws_alpha_early', ['description' => str_repeat('d', 65536)]));
$p38_collect($send('update_unknown_fields_are_ignored', 'sam', 'PATCH', '/views/@view.ws_alpha_early', ['owner_user_id' => 1, 'workspace_id' => 1, 'is_favorite' => true, 'sort_order' => 9, 'id' => 1]));
$p38_collect($send('update_inertia_goes_back', 'sam', 'PATCH', '/views/@view.ws_alpha_early', ['name' => 'Back'], 'inertia'));
$p38_collect($send('update_inertia_invalid_goes_back', 'sam', 'PATCH', '/views/@view.ws_alpha_early', ['name' => ''], 'inertia'));
$p38_collect($send('update_by_the_owner_of_a_team_view_that_is_not_theirs', 'sam', 'PATCH', '/views/@view.core_team', ['name' => 'Hijack']));
$p38_collect($send('update_by_an_admin_is_not_the_owner', 'dan', 'PATCH', '/views/@view.ws_defaults', ['name' => 'Hijack']));
$p38_collect($send('update_own_as_member', 'mia', 'PATCH', '/views/@view.core_team', ['description' => 'By the owner']));
$p38_collect($send('update_own_as_guest_is_not_the_owner', 'gus', 'PATCH', '/views/@view.mia_private', ['name' => 'Hijack']));
$p38_collect($send('update_personal_of_another_member', 'sam', 'PATCH', '/views/@view.mia_private', ['name' => 'Hijack']));
$p38_collect($send('update_view_of_another_workspace', 'sam', 'PATCH', '/views/@view.b_workspace', ['name' => 'Hijack']));
$p38_collect($send('update_personal_view_of_another_workspace', 'sam', 'PATCH', '/views/@view.b_personal', ['name' => 'Hijack']));
$p38_collect($send('update_unknown_id', 'sam', 'PATCH', '/views/99999999', ['name' => 'x']));
$p38_collect($send('update_not_owned_wins_over_an_invalid_body', 'sam', 'PATCH', '/views/@view.mia_private', ['name' => '', 'scope' => 'x']));
$p38_collect($send('update_unknown_wins_over_an_invalid_body', 'sam', 'PATCH', '/views/99999999', ['name' => '', 'scope' => 'x']));
$p38_collect($send('update_id_beyond_i64', 'sam', 'PATCH', '/views/99999999999999999999', ['name' => 'x']));
$p38_collect($send('update_not_a_number', 'sam', 'PATCH', '/views/abc', ['name' => 'x']));

// Favorite flag.
$p38_collect($send('favorite_own_personal_on', 'sam', 'POST', '/views/@view.mine/favorite'));
$p38_collect($send('favorite_own_personal_off', 'sam', 'POST', '/views/@view.mine/favorite'));
$p38_collect($send('favorite_team_view_of_someone_else', 'sam', 'POST', '/views/@view.core_team/favorite'));
$p38_collect($send('favorite_team_view_again_by_another_user', 'gus', 'POST', '/views/@view.core_team/favorite'));
$p38_collect($send('favorite_workspace_view_as_guest', 'gus', 'POST', '/views/@view.ws_wide/favorite'));
$p38_collect($send('favorite_inertia_goes_back', 'sam', 'POST', '/views/@view.ws_wide/favorite', null, 'inertia'));
$p38_collect($send('favorite_personal_of_another_member', 'sam', 'POST', '/views/@view.mia_private/favorite'));
$p38_collect($send('favorite_view_of_another_workspace', 'sam', 'POST', '/views/@view.b_workspace/favorite'));
$p38_collect($send('favorite_personal_view_of_another_workspace', 'sam', 'POST', '/views/@view.b_personal/favorite'));
$p38_collect($send('favorite_unknown_id', 'sam', 'POST', '/views/99999999/favorite'));
$p38_collect($send('favorite_id_beyond_i64', 'sam', 'POST', '/views/99999999999999999999/favorite'));
$p38_collect($send('favorite_not_a_number', 'sam', 'POST', '/views/abc/favorite'));

// Destroy.
$p38_collect($send('destroy_own_personal', 'mia', 'DELETE', '/views/@view.mia_private'));
$p38_collect($send('destroy_again_is_not_found', 'mia', 'DELETE', '/views/@view.mia_private'));
$p38_collect($send('destroy_team_view_of_someone_else', 'sam', 'DELETE', '/views/@view.core_team'));
$p38_collect($send('destroy_workspace_view_as_admin_who_does_not_own_it', 'sam', 'DELETE', '/views/@view.ws_wide'));
$p38_collect($send('destroy_own_workspace_view', 'dan', 'DELETE', '/views/@view.ws_wide'));
$p38_collect($send('destroy_own_view_with_a_favourite_row_keeps_the_row', 'mia', 'DELETE', '/views/@view.core_team'));
$p38_collect($send('destroy_personal_of_another_member', 'sam', 'DELETE', '/views/@view.dan_private'));
$p38_collect($send('destroy_view_of_another_workspace', 'sam', 'DELETE', '/views/@view.b_workspace'));
$p38_collect($send('destroy_personal_view_of_another_workspace', 'sam', 'DELETE', '/views/@view.b_personal'));
$p38_collect($send('destroy_unknown_id', 'sam', 'DELETE', '/views/99999999'));
$p38_collect($send('destroy_inertia_goes_to_the_list', 'sam', 'DELETE', '/views/@view.ws_defaults', null, 'inertia'));
$p38_collect($send('destroy_id_beyond_i64', 'sam', 'DELETE', '/views/99999999999999999999'));
$p38_collect($send('destroy_not_a_number', 'sam', 'DELETE', '/views/abc'));

// The team of a team view removed: PHP's foreign key cascades the view away.
$p38_views['gone_team_view'] = App\Modules\Views\Models\IssueView::create([
    'workspace_id' => $p38_ws->id, 'name' => 'On a team that goes', 'owner_user_id' => $sam->id, 'scope' => 'team',
    'team_id' => $gone->id, 'filters' => [], 'grouping' => 'status', 'sorting' => 'priority',
])->id;
$p38_collect($send('show_before_the_team_is_removed', 'sam', 'GET', '/views/@view.gone_team_view'));
DB::table('teams')->where('id', $gone->id)->delete();
$p38_collect($send('show_after_the_team_is_removed', 'sam', 'GET', '/views/@view.gone_team_view'));

write_fixture($outDir, 'views-calls.json', $p38_views_calls);

// ---- favourites --------------------------------------------------------------------------------
$p38_fav_calls = [];
$p38_collect = static function (array $entry) use (&$p38_fav_calls): void {
    $p38_fav_calls[] = $entry;
};
$p38_view('fav_personal', $p38_ws, $sam, 'personal', null, []);
$p38_view('fav_team', $p38_ws, $mia, 'team', $core, []);
$p38_view('fav_ws', $p38_ws, $dan, 'workspace', null, [], favorite: true);
$p38_view('fav_ws_two', $p38_ws, $dan, 'workspace', null, []);
$p38_view('fav_ws_three', $p38_ws, $dan, 'workspace', null, []);
$p38_view('fav_ws_four', $p38_ws, $dan, 'workspace', null, []);
$send = $p38_run('favourites-calls.json');
$p38_viewType = App\Modules\Views\Models\IssueView::class;
$p38_page = ['kind' => 'inbox', 'href' => '/inbox', 'label' => 'Inbox'];

// Toggle: pages.
$p38_collect($send('toggle_page_on', 'gus', 'POST', '/favourites/toggle', $p38_page + ['icon' => 'Inbox', 'color' => '#ff0000']));
$p38_collect($send('toggle_page_off', 'gus', 'POST', '/favourites/toggle', $p38_page));
$p38_collect($send('toggle_page_on_again', 'gus', 'POST', '/favourites/toggle', $p38_page));
$p38_collect($send('toggle_page_of_another_user_is_separate', 'dan', 'POST', '/favourites/toggle', $p38_page));
$p38_collect($send('toggle_page_matches_on_href_only', 'gus', 'POST', '/favourites/toggle', ['kind' => 'inbox', 'href' => '/inbox', 'label' => 'Another label']));
$p38_collect($send('toggle_same_href_other_kind_is_another_row', 'gus', 'POST', '/favourites/toggle', ['kind' => 'page', 'href' => '/inbox', 'label' => 'Inbox page']));
$p38_collect($send('toggle_page_with_target_type_but_no_id', 'gus', 'POST', '/favourites/toggle', ['kind' => 'page', 'href' => '/projects', 'label' => 'Projects', 'target_type' => 'App\\X']));
$p38_collect($send('toggle_page_with_target_type_but_no_id_again', 'gus', 'POST', '/favourites/toggle', ['kind' => 'page', 'href' => '/projects', 'label' => 'Projects', 'target_type' => 'App\\X']));
$p38_collect($send('toggle_every_kind_page', 'gus', 'POST', '/favourites/toggle', ['kind' => 'team_view', 'href' => '/views?scope=team', 'label' => 'Team views']));
$p38_collect($send('toggle_every_kind_project', 'gus', 'POST', '/favourites/toggle', ['kind' => 'project', 'href' => '/projects/x', 'label' => 'A project', 'target_type' => 'App\\Modules\\Projects\\Models\\Project', 'target_id' => 7]));
$p38_collect($send('toggle_every_kind_cycle', 'gus', 'POST', '/favourites/toggle', ['kind' => 'cycle', 'href' => '/cycles/1', 'label' => 'A cycle', 'target_type' => 'App\\Modules\\Cycles\\Models\\Cycle', 'target_id' => 8]));
$p38_collect($send('toggle_every_kind_issue', 'gus', 'POST', '/favourites/toggle', ['kind' => 'issue', 'href' => '/issues/X-1', 'label' => 'X-1 Title', 'icon' => 'Circle', 'target_type' => 'App\\Modules\\Issues\\Models\\Issue', 'target_id' => 9]));
$p38_collect($send('toggle_issue_off_by_target_not_href', 'gus', 'POST', '/favourites/toggle', ['kind' => 'issue', 'href' => '/issues/OTHER-9', 'label' => 'Moved', 'target_type' => 'App\\Modules\\Issues\\Models\\Issue', 'target_id' => 9]));
$p38_collect($send('toggle_issue_other_type_is_another_row', 'gus', 'POST', '/favourites/toggle', ['kind' => 'issue', 'href' => '/issues/X-1', 'label' => 'X-1 Title', 'target_type' => 'Other', 'target_id' => 9]));
$p38_collect($send('toggle_target_id_zero', 'gus', 'POST', '/favourites/toggle', ['kind' => 'issue', 'href' => '/issues/X-0', 'label' => 'X-0', 'target_type' => 'T', 'target_id' => 0]));
$p38_collect($send('toggle_target_id_as_text', 'gus', 'POST', '/favourites/toggle', ['kind' => 'issue', 'href' => '/issues/X-5', 'label' => 'X-5', 'target_type' => 'T', 'target_id' => '5']));
$p38_collect($send('toggle_target_id_null_is_a_page', 'gus', 'POST', '/favourites/toggle', ['kind' => 'issue', 'href' => '/issues/X-6', 'label' => 'X-6', 'target_id' => null]));
$p38_collect($send('toggle_target_id_largest_php_int', 'gus', 'POST', '/favourites/toggle', ['kind' => 'issue', 'href' => '/issues/X-7', 'label' => 'X-7', 'target_type' => 'T', 'target_id' => 9223372036854775807]));

// Toggle: views.
$p38_viewBody = static fn (string $name, string $label = 'A view'): array => ['kind' => 'view', 'href' => '/views/@view.'.$name, 'label' => $label, 'icon' => 'Eye', 'target_type' => $p38_viewType, 'target_id' => '@view.'.$name];
$p38_collect($send('toggle_view_own_personal_on', 'sam', 'POST', '/favourites/toggle', $p38_viewBody('fav_personal')));
$p38_collect($send('toggle_view_own_personal_off', 'sam', 'POST', '/favourites/toggle', $p38_viewBody('fav_personal')));
$p38_collect($send('toggle_view_team_view_of_someone_else_on', 'sam', 'POST', '/favourites/toggle', $p38_viewBody('fav_team')));
$p38_collect($send('toggle_view_team_view_by_a_second_user_on', 'gus', 'POST', '/favourites/toggle', $p38_viewBody('fav_team')));
$p38_collect($send('toggle_view_team_view_by_the_first_user_off_clears_the_shared_flag', 'sam', 'POST', '/favourites/toggle', $p38_viewBody('fav_team')));
$p38_collect($send('toggle_view_workspace_view_with_the_flag_already_set', 'mia', 'POST', '/favourites/toggle', $p38_viewBody('fav_ws')));
$p38_collect($send('toggle_view_workspace_view_off', 'mia', 'POST', '/favourites/toggle', $p38_viewBody('fav_ws')));
$p38_collect($send('toggle_view_without_a_target_id_does_not_touch_a_view', 'mia', 'POST', '/favourites/toggle', ['kind' => 'view', 'href' => '/views/@view.fav_ws_two', 'label' => 'No target']));
$p38_collect($send('toggle_view_personal_of_another_member', 'mia', 'POST', '/favourites/toggle', $p38_viewBody('dan_private')));
$p38_collect($send('toggle_view_personal_of_another_member_again', 'mia', 'POST', '/favourites/toggle', $p38_viewBody('dan_private')));
$p38_collect($send('toggle_view_of_another_workspace', 'mia', 'POST', '/favourites/toggle', $p38_viewBody('b_workspace')));
$p38_collect($send('toggle_view_personal_of_another_workspace', 'mia', 'POST', '/favourites/toggle', $p38_viewBody('b_personal')));
$p38_collect($send('toggle_view_unknown_id', 'mia', 'POST', '/favourites/toggle',['kind' => 'view', 'href' => '/views/424242', 'label' => 'Nothing', 'target_type' => $p38_viewType, 'target_id' => 424242]));
$p38_collect($send('toggle_view_unknown_id_again', 'mia', 'POST', '/favourites/toggle', ['kind' => 'view', 'href' => '/views/424242', 'label' => 'Nothing', 'target_type' => $p38_viewType, 'target_id' => 424242]));
$p38_collect($send('toggle_view_dangling_favourite_off', 'sam', 'POST', '/favourites/toggle', ['kind' => 'view', 'href' => '/views/999999', 'label' => 'Dangling', 'target_type' => $p38_viewType, 'target_id' => 999999]));
$p38_collect($send('toggle_view_any_target_type_flips_the_flag', 'dan', 'POST', '/favourites/toggle', ['kind' => 'view', 'href' => '/views/@view.fav_ws_three', 'label' => 'Typeless', 'target_type' => 'Whatever', 'target_id' => '@view.fav_ws_three']));
$p38_collect($send('toggle_issue_kind_with_a_view_id_does_not_flip_a_flag', 'dan', 'POST', '/favourites/toggle', ['kind' => 'issue', 'href' => '/issues/Y-1', 'label' => 'Y-1', 'target_type' => 'App\\Modules\\Issues\\Models\\Issue', 'target_id' => '@view.fav_ws_four']));

// Toggle: answers.
$p38_collect($send('toggle_inertia_goes_back_with_a_flash', 'dan', 'POST', '/favourites/toggle', ['kind' => 'page', 'href' => '/cycles', 'label' => 'Cycles'], 'inertia'));
$p38_collect($send('toggle_inertia_off_goes_back_with_a_flash', 'dan', 'POST', '/favourites/toggle', ['kind' => 'page', 'href' => '/cycles', 'label' => 'Cycles'], 'inertia'));
$p38_collect($send('toggle_json_with_inertia_header_goes_back', 'dan', 'POST', '/favourites/toggle', ['kind' => 'page', 'href' => '/cycles', 'label' => 'Cycles'], 'json_inertia'));
$p38_collect($send('toggle_browser_goes_back_with_a_flash', 'dan', 'POST', '/favourites/toggle', ['kind' => 'page', 'href' => '/cycles', 'label' => 'Cycles'], 'browser'));
$p38_collect($send('toggle_browser_invalid_goes_back_with_errors', 'dan', 'POST', '/favourites/toggle', ['kind' => 'x'], 'browser'));
$p38_collect($send('toggle_inertia_invalid_goes_back_with_errors', 'dan', 'POST', '/favourites/toggle', ['kind' => 'x'], 'inertia'));

// Toggle: validation.
$p38_collect($send('toggle_missing_everything', 'dan', 'POST', '/favourites/toggle', []));
$p38_collect($send('toggle_unknown_kind', 'dan', 'POST', '/favourites/toggle', ['kind' => 'random_kind', 'href' => '/x', 'label' => 'X']));
$p38_collect($send('toggle_kind_uppercase', 'dan', 'POST', '/favourites/toggle', ['kind' => 'INBOX', 'href' => '/x', 'label' => 'X']));
$p38_collect($send('toggle_kind_an_array', 'dan', 'POST', '/favourites/toggle', ['kind' => ['inbox'], 'href' => '/x', 'label' => 'X']));
$p38_collect($send('toggle_missing_href', 'dan', 'POST', '/favourites/toggle', ['kind' => 'inbox', 'label' => 'X']));
$p38_collect($send('toggle_missing_label', 'dan', 'POST', '/favourites/toggle', ['kind' => 'inbox', 'href' => '/x']));
$p38_collect($send('toggle_href_500', 'dan', 'POST', '/favourites/toggle', ['kind' => 'inbox', 'href' => '/'.str_repeat('h', 499), 'label' => 'Long href']));
$p38_collect($send('toggle_href_501', 'dan', 'POST', '/favourites/toggle', ['kind' => 'inbox', 'href' => '/'.str_repeat('h', 500), 'label' => 'Long href']));
$p38_collect($send('toggle_label_200', 'dan', 'POST', '/favourites/toggle', ['kind' => 'inbox', 'href' => '/l200', 'label' => str_repeat('l', 200)]));
$p38_collect($send('toggle_label_201', 'dan', 'POST', '/favourites/toggle', ['kind' => 'inbox', 'href' => '/l201', 'label' => str_repeat('l', 201)]));
$p38_collect($send('toggle_icon_64_and_color_32', 'dan', 'POST', '/favourites/toggle', ['kind' => 'inbox', 'href' => '/ic64', 'label' => 'Icons', 'icon' => str_repeat('i', 64), 'color' => str_repeat('c', 32)]));
$p38_collect($send('toggle_icon_65', 'dan', 'POST', '/favourites/toggle', ['kind' => 'inbox', 'href' => '/ic65', 'label' => 'Icons', 'icon' => str_repeat('i', 65)]));
$p38_collect($send('toggle_color_33', 'dan', 'POST', '/favourites/toggle', ['kind' => 'inbox', 'href' => '/co33', 'label' => 'Colors', 'color' => str_repeat('c', 33)]));
$p38_collect($send('toggle_target_type_255', 'dan', 'POST', '/favourites/toggle', ['kind' => 'issue', 'href' => '/tt255', 'label' => 'TT', 'target_type' => str_repeat('t', 255), 'target_id' => 21]));
$p38_collect($send('toggle_target_type_256', 'dan', 'POST', '/favourites/toggle', ['kind' => 'issue', 'href' => '/tt256', 'label' => 'TT', 'target_type' => str_repeat('t', 256), 'target_id' => 22]));
$p38_collect($send('toggle_target_id_text', 'dan', 'POST', '/favourites/toggle', ['kind' => 'issue', 'href' => '/x', 'label' => 'X', 'target_type' => 'T', 'target_id' => 'abc']));
$p38_collect($send('toggle_target_id_fraction', 'dan', 'POST', '/favourites/toggle', ['kind' => 'issue', 'href' => '/x', 'label' => 'X', 'target_type' => 'T', 'target_id' => 2.5]));
$p38_collect($send('toggle_target_id_negative_is_a_500_in_php', 'dan', 'POST', '/favourites/toggle', ['kind' => 'issue', 'href' => '/x', 'label' => 'X', 'target_type' => 'T', 'target_id' => -1]));
$p38_collect($send('toggle_target_id_beyond_i64', 'dan', 'POST', '/favourites/toggle', ['kind' => 'issue', 'href' => '/x', 'label' => 'X', 'target_type' => 'T', 'target_id' => '99999999999999999999']));
$p38_collect($send('toggle_target_id_an_array', 'dan', 'POST', '/favourites/toggle', ['kind' => 'issue', 'href' => '/x', 'label' => 'X', 'target_type' => 'T', 'target_id' => [1]]));
$p38_collect($send('toggle_label_a_number', 'dan', 'POST', '/favourites/toggle', ['kind' => 'issue', 'href' => '/x', 'label' => 5]));
$p38_collect($send('toggle_all_invalid_at_once', 'dan', 'POST', '/favourites/toggle', ['kind' => 'x', 'href' => str_repeat('h', 501), 'label' => str_repeat('l', 201), 'target_type' => str_repeat('t', 256), 'target_id' => 'x', 'icon' => str_repeat('i', 65), 'color' => str_repeat('c', 33)]));
$p38_collect($send('toggle_href_any_scheme_is_stored', 'dan', 'POST', '/favourites/toggle', ['kind' => 'page', 'href' => 'javascript:alert(1)', 'label' => 'Scripted']));
$p38_collect($send('toggle_href_absolute_url_is_stored', 'dan', 'POST', '/favourites/toggle', ['kind' => 'page', 'href' => 'https://example.com/a?b=c', 'label' => 'Elsewhere']));

// Update.
$p38_collect($send('update_sort_order', 'sam', 'PATCH', '/favourites/@fav.sam_page', ['sort_order' => 5]));
$p38_collect($send('update_sort_order_noop', 'sam', 'PATCH', '/favourites/@fav.sam_page', ['sort_order' => 5]));
$p38_collect($send('update_sort_order_zero', 'sam', 'PATCH', '/favourites/@fav.sam_page', ['sort_order' => 0]));
$p38_collect($send('update_sort_order_as_text', 'sam', 'PATCH', '/favourites/@fav.sam_page', ['sort_order' => '7']));
$p38_collect($send('update_empty_body', 'sam', 'PATCH', '/favourites/@fav.sam_page', []));
$p38_collect($send('update_only_sort_order_is_taken', 'sam', 'PATCH', '/favourites/@fav.sam_page', ['sort_order' => 1, 'label' => 'Hijack', 'href' => '/hijack', 'kind' => 'issue', 'user_id' => 1, 'target_id' => 3]));
$p38_collect($send('update_sort_order_largest_in_the_column', 'sam', 'PATCH', '/favourites/@fav.sam_page', ['sort_order' => 4294967295]));
$p38_collect($send('update_sort_order_beyond_the_column_is_a_500_in_php', 'sam', 'PATCH', '/favourites/@fav.sam_page', ['sort_order' => 4294967296]));
$p38_collect($send('update_sort_order_negative', 'sam', 'PATCH', '/favourites/@fav.sam_page', ['sort_order' => -1]));
$p38_collect($send('update_sort_order_text', 'sam', 'PATCH', '/favourites/@fav.sam_page', ['sort_order' => 'abc']));
$p38_collect($send('update_sort_order_fraction', 'sam', 'PATCH', '/favourites/@fav.sam_page', ['sort_order' => 1.5]));
$p38_collect($send('update_sort_order_null', 'sam', 'PATCH', '/favourites/@fav.sam_page', ['sort_order' => null]));
$p38_collect($send('update_sort_order_beyond_i64', 'sam', 'PATCH', '/favourites/@fav.sam_page', ['sort_order' => '99999999999999999999']));
$p38_collect($send('update_inertia_goes_back', 'sam', 'PATCH', '/favourites/@fav.sam_page', ['sort_order' => 2], 'inertia'));
$p38_collect($send('update_inertia_invalid_goes_back', 'sam', 'PATCH', '/favourites/@fav.sam_page', ['sort_order' => -1], 'inertia'));
$p38_collect($send('update_favourite_of_another_user', 'sam', 'PATCH', '/favourites/@fav.mia_page', ['sort_order' => 9]));
$p38_collect($send('update_favourite_of_another_workspace', 'sam', 'PATCH', '/favourites/@fav.ben_page', ['sort_order' => 9]));
$p38_collect($send('update_unknown_id', 'sam', 'PATCH', '/favourites/99999999', ['sort_order' => 9]));
$p38_collect($send('update_not_found_wins_over_an_invalid_body', 'sam', 'PATCH', '/favourites/@fav.mia_page', ['sort_order' => -1]));
$p38_collect($send('update_id_beyond_i64', 'sam', 'PATCH', '/favourites/99999999999999999999', ['sort_order' => 1]));
$p38_collect($send('update_not_a_number', 'sam', 'PATCH', '/favourites/abc', ['sort_order' => 1]));
$p38_collect($send('update_id_zero', 'sam', 'PATCH', '/favourites/0', ['sort_order' => 1]));

// Destroy.
$p38_collect($send('destroy_own_view_favourite_clears_the_shared_flag', 'sam', 'DELETE', '/favourites/@fav.sam_view_team'));
$p38_collect($send('destroy_own_page', 'sam', 'DELETE', '/favourites/@fav.sam_page'));
$p38_collect($send('destroy_again_is_not_found', 'sam', 'DELETE', '/favourites/@fav.sam_page'));
$p38_collect($send('destroy_dangling_view_favourite', 'sam', 'DELETE', '/favourites/@fav.sam_dangling'));
$p38_collect($send('destroy_favourite_of_another_user', 'sam', 'DELETE', '/favourites/@fav.mia_page'));
$p38_collect($send('destroy_favourite_of_another_workspace', 'sam', 'DELETE', '/favourites/@fav.ben_page'));
$p38_collect($send('destroy_view_favourite_of_another_workspace', 'sam', 'DELETE', '/favourites/@fav.ben_view'));
$p38_collect($send('destroy_unknown_id', 'sam', 'DELETE', '/favourites/99999999'));
$p38_collect($send('destroy_inertia_goes_back', 'mia', 'DELETE', '/favourites/@fav.mia_page', null, 'inertia'));
$p38_collect($send('destroy_id_beyond_i64', 'sam', 'DELETE', '/favourites/99999999999999999999'));
$p38_collect($send('destroy_not_a_number', 'sam', 'DELETE', '/favourites/abc'));
$p38_collect($send('destroy_id_zero', 'sam', 'DELETE', '/favourites/0'));

write_fixture($outDir, 'favourites-calls.json', $p38_fav_calls);

DB::rollBack();
foreach ($p38_counters as $p38_table => $p38_next) {
    DB::statement("ALTER TABLE `{$p38_table}` AUTO_INCREMENT = {$p38_next}");
}
app()->forgetInstance('current.workspace');
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow('2026-01-15 12:00:00');
