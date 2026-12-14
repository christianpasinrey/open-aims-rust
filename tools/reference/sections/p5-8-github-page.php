<?php

declare(strict_types=1);

/*
 * Phase 5, Task 5.8: the `workspace/Github` page (`GET /workspace/github`) as PHP renders it.
 * Output: `inertia-workspace-github.json` (the owner of a workspace with rows) and
 * `inertia-workspace-github-empty.json` (the owner of a workspace with none).
 *
 * The world (tests/github_settings.rs `world` rebuilds it; keep the two in step): the core's two
 * workspaces with `p58-` emails and slugs, built on the core's clock. Then, at fixed instants:
 *   Alpha Lab  team DOC (repo `acme/docs`); installations `7001` (acme, organization) and `7002`
 *              (ada-example, user, suspended); repos acme/api, acme/web, ada-example/notes; six
 *              branches (one trashed, two never pushed, one shorter than eight characters of sha,
 *              names that need encoding); three pull requests (one never opened); four linked pull
 *              requests (two opened at the same instant, one of a trashed issue, one never opened);
 *              four deliveries (two received at the same instant, one of no installation).
 *   Beta Works one row of each kind, which the page of Alpha Lab must not show.
 * The owner of Beta Works is deleted from the picture for the empty page: a third workspace has no
 * rows at all.
 *
 * Synthetic data only. Rows are inserted with the query builder: no observer runs.
 */

use App\Modules\Teams\Support\TeamProvisioner;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;

DB::beginTransaction();
$p58_savedTick = $tick;
$tick = 0;
Carbon::setTestNow(Carbon::parse('2026-01-15 09:00:00', 'UTC'));

$p58_a = $seedWorkspace('Ada Example', 'p58-ada@example.test', 'Alpha Lab', 'p58-alpha-lab', 'Engineering', 'ENG', 'backend', 'Platform', 'platform', [
    'Set up CI pipeline', 'Write onboarding guide', 'Fix login redirect',
]);
$p58_b = $seedWorkspace('Ben Example', 'p58-ben@example.test', 'Beta Works', 'p58-beta-works', 'Operations', 'OPS', 'infra', 'Rollout', 'rollout', [
    'Provision staging cluster', 'Document runbooks', 'Rotate API credentials',
]);
$tick = $p58_savedTick;

$p58_at = static fn (string $time): Carbon => Carbon::parse("2026-01-15 {$time}", 'UTC');
$p58_wsA = $p58_a['workspace'];
$p58_wsB = $p58_b['workspace'];

Carbon::setTestNow($p58_at('10:00:00'));
app()->instance('current.workspace', $p58_wsA);
$p58_doc = app(TeamProvisioner::class)->create($p58_wsA, 'Docs', 'DOC');
DB::table('teams')->where('id', $p58_doc->id)->update(['github_repo_full_name' => 'acme/docs']);
app()->forgetInstance('current.workspace');

$p58_issue = static fn (array $seed, int $number): int => (int) DB::table('issues')
    ->where('team_id', $seed['team']->id)->where('number', $number)->value('id');
DB::table('issues')->where('id', $p58_issue($p58_a, 2))->update(['deleted_at' => $p58_at('10:01:00')]);

$p58_installation = static function (int $workspace, string $external, string $login, string $type, string $selection, ?string $suspended, string $created) use ($p58_at): int {
    return (int) DB::table('github_installations')->insertGetId([
        'workspace_id' => $workspace, 'installation_id' => $external, 'account_login' => $login, 'account_type' => $type,
        'repository_selection' => $selection, 'suspended_at' => $suspended === null ? null : $p58_at($suspended),
        'created_at' => $p58_at($created), 'updated_at' => $p58_at($created),
    ]);
};
$p58_i1 = $p58_installation($p58_wsA->id, '7001', 'acme', 'Organization', 'all', null, '10:02:00');
$p58_i2 = $p58_installation($p58_wsA->id, '7002', 'ada-example', 'User', 'selected', '10:30:00', '10:03:00');
$p58_iB = $p58_installation($p58_wsB->id, '7999', 'beta-works', 'Organization', 'all', null, '10:04:00');

$p58_repo = static function (int $installation, int $githubId, string $fullName) use ($p58_at): int {
    return (int) DB::table('github_repos')->insertGetId([
        'installation_id' => $installation, 'github_id' => $githubId, 'full_name' => $fullName,
        'created_at' => $p58_at('10:05:00'), 'updated_at' => $p58_at('10:05:00'),
    ]);
};
$p58_api = $p58_repo($p58_i1, 501, 'acme/api');
$p58_web = $p58_repo($p58_i1, 502, 'acme/web');
$p58_notes = $p58_repo($p58_i2, 503, 'ada-example/notes');
$p58_rB = $p58_repo($p58_iB, 599, 'beta-works/ops');

$p58_branch = static function (int $repo, string $name, ?string $sha, ?string $pusher, ?string $pushed, string $updated, ?string $deleted = null) use ($p58_at): void {
    DB::table('github_branches')->insert([
        'repo_id' => $repo, 'name' => $name, 'head_sha' => $sha, 'last_pusher_login' => $pusher,
        'last_pushed_at' => $pushed === null ? null : $p58_at($pushed),
        'deleted_at' => $deleted === null ? null : $p58_at($deleted),
        'created_at' => $p58_at('10:06:00'), 'updated_at' => $p58_at($updated),
    ]);
};
$p58_branch($p58_api, 'main', '0123456789abcdef0123456789abcdef01234567', 'ada', '11:00:00', '11:00:00');
$p58_branch($p58_api, 'feature/ENG-1 fix login', 'abc', 'ada', '11:05:00', '11:05:00');
$p58_branch($p58_web, 'never-pushed', null, null, null, '10:10:00');
$p58_branch($p58_web, 'never-pushed-later', null, null, null, '10:20:00');
$p58_branch($p58_web, 'fix/ñandú+100%', '89abcdef0123', 'cleo', '10:50:00', '10:50:00');
$p58_branch($p58_notes, 'gone', 'ffffffffffff', 'ada', '11:20:00', '11:20:00', '11:25:00');
$p58_branch($p58_rB, 'beta-only', 'eeeeeeeeeeee', 'ben', '11:30:00', '11:30:00');

$p58_pull = static function (int $repo, int $githubId, int $number, array $more) use ($p58_at): void {
    foreach (['opened_at', 'closed_at', 'merged_at'] as $key) {
        if (isset($more[$key])) {
            $more[$key] = $p58_at($more[$key]);
        }
    }
    DB::table('github_pull_requests')->insert($more + [
        'repo_id' => $repo, 'github_id' => $githubId, 'number' => $number,
        'created_at' => $p58_at('10:07:00'), 'updated_at' => $p58_at('10:07:00'),
    ]);
};
$p58_pull($p58_api, 801, 12, [
    'title' => 'ENG-1 fix the login redirect', 'state' => 'open', 'draft' => 1, 'author_login' => 'ada',
    'head_branch_name' => 'feature/ENG-1 fix login', 'base_ref' => 'main', 'html_url' => 'https://github.com/acme/api/pull/12',
    'opened_at' => '11:10:00',
]);
$p58_pull($p58_web, 802, 3, [
    'title' => 'Ship <b>the</b> site', 'state' => 'closed', 'merged' => 1, 'author_login' => 'cleo',
    'head_branch_name' => 'fix/ñandú+100%', 'base_ref' => 'main', 'html_url' => 'https://github.com/acme/web/pull/3',
    'opened_at' => '11:00:00', 'closed_at' => '11:30:00', 'merged_at' => '11:30:00',
]);
$p58_pull($p58_notes, 803, 1, ['title' => 'Never opened']);
$p58_pull($p58_rB, 899, 1, ['title' => 'Beta only', 'opened_at' => '11:40:00']);

$p58_linked = static function (int $installation, int $issue, int $number, string $node, string $state, string $branch, ?string $author, ?string $opened) use ($p58_at): void {
    DB::table('github_linked_pull_requests')->insert([
        'issue_id' => $issue, 'installation_id' => $installation, 'pr_number' => $number, 'pr_node_id' => $node,
        'pr_title' => "Linked {$number}", 'pr_state' => $state, 'pr_url' => "https://github.com/acme/api/pull/{$number}",
        'branch_name' => $branch, 'author_login' => $author, 'opened_at' => $opened === null ? null : $p58_at($opened),
        'created_at' => $p58_at('10:08:00'), 'updated_at' => $p58_at('10:08:00'),
    ]);
};
$p58_linked($p58_i1, $p58_issue($p58_a, 1), 12, 'PR_12', 'open', 'feature/ENG-1 fix login', 'ada', '11:10:00');
$p58_linked($p58_i1, $p58_issue($p58_a, 2), 13, 'PR_13', 'merged', 'eng-2-guide', 'cleo', '11:15:00');
$p58_linked($p58_i2, $p58_issue($p58_a, 3), 1, 'PR_1', 'closed', 'eng-3-redirect', null, null);
$p58_linked($p58_i1, $p58_issue($p58_a, 3), 14, 'PR_14', 'open', 'eng-3-again', 'ada', '11:10:00');
$p58_linked($p58_iB, $p58_issue($p58_b, 1), 1, 'PR_B', 'open', 'ops-1', 'ben', '11:50:00');

$p58_event = static function (?int $installation, string $delivery, string $type, ?string $action, ?string $repo, ?string $sender, int $signed, ?string $processed, ?string $error, string $received) use ($p58_at): void {
    DB::table('github_webhook_events')->insert([
        'delivery_id' => $delivery, 'installation_id' => $installation, 'installation_external_id' => $installation === null ? null : '7001',
        'event_type' => $type, 'action' => $action, 'repository_full_name' => $repo, 'sender_login' => $sender,
        'signature_ok' => $signed, 'payload' => '{}', 'processed_at' => $processed === null ? null : $p58_at($processed),
        'processing_error' => $error, 'received_at' => $p58_at($received),
        'created_at' => $p58_at($received), 'updated_at' => $p58_at($received),
    ]);
};
$p58_event($p58_i1, 'p58-d1', 'push', null, 'acme/api', 'ada', 1, '11:00:05', null, '11:00:00');
$p58_event($p58_i1, 'p58-d2', 'pull_request', 'opened', 'acme/api', 'ada', 1, null, 'boom', '11:10:00');
$p58_event($p58_i2, 'p58-d3', 'installation', 'suspend', null, null, 0, '11:10:01', null, '11:10:00');
$p58_event(null, 'p58-d4', 'ping', null, null, null, 1, '11:12:00', null, '11:12:00');
$p58_event($p58_iB, 'p58-d5', 'push', null, 'beta-works/ops', 'ben', 1, '11:13:00', null, '11:13:00');

// The PHP app's own `.env` must not reach a fixture: the App is pinned to a name and no key.
$p58_config = config('services.github_app');
config(['services.github_app' => ['app_name' => 'aims-fixture', 'install_url' => '', 'app_id' => null] + (array) $p58_config]);

Carbon::setTestNow($p58_at('12:00:00'));
app()->forgetInstance('current.workspace');
app('session.store')->flush();
write_fixture($outDir, 'inertia-workspace-github.json', normalize_document($inertia('/workspace/github', $p58_a['user']), 'root'));

// A workspace with nothing installed: Beta Works once its rows are gone.
app()->forgetInstance('current.workspace');
app('auth')->forgetGuards();
app('cache')->store()->flush();
app('session.store')->flush();
DB::table('github_installations')->where('id', $p58_iB)->delete();
write_fixture($outDir, 'inertia-workspace-github-empty.json', normalize_document($inertia('/workspace/github', $p58_b['user']), 'root'));

config(['services.github_app' => $p58_config]);
app('session.store')->flush();
DB::rollBack();
app()->forgetInstance('current.workspace');
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow('2026-01-15 12:00:00');
