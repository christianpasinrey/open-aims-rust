<?php

declare(strict_types=1);

/*
 * Phase 2, Task 2.3: `GET /issues/{identifier}` (Inertia `issues/Show`) and
 * `GET /issues/{identifier}/preview`.
 *
 * Fixtures: inertia-issues-show.json, inertia-issues-show-archived.json,
 * inertia-issues-show-minimal.json, inertia-issues-show-left-author.json,
 * inertia-issues-show-big-plan.json, issues-show-errors.json, issues-preview.json.
 *
 * Writes go through the real routes wherever PHP has one (POST /issues, PATCH, archive,
 * resources), so the recorder writes the activity rows; rows PHP has no web route for are made
 * with the models. The Rust test (tests/issues_show.rs) rebuilds the same data, step by step at
 * the same instants: keep the two in sync.
 */

use Illuminate\Http\Request;
use Illuminate\Http\UploadedFile;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;
use Symfony\Component\HttpFoundation\Response as HttpResponse;

DB::beginTransaction();
$p23_base = Carbon::parse('2026-02-02 09:00:00', 'UTC');
$p23_n = 0;
$p23_at = static function (int $minute) use ($p23_base): void {
    Carbon::setTestNow($p23_base->copy()->addMinutes($minute));
};
$p23_at(0);

$p23_user = static function (string $name, string $email): App\Models\User {
    $user = new App\Models\User(['name' => $name, 'email' => $email, 'password' => 'password']);
    $user->forceFill(['email_verified_at' => Carbon::now()])->save();

    return $user;
};

// ---- the dataset ------------------------------------------------------------------------------
$p23_at(1);
$sam = $p23_user('Sam Owner', 'sam@show.test');
$mia = $p23_user('Mia Member', 'mia@show.test');
$leo = $p23_user('Leo Leaver', 'leo@show.test');
$p23_at(2);
$p23_ws = App\Modules\Workspaces\Models\Workspace::create([
    'name' => 'Show Lab', 'slug' => 'show-lab', 'owner_user_id' => $sam->id, 'join_policy' => 'request',
]);
foreach ([[$sam, 'owner'], [$mia, 'member'], [$leo, 'member']] as [$member, $role]) {
    App\Modules\Workspaces\Models\WorkspaceMember::create([
        'workspace_id' => $p23_ws->id, 'user_id' => $member->id, 'role' => $role, 'joined_at' => Carbon::now(),
    ]);
}
app()->instance('current.workspace', $p23_ws);
$p23_at(3);
$core = app(App\Modules\Teams\Support\TeamProvisioner::class)->create($p23_ws, 'Core', 'SHW');
$core->update(['color' => '#6366f1']);
$design = app(App\Modules\Teams\Support\TeamProvisioner::class)->create($p23_ws, 'Design', 'DSG');
$design->update(['color' => '#ec4899']);
$p23_states = App\Modules\Teams\Models\WorkflowState::query()->where('team_id', $core->id)->get()->keyBy('name');
$p23_dstates = App\Modules\Teams\Models\WorkflowState::query()->where('team_id', $design->id)->get()->keyBy('name');

$p23_at(4);
$p23_labels = [];
foreach ([['bug', '#ef4444'], ['feature', '#22c55e'], ['docs', '#3b82f6']] as [$name, $color]) {
    $p23_labels[$name] = App\Modules\Teams\Models\Label::create(['team_id' => $core->id, 'name' => $name, 'color' => $color]);
}
App\Modules\Teams\Models\Label::create(['team_id' => $design->id, 'name' => 'ux', 'color' => '#a855f7']);
$platform = App\Modules\Projects\Models\Project::create([
    'workspace_id' => $p23_ws->id, 'name' => 'Platform', 'slug' => 'platform',
    'creator_user_id' => $sam->id, 'color' => '#0ea5e9', 'icon' => 'rocket',
]);
$website = App\Modules\Projects\Models\Project::create([
    'workspace_id' => $p23_ws->id, 'name' => 'Website', 'slug' => 'website',
    'creator_user_id' => $sam->id, 'color' => '#f97316', 'icon' => 'globe',
]);
$beta = App\Modules\Projects\Models\ProjectMilestone::create(['project_id' => $platform->id, 'name' => 'Beta', 'sort_order' => 0]);
$p23_cycle1 = App\Modules\Cycles\Models\Cycle::create([
    'team_id' => $core->id, 'name' => 'Sprint 1', 'number' => 1,
    'starts_at' => Carbon::parse('2026-01-26 00:00:00', 'UTC'), 'ends_at' => Carbon::parse('2026-02-09 00:00:00', 'UTC'),
]);
$p23_cycle2 = App\Modules\Cycles\Models\Cycle::create([
    'team_id' => $core->id, 'name' => 'Sprint 2', 'number' => 2,
    'starts_at' => Carbon::parse('2026-02-09 00:00:00', 'UTC'), 'ends_at' => Carbon::parse('2026-02-23 00:00:00', 'UTC'),
]);

/** A request as `$user` (JSON answers; the page requests use the Inertia headers). */
$p23_request = static function (App\Models\User $user, string $method, string $uri, array $params = [], array $files = [], array $headers = []) use ($kernel): HttpResponse {
    app('session.store')->flush();
    $auth = app('auth');
    $auth->shouldUse('web');
    $auth->guard('web')->setUser(App\Models\User::findOrFail($user->id));
    app()->forgetInstance('current.workspace');
    $server = ['HTTP_ACCEPT' => 'application/json', 'HTTP_REFERER' => BASE_URL.'/issues'] + $headers;

    return $kernel->handle(Request::create(BASE_URL.$uri, $method, $params, [], $files, $server));
};
$p23_ok = static function (HttpResponse $response, string $what): void {
    if (! in_array($response->getStatusCode(), [200, 201, 302, 303], true)) {
        throw new RuntimeException("{$what} answered HTTP {$response->getStatusCode()}: ".substr((string) $response->getContent(), 0, 400));
    }
};
$p23_page = static function (App\Models\User $user, string $identifier) use ($p23_request, $inertiaVersion): stdClass {
    $response = $p23_request($user, 'GET', '/issues/'.$identifier, [], [], [
        'HTTP_ACCEPT' => 'text/html, application/xhtml+xml',
        'HTTP_X_INERTIA' => 'true',
        'HTTP_X_INERTIA_VERSION' => $inertiaVersion,
        'HTTP_X_REQUESTED_WITH' => 'XMLHttpRequest',
    ]);
    if ($response->getStatusCode() !== 200) {
        throw new RuntimeException("GET /issues/{$identifier} answered HTTP {$response->getStatusCode()}");
    }
    $page = json_decode((string) $response->getContent());

    return (object) ['component' => $page->component, 'props' => $page->props, 'url' => $page->url];
};
/** The media file names are random (`hashName()`): keep the id and drop the name. */
$p23_scrub = static function (mixed $value) use (&$p23_scrub): mixed {
    if (is_array($value)) {
        return array_map($p23_scrub, $value);
    }
    if ($value instanceof stdClass) {
        foreach (get_object_vars($value) as $k => $v) {
            $value->{$k} = $p23_scrub($v);
        }

        return $value;
    }

    return is_string($value) ? preg_replace('#/storage/(\d+)/[^/]+$#', '/storage/$1/<file>', $value) : $value;
};
$p23_dump = static function (string $file, App\Models\User $user, string $identifier) use ($p23_page, $p23_scrub, $outDir): void {
    write_fixture($outDir, $file, normalize_document($p23_scrub($p23_page($user, $identifier)), 'root'));
};
$p23_issue = static function (string $identifier): App\Modules\Issues\Models\Issue {
    [$key, $number] = explode('-', $identifier);
    app()->instance('current.workspace', App\Modules\Workspaces\Models\Workspace::query()->where('slug', 'show-lab')->firstOrFail());

    return App\Modules\Issues\Models\Issue::query()
        ->whereIn('team_id', App\Modules\Teams\Models\Team::query()->where('key', $key)->pluck('id'))
        ->where('number', (int) $number)->firstOrFail();
};
$p23_recorder = app(App\Modules\Issues\Support\IssueActivityRecorder::class);

// ---- SHW-1: through the real routes ----------------------------------------------------------
$p23_at(10);
$p23_ok($p23_request($sam, 'POST', '/issues', [
    'title' => 'Full issue', 'team_key' => 'shw', 'priority' => 3,
    'description' => "First line\n\nSecond paragraph with <b>markup</b> & ünïcode",
]), 'POST /issues');
$p23_at(11);
$p23_ok($p23_request($sam, 'PATCH', '/issues/SHW-1', [
    'workflow_state_id' => $p23_states['In Progress']->id, 'priority' => 2, 'assignee_user_id' => $mia->id,
    'project_id' => $platform->id, 'cycle_id' => $p23_cycle1->id, 'estimate' => 3, 'due_date' => '2026-03-01',
    'labels' => [$p23_labels['bug']->id],
]), 'PATCH 1');
// The milestone has no web route: the recorder is called as the MCP tools call it.
$p23_at(12);
$full = $p23_issue('SHW-1');
$snap = $p23_recorder->snapshot($full);
$full->update(['project_milestone_id' => $beta->id]);
$p23_recorder->record($full->fresh(['labels']), $snap['before'], $snap['labelIds'], $sam->id);
$p23_at(13);
$p23_ok($p23_request($mia, 'PATCH', '/issues/SHW-1', [
    'title' => 'Full issue, renamed', 'description' => 'A new description',
    'labels' => [$p23_labels['bug']->id, $p23_labels['feature']->id],
]), 'PATCH 2');

// ---- the other issues of the team (models: PHP has no web route for parent, relations) --------
$p23_at(14);
$p23_make = static function (App\Modules\Teams\Models\Team $team, int $number, string $title, $state, array $extra = []) use ($p23_ws, $sam): App\Modules\Issues\Models\Issue {
    app()->instance('current.workspace', $p23_ws);

    return App\Modules\Issues\Models\Issue::create([
        'workspace_id' => $p23_ws->id, 'team_id' => $team->id, 'number' => $number, 'title' => $title,
        'workflow_state_id' => $state->id, 'creator_user_id' => $sam->id,
    ] + $extra);
};
$p23_issues = [];
$p23_issues[2] = $p23_make($core, 2, 'Parent issue', $p23_states['Backlog']);
$p23_at(15);
$p23_issues[3] = $p23_make($core, 3, 'Child one', $p23_states['Todo'], ['parent_issue_id' => $full->id, 'priority' => 1, 'assignee_user_id' => $mia->id]);
$p23_at(16);
$p23_issues[4] = $p23_make($core, 4, 'Child two', $p23_states['Done'], ['parent_issue_id' => $full->id]);
foreach ([5 => 'Blocker', 6 => 'Downstream', 7 => 'Related A', 8 => 'Related B', 9 => 'Original', 10 => 'Trashed target', 11 => 'Points at trashed', 12 => 'Left author', 13 => 'Big plan'] as $number => $title) {
    $p23_at(16 + $number);
    $p23_issues[$number] = $p23_make($core, $number, $title, $number % 2 === 0 ? $p23_states['Todo'] : $p23_states['In Progress']);
}
$p23_at(30);
$p23_dsg1 = $p23_make($design, 1, 'Design review', $p23_dstates['Backlog']);
$full->update(['parent_issue_id' => $p23_issues[2]->id]);
$core->update(['issue_counter' => 13]);
$design->update(['issue_counter' => 1]);

$p23_at(31);
$p23_relation = static function (int $source, int $target, string $type) use ($sam): void {
    App\Modules\Issues\Models\IssueRelation::create(['source_issue_id' => $source, 'target_issue_id' => $target, 'type' => $type, 'created_by_user_id' => $sam->id]);
};
$p23_relation($full->id, $p23_issues[6]->id, 'blocks');
$p23_relation($p23_issues[5]->id, $full->id, 'blocks');
$p23_relation($full->id, $p23_issues[7]->id, 'related');
$p23_relation($p23_issues[7]->id, $full->id, 'related');
$p23_relation($p23_issues[8]->id, $full->id, 'related');
$p23_relation($full->id, $p23_issues[9]->id, 'duplicate');
$p23_relation($full->id, $p23_dsg1->id, 'related');

// comments, resources, plans
$p23_at(32);
$p23_c1 = App\Modules\Issues\Models\Comment::create(['issue_id' => $full->id, 'user_id' => $sam->id, 'body' => 'First comment']);
$p23_at(33);
App\Modules\Issues\Models\Comment::create(['issue_id' => $full->id, 'user_id' => $mia->id, 'body' => 'A reply', 'parent_comment_id' => $p23_c1->id]);
$p23_at(34);
$p23_c1->update(['body' => 'First comment (edited)', 'edited_at' => Carbon::now()]);
$p23_at(35);
$p23_ok($p23_request($sam, 'POST', '/issues/SHW-1/resources', ['type' => 'link', 'name' => 'Design doc', 'url' => 'https://example.com/design']), 'POST link');
$p23_at(36);
$p23_ok($p23_request($mia, 'POST', '/issues/SHW-1/resources', ['type' => 'file'], [
    'file' => UploadedFile::fake()->create('spec.pdf', 12, 'application/pdf'),
]), 'POST file');
$p23_at(37);
app()->instance('current.workspace', $p23_ws);
App\Modules\Issues\Models\IssueResource::create(['issue_id' => $full->id, 'type' => 'link', 'is_plan' => true, 'name' => 'Plan link', 'url' => 'https://example.com/plan']);
$p23_plan = static function (App\Modules\Issues\Models\Issue $issue, string $content, ?array $libs, int $version, bool $current): void {
    App\Models\Plan::create([
        'planable_type' => $issue->getMorphClass(), 'planable_id' => $issue->id, 'format' => 'html',
        'content' => $content, 'libs' => $libs, 'version' => $version, 'is_current' => $current,
    ]);
};
$p23_at(38);
$p23_plan($full, '<h1>Plan v1</h1>', null, 1, false);
$p23_at(39);
$p23_plan($full, '<h1>Plan v2</h1><p>Mermaid &amp; charts</p>', ['mermaid', 'chartjs'], 2, true);

$p23_at(40);
$p23_dump('inertia-issues-show.json', $sam, 'SHW-1');

// ---- previews (before the second round of writes) --------------------------------------------
$p23_cases = [];
$p23_case = static function (string $name, string $uri, App\Models\User $as, bool $json = true) use (&$p23_cases, $p23_request): void {
    $response = $p23_request($as, 'GET', $uri);
    $body = json_decode((string) $response->getContent());
    $p23_cases[] = ['name' => $name, 'uri' => $uri, 'status' => $response->getStatusCode(), 'body' => normalize_document($body, 'root')];
};
$p23_case('full', '/issues/SHW-1/preview', $sam);
$p23_case('lowercase_key', '/issues/shw-1/preview', $sam);
$p23_case('other_team_issue', '/issues/DSG-1/preview', $sam);
$p23_case('state_only', '/issues/SHW-2/preview', $mia);
$p23_case('unknown_team', '/issues/ZZZ-1/preview', $sam);
$p23_case('unknown_number', '/issues/SHW-999/preview', $sam);
$p23_case('team_of_another_workspace', '/issues/'.$a['team']->key.'-1/preview', $sam);
$p23_case('bad_identifier', '/issues/nonsense/preview', $sam);

// ---- second round: every remaining activity kind, then archive -------------------------------
$p23_at(41);
$p23_ok($p23_request($sam, 'PATCH', '/issues/SHW-1', [
    'assignee_user_id' => null, 'project_id' => null, 'cycle_id' => null, 'priority' => 0,
    'estimate' => null, 'due_date' => null, 'labels' => [$p23_labels['feature']->id],
]), 'PATCH 3');
$p23_at(42);
$p23_link = App\Modules\Issues\Models\IssueResource::query()->where('issue_id', $full->id)->where('name', 'Design doc')->firstOrFail();
$p23_ok($p23_request($sam, 'DELETE', '/issues/SHW-1/resources/'.$p23_link->id), 'DELETE resource');
$p23_at(43);
$p23_ok($p23_request($sam, 'POST', '/issues/SHW-1/archive'), 'archive');
$p23_at(44);
$p23_ok($p23_request($sam, 'POST', '/issues/SHW-1/unarchive'), 'unarchive');
$p23_at(45);
$p23_ok($p23_request($mia, 'POST', '/issues/SHW-1/archive'), 'archive again');
$p23_at(46);
$p23_dump('inertia-issues-show-archived.json', $sam, 'SHW-1');

// ---- the other shapes -------------------------------------------------------------------------
// An author who has left the workspace (PHP has no route that removes a member: the row is deleted).
$p23_at(47);
$p23_ok($p23_request($leo, 'PATCH', '/issues/SHW-12', ['title' => 'Left author (renamed)']), 'PATCH 12');
$p23_at(48);
app()->instance('current.workspace', $p23_ws);
App\Modules\Issues\Models\Comment::create(['issue_id' => $p23_issues[12]->id, 'user_id' => $leo->id, 'body' => 'Goodbye']);
App\Modules\Workspaces\Models\WorkspaceMember::query()->where('workspace_id', $p23_ws->id)->where('user_id', $leo->id)->delete();
$p23_at(49);
$p23_dump('inertia-issues-show-left-author.json', $sam, 'SHW-12');

// A plan over 200 KiB.
$p23_at(50);
app()->instance('current.workspace', $p23_ws);
$p23_plan($p23_issues[13], str_repeat('x', 205 * 1024), ['mermaid'], 1, true);
$p23_dump('inertia-issues-show-big-plan.json', $sam, 'SHW-13');

// An issue with nothing optional, created through the route.
$p23_at(51);
$p23_ok($p23_request($sam, 'POST', '/issues', ['title' => 'Minimal issue', 'team_key' => 'SHW']), 'POST minimal');
$p23_at(52);
$p23_dump('inertia-issues-show-minimal.json', $sam, 'SHW-14');
$p23_case('minimal', '/issues/SHW-14/preview', $sam);

// A relation to an issue that was deleted afterwards (PHP: 500), and the trashed issue itself.
$p23_at(53);
app()->instance('current.workspace', $p23_ws);
$p23_relation($p23_issues[11]->id, $p23_issues[10]->id, 'blocks');
$p23_issues[10]->delete();
$p23_at(54);
$p23_case('trashed', '/issues/SHW-10/preview', $sam);
write_fixture($outDir, 'issues-preview.json', $p23_cases);

$p23_errors = [];
foreach ([
    'relation_to_a_trashed_issue' => ['/issues/SHW-11', $sam],
    'trashed_issue' => ['/issues/SHW-10', $sam],
    'unknown_number' => ['/issues/SHW-999', $sam],
    'unknown_team' => ['/issues/ZZZ-1', $sam],
    'team_of_another_workspace' => ['/issues/'.$a['team']->key.'-1', $sam],
    'bad_identifier' => ['/issues/nonsense', $sam],
] as $name => [$uri, $as]) {
    $response = $p23_request($as, 'GET', $uri);
    $p23_errors[] = ['name' => $name, 'uri' => $uri, 'status' => $response->getStatusCode(), 'body' => normalize_document(json_decode((string) $response->getContent()), 'root')];
}
write_fixture($outDir, 'issues-show-errors.json', $p23_errors);

DB::rollBack();
app()->forgetInstance('current.workspace');
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow('2026-01-15 12:00:00');
