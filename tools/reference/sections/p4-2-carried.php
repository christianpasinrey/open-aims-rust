<?php

declare(strict_types=1);

/*
 * Phase 4, Task 4.2 (decision D78): the web `completed_at` of a project and of an initiative, sent with
 * an offset, a `Z` and no zone, as PHP stores it. PHP's `date` rule accepts the value and Eloquent's
 * datetime cast keeps the wall clock written and drops the offset (`2026-03-01T10:00:00+05:00` is
 * stored as `2026-03-01 10:00:00`), as the MCP `date` rule does (`cycles_create_date_offset_*`).
 * Output: p4-2-carried.json, one entry per request: `{name, method, uri, body, status, stored}`, where
 * `stored` is the raw `completed_at` column after the request.
 *
 * The Rust test (tests/projects_write.rs, `the_web_completed_at_keeps_the_wall_clock_like_php`) sends the
 * same requests to the same rows and compares. Synthetic data only; ids never reach the fixture.
 */

use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;

DB::beginTransaction();
Carbon::setTestNow(Carbon::parse('2026-03-10 09:00:00', 'UTC'));

$p42_user = new App\Models\User(['name' => 'Cara Carried', 'email' => 'cara@carried.test', 'password' => 'password']);
$p42_user->forceFill(['email_verified_at' => Carbon::now()])->save();
$p42_workspace = App\Modules\Workspaces\Models\Workspace::create([
    'name' => 'Carried Lab', 'slug' => 'p42-carried-lab', 'owner_user_id' => $p42_user->id, 'join_policy' => 'request',
]);
App\Modules\Workspaces\Models\WorkspaceMember::create([
    'workspace_id' => $p42_workspace->id, 'user_id' => $p42_user->id, 'role' => 'owner', 'joined_at' => Carbon::now(),
]);
$p42_project = new App\Modules\Projects\Models\Project();
$p42_project->forceFill(['name' => 'Carried', 'slug' => 'carried', 'workspace_id' => $p42_workspace->id, 'creator_user_id' => $p42_user->id])->save();
$p42_initiative = new App\Modules\Initiatives\Models\Initiative();
$p42_initiative->forceFill(['name' => 'Carried', 'slug' => 'carried-initiative', 'workspace_id' => $p42_workspace->id])->save();

$p42_cases = [];
$p42_targets = [
    ['project', '/projects/carried', static fn () => DB::table('projects')->where('id', $p42_project->id)->value('completed_at')],
    ['initiative', '/initiatives/carried-initiative', static fn () => DB::table('initiatives')->where('id', $p42_initiative->id)->value('completed_at')],
];
$p42_values = [
    'offset_east' => '2026-03-01T10:00:00+05:00',
    'offset_west' => '2026-03-01T22:30:00-03:30',
    'zulu' => '2026-03-01T10:00:00Z',
    'no_zone' => '2026-03-01 10:00:00',
    'date_only' => '2026-03-01',
];
foreach ($p42_targets as [$p42_kind, $p42_uri, $p42_read]) {
    foreach ($p42_values as $p42_label => $p42_value) {
        Carbon::setTestNow(Carbon::now()->addMinute());
        app('session.store')->flush();
        $p42_auth = app('auth');
        $p42_auth->shouldUse('web');
        $p42_auth->guard('web')->setUser(App\Models\User::findOrFail($p42_user->id));
        $p42_body = ['completed_at' => $p42_value];
        $p42_response = http($kernel, 'PATCH', $p42_uri, [
            'HTTP_REFERER' => BASE_URL.$p42_uri,
            'HTTP_ACCEPT' => 'application/json',
            'CONTENT_TYPE' => 'application/json',
        ], json_encode($p42_body, JSON_THROW_ON_ERROR));
        $p42_cases[] = [
            'name' => "{$p42_kind}_completed_at_{$p42_label}",
            'method' => 'PATCH',
            'uri' => $p42_uri,
            'body' => $p42_body,
            'status' => $p42_response->getStatusCode(),
            'stored' => $p42_read(),
        ];
    }
}
write_fixture($outDir, 'p4-2-carried.json', $p42_cases);

DB::rollBack();
app()->forgetInstance('current.workspace');
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow('2026-01-15 12:00:00');
