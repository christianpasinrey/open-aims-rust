<?php

declare(strict_types=1);

/*
 * Phase 3, Task 3.4: the project read routes. `GET /projects`, `GET /projects/{slug}` (Inertia
 * `projects/Index`, `projects/Show`), `GET /projects/{slug}/preview` (JSON) and
 * `GET /projects/{slug}/milestones/{milestone}` (Inertia `projects/milestones/Show`).
 *
 * Fixtures: inertia-projects-index.json, inertia-projects-index-team-target.json,
 * inertia-projects-index-status-issues.json, inertia-projects-index-unknown.json,
 * inertia-projects-show.json, inertia-projects-show-minimal.json, inertia-projects-show-big-plan.json,
 * inertia-projects-index-left.json, inertia-projects-show-left-lead.json, projects-preview.json, inertia-project-milestone.json (on track),
 * inertia-project-milestone-overdue.json, -done.json, -completed.json, -unscheduled.json,
 * projects-read-errors.json.
 *
 * Resources go through the real routes (the file needs its media); every other row is made with
 * the models, at the minutes below. The Rust test (tests/projects_read.rs) rebuilds the same data,
 * step by step at the same instants: keep the two in sync. Requests are made on 2026-03-10 12:00
 * UTC (the clock the milestone schedule reads).
 */

use Illuminate\Http\Request;
use Illuminate\Http\UploadedFile;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;
use Symfony\Component\HttpFoundation\Response as HttpResponse;

DB::beginTransaction();
$p34_base = Carbon::parse('2026-03-02 09:00:00', 'UTC');
$p34_at = static function (int $minute) use ($p34_base): void {
    Carbon::setTestNow($p34_base->copy()->addMinutes($minute));
};
$p34_at(0);

$p34_user = static function (string $name, string $email): App\Models\User {
    $user = new App\Models\User(['name' => $name, 'email' => $email, 'password' => 'password']);
    $user->forceFill(['email_verified_at' => Carbon::now()])->save();

    return $user;
};

// ---- the dataset ------------------------------------------------------------------------------
$p34_at(1);
$sam = $p34_user('Sam Owner', 'sam@proj.test');
$mia = $p34_user('Mia Member', 'mia@proj.test');
$leo = $p34_user('Leo Leaver', 'leo@proj.test');
$dan = $p34_user('Dan Dev', 'dan@proj.test');
$p34_at(2);
$p34_ws = App\Modules\Workspaces\Models\Workspace::create([
    'name' => 'Proj Lab', 'slug' => 'p34-proj-lab', 'owner_user_id' => $sam->id, 'join_policy' => 'request',
]);
foreach ([[$sam, 'owner'], [$mia, 'member'], [$leo, 'member'], [$dan, 'member']] as [$member, $role]) {
    App\Modules\Workspaces\Models\WorkspaceMember::create([
        'workspace_id' => $p34_ws->id, 'user_id' => $member->id, 'role' => $role, 'joined_at' => Carbon::now(),
    ]);
}
app()->instance('current.workspace', $p34_ws);
$p34_at(3);
$core = app(App\Modules\Teams\Support\TeamProvisioner::class)->create($p34_ws, 'Core', 'PRJ');
$core->update(['color' => '#6366f1']);
$design = app(App\Modules\Teams\Support\TeamProvisioner::class)->create($p34_ws, 'Design', 'DSG');
$design->update(['color' => '#ec4899']);
$p34_states = App\Modules\Teams\Models\WorkflowState::query()->where('team_id', $core->id)->get()->keyBy('name');
$p34_dstates = App\Modules\Teams\Models\WorkflowState::query()->where('team_id', $design->id)->get()->keyBy('name');

$p34_at(4);
$p34_labels = [];
foreach ([['bug', '#ef4444'], ['feature', '#22c55e']] as [$name, $color]) {
    $p34_labels[$name] = App\Modules\Teams\Models\Label::create(['team_id' => $core->id, 'name' => $name, 'color' => $color]);
}
$p34_labels['ux'] = App\Modules\Teams\Models\Label::create(['team_id' => $design->id, 'name' => 'ux', 'color' => '#a855f7']);

$p34_at(5);
$p34_project = static function (array $fields) use ($p34_ws): App\Modules\Projects\Models\Project {
    $project = new App\Modules\Projects\Models\Project();
    $project->forceFill($fields + ['workspace_id' => $p34_ws->id])->save();

    return $project;
};
$p34_long = 'The platform rebuild, <b>phase one</b>: '.str_repeat('a long description that goes on and on. ', 8).'The end of it.';
$platform = $p34_project([
    'name' => 'Platform', 'slug' => 'platform-core', 'description' => $p34_long, 'state' => 'started',
    'priority' => 2, 'lead_user_id' => $sam->id, 'creator_user_id' => $sam->id,
    'start_date' => '2026-02-01', 'target_date' => '2026-04-01', 'color' => '#0ea5e9', 'icon' => 'rocket',
]);
$website = $p34_project([
    'name' => 'Website', 'slug' => 'website', 'state' => 'planned', 'lead_user_id' => $mia->id,
    'creator_user_id' => $sam->id, 'target_date' => '2026-03-01', 'color' => '#f97316', 'icon' => 'globe',
]);
$legacy = $p34_project([
    'name' => 'Legacy', 'slug' => 'legacy', 'description' => 'Wrap it up', 'state' => 'completed',
    'lead_user_id' => $leo->id, 'creator_user_id' => $sam->id, 'start_date' => '2026-01-05',
    'target_date' => '2026-02-20', 'completed_at' => '2026-02-20 10:00:00', 'color' => '#64748b',
]);
$ideas = $p34_project([
    'name' => 'Ideas', 'slug' => 'ideas', 'description' => 'Short and sweet', 'state' => 'backlog',
    'creator_user_id' => $sam->id, 'color' => '#a855f7',
]);
$minimal = $p34_project(['name' => 'Minimal', 'slug' => 'minimal', 'creator_user_id' => $sam->id]);
$bigplan = $p34_project(['name' => 'Big plan', 'slug' => 'bigplan', 'state' => 'paused', 'creator_user_id' => $sam->id]);
$gone = $p34_project(['name' => 'Gone', 'slug' => 'gone', 'state' => 'started', 'creator_user_id' => $sam->id]);

$platform->teams()->attach([$core->id]);
$website->teams()->attach([$design->id]);
$legacy->teams()->attach([$core->id]);
$platform->labels()->attach([$p34_labels['bug']->id]);
foreach ([[$platform, $sam, 'lead'], [$platform, $mia, 'contributor'], [$platform, $leo, 'contributor'], [$legacy, $leo, 'lead'], [$website, $mia, 'lead']] as [$project, $member, $role]) {
    $pm = new App\Modules\Projects\Models\ProjectMember();
    $pm->forceFill(['project_id' => $project->id, 'user_id' => $member->id, 'role' => $role])->save();
}

$p34_milestone = static function (App\Modules\Projects\Models\Project $project, string $name, int $order, ?string $target, ?string $completed, ?string $description = null): App\Modules\Projects\Models\ProjectMilestone {
    $milestone = new App\Modules\Projects\Models\ProjectMilestone();
    $milestone->forceFill([
        'project_id' => $project->id, 'name' => $name, 'sort_order' => $order, 'target_date' => $target,
        'completed_at' => $completed, 'description' => $description,
    ])->save();

    return $milestone;
};
$alpha = $p34_milestone($platform, 'Alpha', 0, '2026-02-15', '2026-02-20 09:00:00', 'First cut');
$beta = $p34_milestone($platform, 'Beta', 1, '2026-03-25', null, 'Public beta');
$pilot = $p34_milestone($platform, 'Pilot', 2, '2026-03-05', null);
$launch = $p34_milestone($platform, 'Launch', 3, '2026-03-20', null);
$someday = $p34_milestone($platform, 'Someday', 4, null, null);
$dropped = $p34_milestone($platform, 'Dropped', 5, '2026-03-30', null);
$dropped->delete();
$p34_milestone($gone, 'Gone milestone', 0, '2026-03-01', null);

// ---- issues -----------------------------------------------------------------------------------
$p34_make = static function (int $minute, App\Modules\Teams\Models\Team $team, int $number, string $title, $state, array $extra = []) use ($p34_ws, $sam, $p34_at): App\Modules\Issues\Models\Issue {
    $p34_at($minute);
    app()->instance('current.workspace', $p34_ws);
    $issue = new App\Modules\Issues\Models\Issue();
    $issue->forceFill([
        'workspace_id' => $p34_ws->id, 'team_id' => $team->id, 'number' => $number, 'title' => $title,
        'workflow_state_id' => $state->id, 'creator_user_id' => $sam->id,
    ] + $extra)->save();

    return $issue;
};
$p34_i = [];
$p34_i[1] = $p34_make(20, $core, 1, 'Ship API', $p34_states['In Progress'], ['project_id' => $platform->id, 'priority' => 1, 'assignee_user_id' => $mia->id, 'project_milestone_id' => $beta->id]);
$p34_i[2] = $p34_make(21, $core, 2, 'Write docs', $p34_states['Todo'], ['project_id' => $platform->id, 'project_milestone_id' => $beta->id]);
$p34_i[3] = $p34_make(22, $core, 3, 'Fix auth', $p34_states['Done'], ['project_id' => $platform->id, 'priority' => 2, 'assignee_user_id' => $mia->id, 'project_milestone_id' => $beta->id, 'completed_at' => '2026-03-01 10:00:00']);
$p34_i[4] = $p34_make(23, $core, 4, 'Old task', $p34_states['Done'], ['project_id' => $platform->id, 'priority' => 3, 'assignee_user_id' => $leo->id, 'project_milestone_id' => $launch->id, 'completed_at' => '2026-03-02 10:00:00']);
$p34_i[5] = $p34_make(24, $core, 5, 'Another done', $p34_states['Done'], ['project_id' => $platform->id, 'priority' => 4, 'assignee_user_id' => $sam->id, 'project_milestone_id' => $launch->id]);
$p34_i[6] = $p34_make(25, $core, 6, 'Overdue work', $p34_states['Todo'], ['project_id' => $platform->id, 'priority' => 3, 'assignee_user_id' => $sam->id, 'project_milestone_id' => $pilot->id]);
$p34_i[7] = $p34_make(26, $core, 7, 'Archived one', $p34_states['Done'], ['project_id' => $platform->id, 'project_milestone_id' => $beta->id, 'completed_at' => '2026-03-02 11:00:00', 'archived_at' => '2026-03-03 09:00:00']);
$p34_i[8] = $p34_make(27, $core, 8, 'Trashed one', $p34_states['Todo'], ['project_id' => $platform->id, 'project_milestone_id' => $beta->id]);
$p34_i[8]->delete();
$p34_i[9] = $p34_make(28, $design, 1, 'Design pass', $p34_dstates['Backlog'], ['project_id' => $platform->id, 'priority' => 2, 'assignee_user_id' => $sam->id]);
$p34_i[10] = $p34_make(29, $design, 2, 'Design done', $p34_dstates['Done'], ['project_id' => $platform->id, 'priority' => 1, 'project_milestone_id' => $pilot->id, 'completed_at' => '2026-03-04 10:00:00']);
$p34_i[11] = $p34_make(30, $core, 9, 'Legacy cleanup', $p34_states['Done'], ['project_id' => $legacy->id, 'assignee_user_id' => $leo->id, 'completed_at' => '2026-02-19 10:00:00']);
$core->update(['issue_counter' => 9]);
$design->update(['issue_counter' => 2]);
foreach ([[1, 'bug'], [1, 'feature'], [9, 'ux']] as [$number, $label]) {
    DB::table('issue_labels')->insert(['issue_id' => $p34_i[$number]->id, 'label_id' => $p34_labels[$label]->id, 'created_at' => Carbon::now(), 'updated_at' => Carbon::now()]);
}

// ---- the project's history --------------------------------------------------------------------
$p34_activity = static function (int $minute, string $kind, ?App\Models\User $actor, ?array $payload) use ($platform, $p34_at): void {
    $p34_at($minute);
    $row = new App\Modules\Projects\Models\ProjectActivity();
    $row->forceFill([
        'project_id' => $platform->id, 'actor_user_id' => $actor?->id, 'kind' => $kind, 'payload' => $payload,
        'occurred_at' => Carbon::now(),
    ])->save();
};
$p34_ms = static fn (App\Modules\Projects\Models\ProjectMilestone $m): array => ['milestone_id' => $m->id, 'milestone_name' => $m->name];
$p34_activity(40, 'created', $sam, null);
$p34_activity(41, 'milestone_added', $sam, $p34_ms($alpha));
$p34_activity(42, 'milestone_updated', $mia, $p34_ms($beta) + ['fields' => ['name', 'target_date']]);
$p34_activity(43, 'milestone_completed', $sam, $p34_ms($alpha));
$p34_activity(44, 'milestone_reopened', $sam, $p34_ms($alpha));
$p34_activity(45, 'name_changed', $sam, ['from' => 'Platform v0', 'to' => 'Platform']);
$p34_activity(46, 'description_changed', $sam, null);
$p34_activity(47, 'state_changed', $mia, ['from' => 'planned', 'to' => 'started']);
$p34_activity(48, 'priority_changed', $mia, ['from' => 0, 'from_label' => 'No priority', 'to' => 2, 'to_label' => 'High']);
$p34_activity(49, 'lead_set', $sam, ['user_id' => $mia->id, 'user_name' => 'Mia Member']);
$p34_activity(50, 'lead_unset', $sam, null);
$p34_activity(51, 'lead_set', $sam, ['user_id' => $sam->id, 'user_name' => 'Sam Owner']);
$p34_activity(52, 'start_date_changed', $sam, ['from' => null, 'to' => '2026-02-01']);
$p34_activity(53, 'target_date_changed', $sam, ['from' => '2026-03-01', 'to' => '2026-04-01']);
$p34_activity(54, 'member_added', $sam, ['user_id' => $leo->id, 'user_name' => 'Leo Leaver']);
$p34_activity(55, 'member_removed', $sam, ['user_id' => $mia->id, 'user_name' => 'Mia Member']);
$p34_activity(56, 'label_added', $sam, ['label_id' => $p34_labels['bug']->id, 'label_name' => 'bug', 'label_color' => '#ef4444']);
$p34_activity(57, 'label_removed', $mia, ['label_id' => $p34_labels['feature']->id, 'label_name' => 'feature', 'label_color' => '#22c55e']);
$p34_activity(58, 'trashed', $leo, null);
$p34_activity(59, 'restored', $sam, null);
$p34_activity(60, 'mystery', null, ['note' => 'unknown kind']);

/** A request as `$user` (JSON answers; the page requests use the Inertia headers). */
$p34_request = static function (App\Models\User $user, string $method, string $uri, array $params = [], array $files = [], array $headers = []) use ($kernel): HttpResponse {
    app('session.store')->flush();
    $auth = app('auth');
    $auth->shouldUse('web');
    $auth->guard('web')->setUser(App\Models\User::findOrFail($user->id));
    app()->forgetInstance('current.workspace');
    $server = ['HTTP_ACCEPT' => 'application/json', 'HTTP_REFERER' => BASE_URL.'/projects'] + $headers;

    return $kernel->handle(Request::create(BASE_URL.$uri, $method, $params, [], $files, $server));
};
$p34_ok = static function (HttpResponse $response, string $what): void {
    if (! in_array($response->getStatusCode(), [200, 201, 302, 303], true)) {
        throw new RuntimeException("{$what} answered HTTP {$response->getStatusCode()}: ".substr((string) $response->getContent(), 0, 400));
    }
};
// Resources: the real routes (the file needs its media row; each writes its own activity).
$p34_at(61);
$p34_ok($p34_request($sam, 'POST', '/projects/platform-core/resources', ['type' => 'link', 'name' => 'Design doc', 'url' => 'https://example.com/design']), 'POST link');
$p34_at(62);
$p34_ok($p34_request($mia, 'POST', '/projects/platform-core/resources', ['type' => 'file'], [
    'file' => UploadedFile::fake()->create('spec.pdf', 12, 'application/pdf'),
]), 'POST file');
$p34_at(63);
$p34_ok($p34_request($leo, 'POST', '/projects/platform-core/resources', ['type' => 'link', 'name' => 'Old notes', 'url' => 'https://example.com/notes']), 'POST link 2');
$p34_at(64);
$p34_ok($p34_request($sam, 'POST', '/projects/platform-core/resources', ['type' => 'link', 'name' => 'Temp', 'url' => 'https://example.com/temp']), 'POST temp');
$p34_at(65);
app()->instance('current.workspace', $p34_ws);
$p34_temp = App\Modules\Projects\Models\ProjectResource::query()->where('project_id', $platform->id)->where('name', 'Temp')->firstOrFail();
$p34_ok($p34_request($sam, 'DELETE', '/projects/platform-core/resources/'.$p34_temp->id), 'DELETE temp');

// ---- plans ------------------------------------------------------------------------------------
$p34_plan = static function (App\Modules\Projects\Models\Project $project, string $content, ?array $libs, int $version, bool $current) use ($p34_ws): void {
    app()->instance('current.workspace', $p34_ws);
    App\Models\Plan::create([
        'planable_type' => $project->getMorphClass(), 'planable_id' => $project->id, 'format' => 'html',
        'content' => $content, 'libs' => $libs, 'version' => $version, 'is_current' => $current,
    ]);
};
$p34_at(66);
$p34_plan($platform, '<h1>Plan v1</h1>', null, 1, false);
$p34_at(67);
$p34_plan($platform, '<h1>Plan v2</h1><p>Mermaid &amp; charts</p>', ['mermaid'], 2, true);
$p34_at(68);
$p34_plan($bigplan, str_repeat('x', 205 * 1024), ['mermaid'], 1, true);

// ---- the trashed project ----------------------------------------------------------------------
$p34_at(70);
app()->instance('current.workspace', $p34_ws);
$gone->delete();

// ---- requests ---------------------------------------------------------------------------------
Carbon::setTestNow(Carbon::parse('2026-03-10 12:00:00', 'UTC'));

$p34_page = static function (App\Models\User $user, string $uri) use ($p34_request, $inertiaVersion): stdClass {
    $response = $p34_request($user, 'GET', $uri, [], [], [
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
/** The media file names are random (`hashName()`) and plan ids are auto-increment: scrub both. */
$p34_scrub = static function (mixed $value) use (&$p34_scrub): mixed {
    if (is_array($value)) {
        return array_map($p34_scrub, $value);
    }
    if ($value instanceof stdClass) {
        foreach (get_object_vars($value) as $k => $v) {
            $value->{$k} = $p34_scrub($v);
        }

        return $value;
    }
    if (is_string($value)) {
        $value = preg_replace('#/storage/(\d+)/[^/]+$#', '/storage/$1/<file>', $value);

        return preg_replace('#/plans/\d+/raw$#', '/plans/<plan>/raw', $value);
    }

    return $value;
};
$p34_dump = static function (string $file, App\Models\User $user, string $uri) use ($p34_page, $p34_scrub, $outDir): void {
    write_fixture($outDir, $file, normalize_document($p34_scrub($p34_page($user, $uri)), 'root'));
};

$p34_dump('inertia-projects-index.json', $sam, '/projects');
$p34_dump('inertia-projects-index-team-target.json', $sam, '/projects?team=prj&sort=target');
$p34_dump('inertia-projects-index-status-issues.json', $sam, '/projects?status=Started&group=lead&sort=issues');
$p34_dump('inertia-projects-index-unknown.json', $sam, '/projects?team=nope&sort=bogus&group=bogus&lead=abc&status=bogus');

$p34_dump('inertia-projects-show.json', $sam, '/projects/platform-core');
$p34_dump('inertia-projects-show-minimal.json', $sam, '/projects/minimal');
$p34_dump('inertia-projects-show-big-plan.json', $sam, '/projects/bigplan?tab=issues');

foreach ([
    'inertia-project-milestone.json' => $beta,
    'inertia-project-milestone-overdue.json' => $pilot,
    'inertia-project-milestone-done.json' => $launch,
    'inertia-project-milestone-completed.json' => $alpha,
    'inertia-project-milestone-unscheduled.json' => $someday,
] as $file => $milestone) {
    $p34_dump($file, $sam, '/projects/platform-core/milestones/'.$milestone->id);
}

$p34_cases = [];
foreach ([
    'full' => '/projects/platform-core/preview',
    'no_issues' => '/projects/website/preview',
    'minimal' => '/projects/minimal/preview',
    'short_description' => '/projects/ideas/preview',
    'trashed' => '/projects/gone/preview',
    'unknown' => '/projects/nope/preview',
    'upper_case_slug' => '/projects/PLATFORM-CORE/preview',
    'slug_of_another_workspace' => '/projects/platform/preview',
] as $name => $uri) {
    $response = $p34_request($sam, 'GET', $uri);
    $p34_cases[] = ['name' => $name, 'uri' => $uri, 'status' => $response->getStatusCode(), 'body' => normalize_document(json_decode((string) $response->getContent()), 'root')];
}

// ---- the leaver: a member who left shows nowhere in the port (D46); PHP still shows the user ---
app()->instance('current.workspace', $p34_ws);
App\Modules\Workspaces\Models\WorkspaceMember::query()->where('workspace_id', $p34_ws->id)->where('user_id', $leo->id)->delete();
$p34_dump('inertia-projects-index-left.json', $sam, '/projects');
$p34_dump('inertia-projects-show-left-lead.json', $sam, '/projects/legacy?tab=bogus');
$response = $p34_request($sam, 'GET', '/projects/legacy/preview');
$p34_cases[] = ['name' => 'left_lead', 'uri' => '/projects/legacy/preview', 'status' => $response->getStatusCode(), 'body' => normalize_document(json_decode((string) $response->getContent()), 'root')];
write_fixture($outDir, 'projects-preview.json', $p34_cases);

$p34_errors = [];
foreach ([
    'show_unknown' => '/projects/nope',
    'show_trashed' => '/projects/gone',
    'show_other_workspace' => '/projects/platform',
    'milestone_unknown_project' => '/projects/nope/milestones/'.$beta->id,
    'milestone_trashed_project' => '/projects/gone/milestones/'.$beta->id,
    'milestone_unknown' => '/projects/platform-core/milestones/999999',
    'milestone_trashed' => '/projects/platform-core/milestones/'.$dropped->id,
    'milestone_of_another_project' => '/projects/legacy/milestones/'.$beta->id,
    'milestone_not_numeric' => '/projects/platform-core/milestones/abc',
] as $name => $uri) {
    $response = $p34_request($sam, 'GET', $uri);
    $p34_errors[] = ['name' => $name, 'uri' => preg_replace('#/milestones/\d+$#', '/milestones/<id>', $uri), 'status' => $response->getStatusCode(), 'body' => normalize_document(json_decode((string) $response->getContent()), 'root')];
}
write_fixture($outDir, 'projects-read-errors.json', $p34_errors);

// The file the section uploaded, from the redirected storage (as section p2-4 does).
foreach (DB::table('media')->where('model_type', App\Modules\Projects\Models\ProjectResource::class)->pluck('id') as $p34_mediaId) {
    $p34_dir = storage_path('app/public').DIRECTORY_SEPARATOR.$p34_mediaId;
    foreach (glob($p34_dir.DIRECTORY_SEPARATOR.'*') ?: [] as $p34_stored) {
        @unlink($p34_stored);
    }
    @rmdir($p34_dir);
}

DB::rollBack();
app()->forgetInstance('current.workspace');
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow('2026-01-15 12:00:00');
