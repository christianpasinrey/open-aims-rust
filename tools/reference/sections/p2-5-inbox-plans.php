<?php

declare(strict_types=1);

/*
 * Phase 2, Task 2.5: the inbox page (GET /inbox, with and without ?preview=) and the raw plan
 * route (GET /plans/{plan}/raw), as PHP answers them.
 *
 * Output:
 *   inertia-inbox.json          the page of user_a (ada) on the section's world: feed, counts, preview
 *   inertia-inbox-preview.json  the same with ?preview=ENG-1
 *   inbox-cases.json            every other case (other users, preview edge cases), each with its status
 *   plans-raw.json              GET /plans/{plan}/raw: status, three headers and body
 *
 * Included by dump-contract.php (see sections/README.md). Ids are normalised like the core's pages
 * (`<id:kind:n>`); a plan's URL names it as `@plan.<name>` so no raw id reaches a fixture.
 *
 * The world (all times UTC, S = 2026-02-10 09:00:00): the usual dataset (ENG-1 assigned to ada,
 * ENG-2 and ENG-3 created by ada, OPS-1..3 of workspace B), plus cleo and dan (members of A) and
 *   S+1..S+45   45 comments by cleo on ENG-3 ("c1".."c45"), so the feed's 40-comment cap bites
 *   T = S+60:
 *   T+1  ENG-4 created by cleo, assigned to ada (8100 characters of description), and at the same second a comment by dan
 *   T+2  ENG-5 assigned to ada and archived (never in the feed; a comment on it still is)
 *   T+3  ENG-6 created by ada, assigned to cleo; ENG-7 created by cleo, assigned to dan, with a comment by dan (not involved)
 *   T+4  html comment by cleo on ENG-1; T+5 a comment by ada herself (never in the feed)
 *   T+6  long comment by dan on ENG-4; T+7 a comment by cleo on ENG-5
 *   T+8..T+12 snippet edge cases; T+13 ENG-6 retitled; T+14 ENG-1 touched
 *   T+20..T+39  ENG-8..ENG-27 created by ada, assigned to cleo (so the merged feed passes 60 entries)
 *   ENG-28 (created by ada) is trashed after it got a plan.
 */

use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;

DB::beginTransaction();
$p25_start = Carbon::parse('2026-02-10 09:00:00', 'UTC');
Carbon::setTestNow($p25_start);

$p25_makeUser = static function (string $name, string $email): App\Models\User {
    $user = new App\Models\User(['name' => $name, 'email' => $email, 'password' => 'password']);
    $user->forceFill(['email_verified_at' => Carbon::now()])->save();

    return $user;
};
$p25_cleo = $p25_makeUser('Cleo Example', 'p25-cleo@example.test');
$p25_dan = $p25_makeUser('Dan Example', 'p25-dan@example.test');
foreach ([$p25_cleo, $p25_dan] as $p25_member) {
    App\Modules\Workspaces\Models\WorkspaceMember::create([
        'workspace_id' => $a['workspace']->id, 'user_id' => $p25_member->id, 'role' => 'member', 'joined_at' => Carbon::now(),
    ]);
}
$p25_ada = $a['user'];
$p25_ben = $b['user'];
$p25_team = $a['team'];
$p25_states = App\Modules\Teams\Models\WorkflowState::query()->withoutGlobalScopes()->where('team_id', $p25_team->id)->get()->keyBy('name');

// The section's own clock: minutes after S.
$p25_at = static fn (int $minutes) => Carbon::setTestNow($p25_start->copy()->addMinutes($minutes));

app()->instance('current.workspace', $a['workspace']);
$p25_issue = static function (int $number, string $title, array $attributes) use ($a, $p25_team, $p25_states): App\Modules\Issues\Models\Issue {
    return App\Modules\Issues\Models\Issue::create($attributes + [
        'workspace_id' => $a['workspace']->id, 'team_id' => $p25_team->id, 'number' => $number, 'title' => $title,
        'workflow_state_id' => $p25_states['Todo']->id, 'priority' => 0,
    ]);
};
$p25_comment = static function (App\Modules\Issues\Models\Issue $issue, App\Models\User $user, string $body): App\Modules\Issues\Models\Comment {
    return App\Modules\Issues\Models\Comment::create(['issue_id' => $issue->id, 'user_id' => $user->id, 'body' => $body]);
};
$p25_issue1 = App\Modules\Issues\Models\Issue::query()->where('team_id', $p25_team->id)->where('number', 1)->firstOrFail();
$p25_issue2 = App\Modules\Issues\Models\Issue::query()->where('team_id', $p25_team->id)->where('number', 2)->firstOrFail();
$p25_issue3 = App\Modules\Issues\Models\Issue::query()->where('team_id', $p25_team->id)->where('number', 3)->firstOrFail();

foreach (range(1, 45) as $p25_n) {
    $p25_at($p25_n);
    $p25_comment($p25_issue3, $p25_cleo, "c{$p25_n}");
}

$p25_at(61);
$p25_issue4 = $p25_issue(4, 'Assigned by Cleo', [
    'creator_user_id' => $p25_cleo->id, 'assignee_user_id' => $p25_ada->id, 'priority' => 2,
    'description' => str_repeat('é', 8100),
]);
$p25_comment($p25_issue4, $p25_dan, 'same second as the issue');
$p25_at(62);
$p25_issue5 = $p25_issue(5, 'Archived and mine', [
    'creator_user_id' => $p25_ada->id, 'assignee_user_id' => $p25_ada->id, 'archived_at' => Carbon::now(),
]);
$p25_at(63);
$p25_issue6 = $p25_issue(6, 'Given to Cleo', ['creator_user_id' => $p25_ada->id, 'assignee_user_id' => $p25_cleo->id]);
$p25_issue7 = $p25_issue(7, 'Cleo to Dan', ['creator_user_id' => $p25_cleo->id, 'assignee_user_id' => $p25_dan->id]);
$p25_comment($p25_issue7, $p25_dan, 'about an issue ada has nothing to do with');
$p25_at(64);
$p25_comment($p25_issue1, $p25_cleo, "<p>Hello   <b>world</b></p>\n there");
$p25_at(65);
$p25_comment($p25_issue1, $p25_ada, 'my own comment');
$p25_at(66);
$p25_comment($p25_issue4, $p25_dan, '<p>'.str_repeat('a', 159).' '.str_repeat('b', 20).'</p>');
$p25_at(67);
$p25_comment($p25_issue5, $p25_cleo, 'on the archived one');
$p25_at(68);
$p25_comment($p25_issue2, $p25_cleo, '<p class="a>b">Tom &amp; Jerry</p>  x < y   and 3 > 2 <!-- hidden --> done');
$p25_at(69);
$p25_comment($p25_issue2, $p25_dan, 'unterminated <b and more');
$p25_at(70);
$p25_comment($p25_issue2, $p25_cleo, 'love <3 you');
$p25_at(71);
$p25_comment($p25_issue2, $p25_dan, '<br>');
$p25_at(72);
$p25_comment($p25_issue2, $p25_cleo, str_repeat('ñ', 200));
$p25_at(73);
$p25_issue6->update(['title' => 'Given to Cleo (retitled)']);
$p25_at(74);
$p25_issue1->update(['priority' => 2]);
foreach (range(8, 27) as $p25_number) {
    $p25_at(60 + $p25_number + 12); // T+20 .. T+39
    $p25_issue($p25_number, "Bulk {$p25_number}", ['creator_user_id' => $p25_ada->id, 'assignee_user_id' => $p25_cleo->id]);
}
$p25_at(130);
$p25_issue28 = $p25_issue(28, 'Trashed', ['creator_user_id' => $p25_ada->id]);
$p25_team->update(['issue_counter' => 28]);

// Rows without a timestamp (imported or corrupt): eve is assigned ENG-29, whose updated_at is NULL, and
// ENG-30; cleo comments on ENG-29 with created_at NULL, dan on ENG-30 normally. PHP leaves the two
// timestampless entries out of the feed (and out of `total`) but still counts them in `assigned`/`comments`.
$p25_eve = $p25_makeUser('Eve Example', 'p25-eve@example.test');
App\Modules\Workspaces\Models\WorkspaceMember::create([
    'workspace_id' => $a['workspace']->id, 'user_id' => $p25_eve->id, 'role' => 'member', 'joined_at' => Carbon::now(),
]);
$p25_at(131);
$p25_issue29 = $p25_issue(29, 'No updated_at', ['creator_user_id' => $p25_eve->id, 'assignee_user_id' => $p25_eve->id]);
$p25_at(132);
$p25_issue30 = $p25_issue(30, 'Has updated_at', ['creator_user_id' => $p25_eve->id, 'assignee_user_id' => $p25_eve->id]);
$p25_at(133);
$p25_comment($p25_issue29, $p25_cleo, 'no created_at');
$p25_at(134);
$p25_comment($p25_issue30, $p25_dan, 'has created_at');
DB::table('issues')->where('id', $p25_issue29->id)->update(['updated_at' => null]);
DB::table('comments')->where('issue_id', $p25_issue29->id)->update(['created_at' => null]);

// Plans.
$p25_plan = static fn (Illuminate\Database\Eloquent\Model $planable, string $format, string $content) => App\Models\Plan::create([
    'planable_type' => $planable->getMorphClass(), 'planable_id' => $planable->id,
    'format' => $format, 'content' => $content, 'version' => 1, 'is_current' => true,
]);
$p25_plans = [
    'html' => $p25_plan($p25_issue1, 'html', '<h1>Plan</h1><script>window.planRan = 1</script> é'),
    'md' => $p25_plan($p25_issue2, 'md', "# Title\n\n<b>raw</b> text"),
    'project' => $p25_plan(App\Modules\Projects\Models\Project::query()->where('workspace_id', $a['workspace']->id)->firstOrFail(), 'html', '<p>project plan</p>'),
    'trashed' => $p25_plan($p25_issue28, 'html', '<p>plan of a trashed issue</p>'),
];
$p25_issue28->delete();
app()->instance('current.workspace', $b['workspace']);
$p25_other = App\Modules\Issues\Models\Issue::query()->where('number', 1)->firstOrFail();
$p25_plans['other'] = $p25_plan($p25_other, 'html', '<p>secret of workspace B</p>');
app()->forgetInstance('current.workspace');

// --- The pages. ---
Carbon::setTestNow(Carbon::parse('2026-02-11 09:00:00', 'UTC'));
$p25_page = static function (string $uri, App\Models\User $user, bool $withFeed = true) use ($inertia): array {
    app('session.store')->flush();
    $page = $inertia($uri, $user);
    $props = (array) $page->props;

    return normalize_document([
        'component' => $page->component,
        'props' => ($withFeed ? ['feed' => $props['feed']] : []) + ['counts' => $props['counts'], 'preview' => $props['preview'] ?? null],
    ], 'root');
};
write_fixture($outDir, 'inertia-inbox.json', $p25_page('/inbox', $p25_ada));
write_fixture($outDir, 'inertia-inbox-preview.json', $p25_page('/inbox?preview=ENG-1', $p25_ada));

$p25_cases = [];
foreach ([
    ['preview_empty', 'ada', '/inbox?preview='],
    ['preview_bad', 'ada', '/inbox?preview=bad'],
    ['preview_other_workspace', 'ada', '/inbox?preview=OPS-1'],
    ['preview_unknown_number', 'ada', '/inbox?preview=ENG-999'],
    ['preview_unknown_team', 'ada', '/inbox?preview=NOPE-1'],
    ['preview_lowercase_key', 'ada', '/inbox?preview=eng-4'],
    ['preview_long_description_is_cut', 'ada', '/inbox?preview=ENG-4'],
    ['preview_more_than_20_comments', 'ada', '/inbox?preview=ENG-3'],
    ['preview_archived_issue', 'ada', '/inbox?preview=ENG-5'],
    ['preview_trashed_issue', 'ada', '/inbox?preview=ENG-28'],
    ['preview_with_surrounding_spaces', 'ada', '/inbox?preview=%20ENG-1%20'],
    ['preview_trailing_newline', 'ada', '/inbox?preview=ENG-1%0A'],
    ['preview_as_array', 'ada', '/inbox?preview[]=ENG-1'],
    ['preview_leading_zero', 'ada', '/inbox?preview=ENG-04'],
    ['preview_two_dashes', 'ada', '/inbox?preview=ENG-4-1'],
    ['inbox_of_cleo', 'cleo', '/inbox'],
    ['inbox_of_dan_with_a_preview_of_a_foreign_issue', 'dan', '/inbox?preview=OPS-2'],
    ['inbox_of_eve_rows_without_a_timestamp_are_left_out', 'eve', '/inbox'],
    ['inbox_of_ben', 'ben', '/inbox'],
    ['inbox_of_ben_previews_a_key_of_workspace_a', 'ben', '/inbox?preview=ENG-1'],
] as [$p25_name, $p25_who, $p25_uri]) {
    $p25_user = ['ada' => $p25_ada, 'cleo' => $p25_cleo, 'dan' => $p25_dan, 'eve' => $p25_eve, 'ben' => $p25_ben][$p25_who];
    fwrite(STDERR, "  case {$p25_name}\n");
    $p25_cases[] = ['name' => $p25_name, 'as' => $p25_who, 'uri' => $p25_uri, 'page' => $p25_page($p25_uri, $p25_user, in_array($p25_who, ['cleo', 'eve', 'ben'], true) && ! str_contains($p25_uri, 'preview'))];
}
write_fixture($outDir, 'inbox-cases.json', $p25_cases);

// --- The raw plans. ---
$p25_raw = [];
foreach ([
    ['html_plan_of_an_issue', 'ada', '@plan.html'],
    ['md_plan_of_an_issue', 'ada', '@plan.md'],
    ['html_plan_of_a_project', 'ada', '@plan.project'],
    ['plan_of_a_trashed_issue', 'ada', '@plan.trashed'],
    ['plan_of_another_workspace', 'ada', '@plan.other'],
    ['plan_of_this_workspace_as_a_member_of_another', 'ben', '@plan.html'],
    ['unknown_id', 'ada', '999999999'],
    ['not_numeric', 'ada', 'abc'],
    ['zero', 'ada', '0'],
    ['member_reads_a_plan_of_the_workspace', 'cleo', '@plan.md'],
] as [$p25_name, $p25_who, $p25_ref]) {
    $p25_user = ['ada' => $p25_ada, 'cleo' => $p25_cleo, 'ben' => $p25_ben][$p25_who];
    $p25_id = str_starts_with($p25_ref, '@plan.') ? (string) $p25_plans[substr($p25_ref, 6)]->id : $p25_ref;
    app('session.store')->flush();
    $auth = app('auth');
    $auth->shouldUse('web');
    $auth->guard('web')->setUser(App\Models\User::findOrFail($p25_user->id));
    $p25_response = http($kernel, 'GET', "/plans/{$p25_id}/raw", ['HTTP_ACCEPT' => 'text/html,application/xhtml+xml']);
    $p25_entry = ['name' => $p25_name, 'as' => $p25_who, 'uri' => '/plans/'.$p25_ref.'/raw', 'status' => $p25_response->getStatusCode()];
    if ($p25_response->getStatusCode() === 200) {
        $p25_entry['headers'] = [
            'content-type' => $p25_response->headers->get('Content-Type'),
            'x-content-type-options' => $p25_response->headers->get('X-Content-Type-Options'),
            'cache-control' => $p25_response->headers->get('Cache-Control'),
        ];
        $p25_entry['body'] = (string) $p25_response->getContent();
    }
    $p25_raw[] = $p25_entry;
}
write_fixture($outDir, 'plans-raw.json', $p25_raw);

DB::rollBack();
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow(Carbon::parse('2026-01-15 12:00:00', 'UTC'));
app()->forgetInstance('current.workspace');
