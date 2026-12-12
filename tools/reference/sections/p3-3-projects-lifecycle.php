<?php

declare(strict_types=1);

/*
 * Phase 3, Task 3.3: the destructive and membership writes of a project (DELETE /projects/{slug},
 * POST /projects/{slug}/restore, DELETE /projects/{slug}/force, POST|DELETE /projects/{slug}/members,
 * POST|DELETE /projects/{slug}/labels), as PHP answers them, with every row each case left behind:
 * the project, the issues named after it (in any workspace), its milestones, activities, members,
 * labels, teams, resources, and the plans, media rows and initiative links that hang from it.
 * Output: projects-lifecycle.json.
 *
 * Included by dump-contract.php (see sections/README.md). Ids never reach the fixture: a request
 * names what it points at as `@user.<who>` or `@label.<name>`, and a snapshot reads the rows of a
 * project by the id it had when the world was built (so it still finds the orphans of a deleted one).
 */

use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;

// MySQL does not roll AUTO_INCREMENT back, and later sections' fixtures carry raw ids (a media id
// in a storage URL, a milestone id in a page URL): the counters are put back as they were after the
// rollback, so this section shifts no id another section records.
DB::statement('SET SESSION information_schema_stats_expiry = 0');
$p33_counters = collect(DB::select('SELECT TABLE_NAME AS name, AUTO_INCREMENT AS next FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() AND AUTO_INCREMENT IS NOT NULL'))
    ->mapWithKeys(fn ($row): array => [$row->name => (int) $row->next])->all();

DB::beginTransaction();
$p33_start = Carbon::parse('2026-03-01 10:00:00', 'UTC');
Carbon::setTestNow($p33_start);

// --- The world. ---
$p33_a = $seedWorkspace('Wes Ada', 'p33-ada@example.test', 'Alpha Lab', 'p33-alpha-lab', 'Engineering', 'ENG', 'backend', 'Platform', 'p33-platform', [
    'Set up CI pipeline', 'Write onboarding guide', 'Fix login redirect',
]);
$p33_b = $seedWorkspace('Wes Ben', 'p33-ben@example.test', 'Beta Works', 'p33-beta-works', 'Operations', 'OPS', 'infra', 'Rollout', 'p33-rollout', [
    'Provision staging cluster', 'Document runbooks', 'Rotate API credentials',
]);
app()->forgetInstance('current.workspace');
Carbon::setTestNow(Carbon::parse('2026-03-01 09:00:00', 'UTC'));

$p33_users = ['ada' => $p33_a['user'], 'ben' => $p33_b['user']];
foreach ([['cleo', 'member'], ['dan', 'admin'], ['gus', 'guest'], ['eve', null]] as [$p33_who, $p33_role]) {
    $p33_user = new App\Models\User(['name' => ucfirst($p33_who).' Example', 'email' => "p33-{$p33_who}@example.test", 'password' => 'password']);
    $p33_user->forceFill(['email_verified_at' => Carbon::now()])->save();
    $p33_users[$p33_who] = $p33_user;
    if ($p33_role !== null) {
        App\Modules\Workspaces\Models\WorkspaceMember::create([
            'workspace_id' => $p33_a['workspace']->id,
            'user_id' => $p33_user->id,
            'role' => $p33_role,
            'joined_at' => Carbon::now(),
        ]);
    }
}

app()->instance('current.workspace', $p33_a['workspace']);
$p33_des = app(App\Modules\Teams\Support\TeamProvisioner::class)->create($p33_a['workspace'], 'Design', 'DES');
app()->forgetInstance('current.workspace');
App\Modules\Teams\Models\Label::create(['team_id' => $p33_des->id, 'name' => 'pixel', 'color' => '#f97316']);

$p33_ids = [];
$p33_resources = [];
$p33_project = static function (array $world, string $slug, ?string $trashedAt = null) use (&$p33_ids): App\Modules\Projects\Models\Project {
    $project = App\Modules\Projects\Models\Project::query()->withoutGlobalScopes()->create([
        'workspace_id' => $world['workspace']->id, 'name' => ucfirst($slug), 'slug' => $slug,
        'creator_user_id' => $world['user']->id, 'color' => '#a855f7', 'icon' => 'phone',
    ]);
    $project->teams()->attach($world['team']->id);
    if ($trashedAt !== null) {
        DB::table('projects')->where('id', $project->id)->update(['deleted_at' => $trashedAt]);
    }
    $p33_ids[$slug] = $project->id;

    return $project;
};
$p33_milestone = static function (App\Modules\Projects\Models\Project $project, string $name, ?string $trashedAt = null): int {
    $id = DB::table('project_milestones')->insertGetId([
        'project_id' => $project->id, 'name' => $name, 'sort_order' => 0,
        'created_at' => Carbon::now(), 'updated_at' => Carbon::now(),
    ]);
    if ($trashedAt !== null) {
        DB::table('project_milestones')->where('id', $id)->update(['deleted_at' => $trashedAt]);
    }

    return $id;
};
$p33_number = 100;
$p33_issue = static function (array $world, string $title, ?int $projectId, ?int $milestoneId = null, ?string $trashedAt = null, bool $archived = false) use (&$p33_number): void {
    $state = App\Modules\Teams\Models\WorkflowState::query()->where('team_id', $world['team']->id)->where('name', 'Todo')->value('id');
    $id = DB::table('issues')->insertGetId([
        'workspace_id' => $world['workspace']->id, 'team_id' => $world['team']->id, 'number' => ++$p33_number,
        'title' => $title, 'workflow_state_id' => $state, 'priority' => 0, 'creator_user_id' => $world['user']->id,
        'project_id' => $projectId, 'project_milestone_id' => $milestoneId,
        'created_at' => Carbon::now(), 'updated_at' => Carbon::now(),
    ]);
    DB::table('issues')->where('id', $id)->update([
        'deleted_at' => $trashedAt,
        'archived_at' => $archived ? '2026-02-20 10:00:00' : null,
    ]);
};

// mobile: the trash and restore round trip, with rows trashed before it, and an issue of B that
// carries its id (decision D24: PHP's destroy and restore reach it).
$p33_mobile = $p33_project($p33_a, 'mobile');
$p33_mLive = $p33_milestone($p33_mobile, 'Live milestone');
$p33_milestone($p33_mobile, 'Earlier milestone', '2026-03-01 08:00:00');
$p33_issue($p33_a, 'mobile: live', $p33_mobile->id, $p33_mLive);
$p33_issue($p33_a, 'mobile: archived', $p33_mobile->id, null, null, true);
$p33_issue($p33_a, 'mobile: trashed earlier', $p33_mobile->id, null, '2026-03-01 08:00:00');
$p33_issue($p33_b, 'mobile: B corrupt', $p33_mobile->id);

// windowed: trashed at W = 08:30:00, with rows trashed at the edges of PHP's ±1 s window.
$p33_w = '2026-03-01 08:30:00';
$p33_windowed = $p33_project($p33_a, 'windowed', $p33_w);
$p33_milestone($p33_windowed, 'Same instant', $p33_w);
$p33_milestone($p33_windowed, 'An hour before', '2026-03-01 07:30:00');
foreach ([
    'windowed: same instant' => $p33_w, 'windowed: one second after' => '2026-03-01 08:30:01',
    'windowed: two seconds after' => '2026-03-01 08:30:02', 'windowed: three seconds after' => '2026-03-01 08:30:03',
    'windowed: one second before' => '2026-03-01 08:29:59', 'windowed: two seconds before' => '2026-03-01 08:29:58',
    'windowed: minutes before' => '2026-03-01 08:20:00',
] as $p33_title => $p33_at) {
    $p33_issue($p33_a, $p33_title, $p33_windowed->id, null, $p33_at);
}
$p33_issue($p33_a, 'windowed: archived', $p33_windowed->id, null, $p33_w, true);
$p33_issue($p33_b, 'windowed: B corrupt', $p33_windowed->id, null, $p33_w);

// doomed: trashed, with everything a force delete reaches.
$p33_dw = '2026-03-01 08:45:00';
$p33_doomed = $p33_project($p33_a, 'doomed', $p33_dw);
$p33_dm = $p33_milestone($p33_doomed, 'Doomed milestone', $p33_dw);
$p33_issue($p33_a, 'doomed: with milestone', $p33_doomed->id, $p33_dm, $p33_dw);
$p33_issue($p33_a, 'doomed: trashed earlier', $p33_doomed->id, null, '2026-03-01 08:00:00');
DB::table('project_members')->insert(['project_id' => $p33_doomed->id, 'user_id' => $p33_users['cleo']->id, 'role' => 'lead', 'created_at' => Carbon::now(), 'updated_at' => Carbon::now()]);
DB::table('project_labels')->insert(['project_id' => $p33_doomed->id, 'label_id' => DB::table('labels')->where('team_id', $p33_a['team']->id)->where('name', 'backend')->value('id')]);
DB::table('project_activities')->insert(['project_id' => $p33_doomed->id, 'actor_user_id' => $p33_users['ada']->id, 'kind' => 'created', 'payload' => null, 'occurred_at' => Carbon::now(), 'created_at' => Carbon::now(), 'updated_at' => Carbon::now()]);
foreach ([['file', 'spec.pdf', null], ['link', 'Docs', 'https://example.com/docs']] as [$p33_type, $p33_name, $p33_url]) {
    $p33_resourceId = DB::table('project_resources')->insertGetId([
        'project_id' => $p33_doomed->id, 'type' => $p33_type, 'name' => $p33_name, 'url' => $p33_url,
        'created_by_user_id' => $p33_users['ada']->id, 'created_at' => Carbon::now(), 'updated_at' => Carbon::now(),
    ]);
    $p33_resources['doomed'][] = $p33_resourceId;
    if ($p33_type === 'file') {
        DB::table('media')->insert([
            'model_type' => App\Modules\Projects\Models\ProjectResource::class, 'model_id' => $p33_resourceId,
            'uuid' => '00000000-0000-4000-8000-000000000333', 'collection_name' => 'attachment', 'name' => 'spec',
            'file_name' => 'spec.pdf', 'mime_type' => 'application/pdf', 'disk' => 'public', 'size' => 9,
            'manipulations' => '[]', 'custom_properties' => '[]', 'generated_conversions' => '[]', 'responsive_images' => '[]',
            'order_column' => 1, 'created_at' => Carbon::now(), 'updated_at' => Carbon::now(),
        ]);
    }
}
App\Models\Plan::create(['planable_type' => App\Modules\Projects\Models\Project::class, 'planable_id' => $p33_doomed->id, 'format' => 'md', 'content' => '# Plan', 'version' => 1, 'is_current' => true]);
$p33_initiative = DB::table('initiatives')->insertGetId([
    'workspace_id' => $p33_a['workspace']->id, 'name' => 'Roadmap', 'slug' => 'roadmap', 'color' => '#6366f1', 'state' => 'planned',
    'sort_order' => 0, 'created_at' => Carbon::now(), 'updated_at' => Carbon::now(),
]);
DB::table('initiative_projects')->insert(['initiative_id' => $p33_initiative, 'project_id' => $p33_doomed->id, 'sort_order' => 0, 'created_at' => Carbon::now(), 'updated_at' => Carbon::now()]);

// standing: live, for the force delete PHP allows on a live project (decision D26).
$p33_standing = $p33_project($p33_a, 'standing');
$p33_issue($p33_a, 'standing: live', $p33_standing->id);
App\Models\Plan::create(['planable_type' => App\Modules\Projects\Models\Project::class, 'planable_id' => $p33_standing->id, 'format' => 'md', 'content' => '# Standing', 'version' => 1, 'is_current' => true]);

$p33_project($p33_a, 'crew');
$p33_project($p33_a, 'guestable');
$p33_project($p33_a, 'inert');
$p33_project($p33_a, 'shelved', '2026-03-01 07:00:00');
$p33_project($p33_b, 'p33-gone', '2026-03-01 07:00:00');
$p33_ids['p33-rollout'] = DB::table('projects')->where('slug', 'p33-rollout')->value('id');

// --- Names to ids. ---
$p33_teams = [$p33_a['team']->id, $p33_b['team']->id, $p33_des->id];
$p33_resolve = static function (mixed $value) use ($p33_users, $p33_teams): mixed {
    if (! is_string($value) || ! str_starts_with($value, '@')) {
        return $value;
    }
    [$kind, $name] = explode('.', substr($value, 1), 2);

    return match ($kind) {
        'user' => $p33_users[$name]->id,
        'user-text' => (string) $p33_users[$name]->id,
        'label' => DB::table('labels')->whereIn('team_id', $p33_teams)->where('name', $name)->value('id'),
    };
};

// --- Reading back. ---
$p33_iso = static fn ($date): ?string => $date === null ? null : Carbon::parse($date, 'UTC')->utc()->format('Y-m-d\TH:i:s\Z');
$p33_blind = static function (mixed $value) use (&$p33_blind): mixed {
    if (! is_array($value)) {
        return $value;
    }
    $out = [];
    foreach ($value as $key => $item) {
        // PHP copies `user_id` into the payload as sent: a number, or a text when the body had one.
        $isId = is_string($key) && ($key === 'id' || str_ends_with($key, '_id'));
        $out[$key] = $isId && (is_int($item) || (is_string($item) && ctype_digit($item))) ? '<id>' : $p33_blind($item);
    }

    return $out;
};
$p33_email = static fn (?int $id): ?string => $id === null ? null : DB::table('users')->where('id', $id)->value('email');
$p33_snap = static function (string $slug) use (&$p33_ids, &$p33_resources, $p33_iso, $p33_blind, $p33_email): array {
    $id = $p33_ids[$slug];
    $row = DB::table('projects')->where('id', $id)->first();

    return [
        'slug' => $slug,
        'project' => $row === null ? null : ['deleted_at' => $p33_iso($row->deleted_at), 'updated_at' => $p33_iso($row->updated_at)],
        'issues' => DB::table('issues')->where('title', 'like', $slug.':%')->orderBy('title')->get()
            ->map(fn ($i): array => [
                'title' => $i->title,
                'project' => $i->project_id === null ? null : DB::table('projects')->where('id', $i->project_id)->value('slug'),
                'milestone' => $i->project_milestone_id === null ? null : DB::table('project_milestones')->where('id', $i->project_milestone_id)->value('name'),
                'archived' => $i->archived_at !== null,
                'deleted_at' => $p33_iso($i->deleted_at),
                'updated_at' => $p33_iso($i->updated_at),
            ])->all(),
        'milestones' => DB::table('project_milestones')->where('project_id', $id)->orderBy('id')->get()
            ->map(fn ($m): array => ['name' => $m->name, 'deleted_at' => $p33_iso($m->deleted_at), 'updated_at' => $p33_iso($m->updated_at)])->all(),
        'activities' => DB::table('project_activities')->where('project_id', $id)->orderBy('id')->get()
            ->map(fn ($a): array => [
                'kind' => $a->kind,
                'payload' => $a->payload === null ? null : $p33_blind(json_decode($a->payload, true)),
                'actor' => $p33_email($a->actor_user_id),
                'occurred_at' => $p33_iso($a->occurred_at),
            ])->all(),
        'members' => DB::table('project_members')->join('users', 'users.id', '=', 'project_members.user_id')
            ->where('project_members.project_id', $id)->orderBy('users.email')->get(['users.email', 'project_members.role'])
            ->map(fn ($m): array => [$m->email, $m->role])->all(),
        'labels' => DB::table('project_labels')->join('labels', 'labels.id', '=', 'project_labels.label_id')
            ->where('project_labels.project_id', $id)->orderBy('labels.name')->pluck('labels.name')->all(),
        // PHP's `syncWithoutDetaching()` leaves the link's timestamps NULL (the port stamps them, as for teams).
        'label_link_times' => DB::table('project_labels')->where('project_id', $id)->orderBy('label_id')->get()
            ->map(fn ($link): array => [$link->created_at, $link->updated_at])->all(),
        'teams' => DB::table('project_teams')->join('teams', 'teams.id', '=', 'project_teams.team_id')
            ->where('project_teams.project_id', $id)->orderBy('teams.key')->pluck('teams.key')->all(),
        'resources' => DB::table('project_resources')->where('project_id', $id)->orderBy('name')->pluck('name')->all(),
        'plans' => DB::table('plans')->where('planable_type', App\Modules\Projects\Models\Project::class)->where('planable_id', $id)->count(),
        'media' => DB::table('media')->where('model_type', App\Modules\Projects\Models\ProjectResource::class)->whereIn('model_id', $p33_resources[$slug] ?? [])->count(),
        'initiative_links' => DB::table('initiative_projects')->where('project_id', $id)->count(),
    ];
};

// --- The cases. ---
$p33_cases = [];
$p33_minute = 0;
$p33_send = static function (string $name, string $who, string $method, string $uri, ?array $body, array $snap, bool $inertia = false) use (&$p33_cases, &$p33_minute, $p33_start, $p33_users, $p33_resolve, $p33_snap, $kernel, $flashErrors): void {
    Carbon::setTestNow($p33_start->copy()->addMinutes(++$p33_minute));
    app('session.store')->flush();
    $auth = app('auth');
    $auth->shouldUse('web');
    $auth->guard('web')->setUser(App\Models\User::findOrFail($p33_users[$who]->id));

    $server = ['HTTP_REFERER' => BASE_URL.'/projects/crew'];
    $server += $inertia ? ['HTTP_X_INERTIA' => 'true', 'HTTP_ACCEPT' => 'text/html, application/xhtml+xml'] : ['HTTP_ACCEPT' => 'application/json'];
    $payload = null;
    if ($body !== null) {
        $server['CONTENT_TYPE'] = 'application/json';
        $payload = json_encode(array_map($p33_resolve, $body), JSON_THROW_ON_ERROR);
    }
    $realUri = preg_replace_callback('~/(members|labels)/(@[^/?]+)~', static fn (array $m): string => "/{$m[1]}/".$p33_resolve($m[2]), $uri);
    $response = http($kernel, $method, $realUri, $server, $payload);

    $entry = ['name' => $name, 'as' => $who, 'at' => Carbon::now()->utc()->format('Y-m-d\TH:i:s\Z'), 'method' => $method, 'uri' => $uri,
        'inertia' => $inertia, 'body' => $body, 'status' => $response->getStatusCode()];
    if ($response->isRedirection()) {
        $entry['location'] = (string) $response->headers->get('Location');
        $flashed = app('session.store')->get('errors');
        if ($flashed !== null) {
            $entry['errors'] = $flashErrors($flashed);
        }
    } else {
        $json = json_decode((string) $response->getContent(), true);
        $entry['response'] = $json === null ? '' : array_intersect_key($json, ['message' => 1, 'errors' => 1]);
    }
    $entry['snapshots'] = array_map($p33_snap, $snap);
    $p33_cases[] = $entry;
};

// Trash and restore.
$p33_send('destroy_trashes_live_and_archived_issues_and_live_milestones_with_one_instant', 'ada', 'DELETE', '/projects/mobile', null, ['mobile']);
$p33_send('destroy_a_trashed_project_is_not_found', 'ada', 'DELETE', '/projects/mobile', null, ['mobile']);
$p33_send('restore_brings_back_what_destroy_trashed', 'ada', 'POST', '/projects/mobile/restore', null, ['mobile']);
$p33_send('restore_a_live_project_redirects_to_it', 'ada', 'POST', '/projects/mobile/restore', null, ['mobile']);
$p33_send('restore_takes_the_rows_of_the_one_second_window', 'cleo', 'POST', '/projects/windowed/restore', null, ['windowed']);
$p33_send('restore_unknown_project', 'ada', 'POST', '/projects/nope/restore', null, []);
$p33_send('restore_project_of_another_workspace', 'ada', 'POST', '/projects/p33-gone/restore', null, ['p33-gone']);
$p33_send('destroy_unknown_project', 'ada', 'DELETE', '/projects/nope', null, []);
$p33_send('destroy_project_of_another_workspace', 'ada', 'DELETE', '/projects/p33-rollout', null, ['p33-rollout']);
$p33_send('destroy_as_guest', 'gus', 'DELETE', '/projects/guestable', null, ['guestable']);
$p33_send('restore_as_guest', 'gus', 'POST', '/projects/guestable/restore', null, ['guestable']);

// Force delete.
$p33_send('force_deletes_a_trashed_project_and_cascades', 'dan', 'DELETE', '/projects/doomed/force', null, ['doomed']);
$p33_send('force_again_is_not_found', 'ada', 'DELETE', '/projects/doomed/force', null, ['doomed']);
$p33_send('force_a_live_project_php_deletes_it', 'ada', 'DELETE', '/projects/standing/force', null, ['standing']);
$p33_send('force_unknown_project', 'ada', 'DELETE', '/projects/nope/force', null, []);
$p33_send('force_project_of_another_workspace', 'ada', 'DELETE', '/projects/p33-gone/force', null, ['p33-gone']);

// Members.
$p33_member = static fn (string $name, array $body, string $who = 'ada', string $slug = 'crew') => $p33_send($name, $who, 'POST', "/projects/{$slug}/members", $body, $slug === 'crew' ? ['crew'] : []);
$p33_member('member_add_new_is_a_contributor', ['user_id' => '@user.cleo']);
$p33_member('member_add_existing_with_another_role_changes_nothing', ['user_id' => '@user.cleo', 'role' => 'lead']);
$p33_member('member_add_lead', ['user_id' => '@user.dan', 'role' => 'lead']);
$p33_member('member_add_by_a_guest_of_himself', ['user_id' => '@user.gus'], 'gus');
$p33_member('member_add_user_id_as_text', ['user_id' => '@user-text.ada']);
$p33_member('member_add_existing_user_not_a_member', ['user_id' => '@user.eve']);
$p33_member('member_add_user_of_another_workspace', ['user_id' => '@user.ben']);
$p33_member('member_add_unknown_user', ['user_id' => 999999]);
$p33_member('member_add_missing_user', []);
$p33_member('member_add_user_not_an_integer', ['user_id' => 'cleo']);
$p33_member('member_add_bad_role', ['user_id' => '@user.eve', 'role' => 'owner']);
$p33_member('member_add_null_role', ['user_id' => '@user.eve', 'role' => null]);
$p33_member('member_add_to_a_trashed_project', ['user_id' => '@user.cleo'], 'ada', 'shelved');
$p33_member('member_add_to_a_project_of_another_workspace', ['user_id' => '@user.cleo'], 'ada', 'p33-rollout');
$p33_send('member_add_inertia_not_a_member', 'ada', 'POST', '/projects/crew/members', ['user_id' => '@user.ben'], ['crew'], true);
$p33_send('member_add_inertia_invalid_goes_back', 'ada', 'POST', '/projects/crew/members', ['role' => 'owner'], ['crew'], true);
$p33_send('member_remove_present', 'ada', 'DELETE', '/projects/crew/members/@user.cleo', null, ['crew']);
$p33_send('member_remove_absent', 'ada', 'DELETE', '/projects/crew/members/@user.cleo', null, ['crew']);
$p33_send('member_remove_never_a_member', 'ada', 'DELETE', '/projects/crew/members/@user.eve', null, ['crew']);
$p33_send('member_remove_by_a_guest', 'gus', 'DELETE', '/projects/crew/members/@user.dan', null, ['crew']);
$p33_send('member_remove_not_a_number', 'ada', 'DELETE', '/projects/crew/members/abc', null, []);
$p33_send('member_remove_from_a_project_of_another_workspace', 'ada', 'DELETE', '/projects/p33-rollout/members/@user.ben', null, ['p33-rollout']);

// Labels (crew is on ENG; `pixel` is DES's, `infra` is B's).
$p33_label = static fn (string $name, array $body, string $who = 'ada', string $slug = 'crew') => $p33_send($name, $who, 'POST', "/projects/{$slug}/labels", $body, $slug === 'crew' ? ['crew'] : []);
$p33_label('label_attach_team_label', ['label_id' => '@label.backend']);
$p33_label('label_attach_again_records_nothing', ['label_id' => '@label.backend']);
$p33_label('label_attach_label_of_a_team_not_on_the_project', ['label_id' => '@label.pixel']);
$p33_label('label_attach_label_of_another_workspace_is_a_403_in_php', ['label_id' => '@label.infra']);
$p33_label('label_attach_unknown_label', ['label_id' => 999999]);
$p33_label('label_attach_missing_label', []);
$p33_label('label_attach_label_not_an_integer', ['label_id' => 'backend']);
$p33_label('label_attach_to_a_trashed_project', ['label_id' => '@label.backend'], 'ada', 'shelved');
$p33_label('label_attach_to_a_project_of_another_workspace', ['label_id' => '@label.infra'], 'ada', 'p33-rollout');
$p33_send('label_attach_inertia_forbidden', 'ada', 'POST', '/projects/crew/labels', ['label_id' => '@label.pixel'], ['crew'], true);
$p33_send('label_attach_inertia_invalid_goes_back', 'ada', 'POST', '/projects/crew/labels', ['label_id' => 999999], ['crew'], true);
$p33_send('label_detach_attached', 'gus', 'DELETE', '/projects/crew/labels/@label.backend', null, ['crew']);
$p33_send('label_detach_again_records_nothing', 'ada', 'DELETE', '/projects/crew/labels/@label.backend', null, ['crew']);
$p33_send('label_detach_never_attached', 'ada', 'DELETE', '/projects/crew/labels/@label.pixel', null, ['crew']);
$p33_send('label_detach_not_a_number', 'ada', 'DELETE', '/projects/crew/labels/abc', null, []);
$p33_send('label_detach_from_a_project_of_another_workspace', 'ada', 'DELETE', '/projects/p33-rollout/labels/@label.infra', null, ['p33-rollout']);

// The page's own requests.
$p33_send('destroy_inertia_goes_to_the_list', 'ada', 'DELETE', '/projects/inert', null, ['inert'], true);
$p33_send('restore_inertia_goes_to_the_project', 'ada', 'POST', '/projects/inert/restore', null, ['inert'], true);
$p33_send('destroy_inertia_again', 'ada', 'DELETE', '/projects/inert', null, ['inert'], true);
$p33_send('force_inertia_goes_to_the_trash', 'ada', 'DELETE', '/projects/inert/force', null, ['inert'], true);

write_fixture($outDir, 'projects-lifecycle.json', $p33_cases);

DB::rollBack();
foreach ($p33_counters as $p33_table => $p33_next) {
    DB::statement("ALTER TABLE `{$p33_table}` AUTO_INCREMENT = {$p33_next}");
}
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow(Carbon::parse('2026-01-15 12:00:00', 'UTC'));
app()->forgetInstance('current.workspace');
