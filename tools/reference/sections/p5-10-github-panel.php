<?php

declare(strict_types=1);

/*
 * Phase 5, Task 5.10: the GitHub props of the issue and project pages, as PHP builds them.
 * Output: `github-panel.json`, `{issue: {legacy_linked_pull_requests, linked_branches,
 * linked_pull_requests, available_github_sources}, project: {linked_branches,
 * linked_pull_requests, available_github_sources}, bare_issue: {..}, other_workspace: {..}}`: the
 * props of `GET /issues/ENG-1`, `GET /projects/platform`, `GET /issues/ENG-3` (nothing linked) and
 * `GET /issues/OPS-1` as Beta Works' owner. Only these props: the pages' other props have their own
 * fixtures. In `available_github_sources` an item's `id` is written as `branch_id` or
 * `pull_request_id`.
 *
 * The world (tests/github_panel.rs `world` rebuilds it; keep the two in step): the core's two
 * workspaces with `p510-` emails and slugs. Alpha Lab has installation `7101` with repositories
 * acme/api and acme/web, four branches (one trashed, one never pushed), three pull requests (one
 * never opened), two legacy links of ENG-1 opened at the same instant, and `github_links` rows of
 * ENG-1 (a branch, a trashed branch, two pull requests) and of the project (a branch, a pull
 * request). Beta Works has installation `7199` with one branch and one pull request, linked to
 * OPS-1.
 *
 * Synthetic data only. Rows are inserted with the query builder: no observer runs.
 */

use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;

DB::beginTransaction();
$p510_savedTick = $tick;
$tick = 0;
Carbon::setTestNow(Carbon::parse('2026-01-15 09:00:00', 'UTC'));

$p510_a = $seedWorkspace('Ada Example', 'p510-ada@example.test', 'Alpha Lab', 'p510-alpha-lab', 'Engineering', 'ENG', 'backend', 'Platform', 'platform', [
    'Set up CI pipeline', 'Write onboarding guide', 'Fix login redirect',
]);
$p510_b = $seedWorkspace('Ben Example', 'p510-ben@example.test', 'Beta Works', 'p510-beta-works', 'Operations', 'OPS', 'infra', 'Rollout', 'rollout', [
    'Provision staging cluster', 'Document runbooks', 'Rotate API credentials',
]);
$tick = $p510_savedTick;
app()->forgetInstance('current.workspace');

$p510_at = static fn (string $time): Carbon => Carbon::parse("2026-01-15 {$time}", 'UTC');
$p510_issue = static fn (array $seed, int $number): int => (int) DB::table('issues')
    ->where('team_id', $seed['team']->id)->where('number', $number)->value('id');
$p510_project = (int) DB::table('projects')->where('workspace_id', $p510_a['workspace']->id)->where('slug', 'platform')->value('id');

$p510_installation = static fn (int $workspace, string $external, string $login): int => (int) DB::table('github_installations')->insertGetId([
    'workspace_id' => $workspace, 'installation_id' => $external, 'account_login' => $login,
    'created_at' => $p510_at('10:00:00'), 'updated_at' => $p510_at('10:00:00'),
]);
$p510_iA = $p510_installation($p510_a['workspace']->id, '7101', 'acme');
$p510_iB = $p510_installation($p510_b['workspace']->id, '7199', 'beta-works');

$p510_repo = static fn (int $installation, int $githubId, string $fullName): int => (int) DB::table('github_repos')->insertGetId([
    'installation_id' => $installation, 'github_id' => $githubId, 'full_name' => $fullName,
    'created_at' => $p510_at('10:01:00'), 'updated_at' => $p510_at('10:01:00'),
]);
$p510_api = $p510_repo($p510_iA, 511, 'acme/api');
$p510_web = $p510_repo($p510_iA, 512, 'acme/web');
$p510_ops = $p510_repo($p510_iB, 519, 'beta-works/ops');

$p510_branch = static fn (int $repo, string $name, ?string $sha, ?string $pushed, ?string $deleted = null): int => (int) DB::table('github_branches')->insertGetId([
    'repo_id' => $repo, 'name' => $name, 'head_sha' => $sha,
    'last_pushed_at' => $pushed === null ? null : $p510_at($pushed),
    'deleted_at' => $deleted === null ? null : $p510_at($deleted),
    'created_at' => $p510_at('10:02:00'), 'updated_at' => $p510_at('10:02:00'),
]);
$p510_main = $p510_branch($p510_api, 'main', '0123456789abcdef0123456789abcdef01234567', '11:00:00');
$p510_feature = $p510_branch($p510_api, 'feature/ENG-1 fix ñ+%', '89abcdef0123456789abcdef0123456789abcdef', '11:05:00');
$p510_never = $p510_branch($p510_web, 'never-pushed', null, null);
$p510_gone = $p510_branch($p510_web, 'gone', 'ffffffffffff', '11:06:00', '11:07:00');
$p510_bB = $p510_branch($p510_ops, 'beta-only', 'eeeeeeeeeeee', '11:08:00');

$p510_pull = static function (int $repo, int $githubId, int $number, array $more) use ($p510_at): int {
    if (isset($more['opened_at'])) {
        $more['opened_at'] = $p510_at($more['opened_at']);
    }

    return (int) DB::table('github_pull_requests')->insertGetId($more + [
        'repo_id' => $repo, 'github_id' => $githubId, 'number' => $number,
        'created_at' => $p510_at('10:03:00'), 'updated_at' => $p510_at('10:03:00'),
    ]);
};
$p510_p12 = $p510_pull($p510_api, 811, 12, [
    'title' => 'ENG-1 fix the login redirect', 'state' => 'open', 'head_branch_name' => 'feature/ENG-1 fix ñ+%',
    'html_url' => 'https://github.com/acme/api/pull/12', 'opened_at' => '11:10:00',
]);
$p510_p3 = $p510_pull($p510_web, 812, 3, [
    'title' => 'Ship <b>the</b> site', 'state' => 'closed', 'merged' => 1, 'head_branch_name' => 'release',
    'html_url' => 'https://github.com/acme/web/pull/3', 'opened_at' => '11:00:00',
]);
$p510_p1 = $p510_pull($p510_web, 813, 1, ['title' => 'Never opened']);
$p510_pB = $p510_pull($p510_ops, 819, 7, ['title' => 'Beta only', 'head_branch_name' => 'beta-only', 'opened_at' => '11:20:00']);

$p510_legacy = static function (int $installation, int $issue, int $number, string $state, ?string $author, ?string $opened, ?string $closed, ?string $merged) use ($p510_at): void {
    DB::table('github_linked_pull_requests')->insert([
        'issue_id' => $issue, 'installation_id' => $installation, 'pr_number' => $number, 'pr_node_id' => "PR_{$number}",
        'pr_title' => "Legacy {$number}", 'pr_state' => $state, 'pr_url' => "https://github.com/acme/api/pull/{$number}",
        'branch_name' => "eng-1-{$number}", 'author_login' => $author,
        'opened_at' => $opened === null ? null : $p510_at($opened),
        'closed_at' => $closed === null ? null : $p510_at($closed),
        'merged_at' => $merged === null ? null : $p510_at($merged),
        'created_at' => $p510_at('10:04:00'), 'updated_at' => $p510_at('10:04:00'),
    ]);
};
$p510_legacy($p510_iA, $p510_issue($p510_a, 1), 21, 'open', 'ada', '11:10:00', null, null);
$p510_legacy($p510_iA, $p510_issue($p510_a, 1), 22, 'merged', null, '11:10:00', '11:40:00', '11:40:00');
$p510_legacy($p510_iA, $p510_issue($p510_a, 1), 23, 'closed', 'cleo', null, '11:41:00', null);
$p510_legacy($p510_iA, $p510_issue($p510_a, 2), 24, 'open', 'ada', '11:50:00', null, null);
$p510_legacy($p510_iB, $p510_issue($p510_b, 1), 25, 'open', 'ben', '11:51:00', null, null);

$p510_issueClass = App\Modules\Issues\Models\Issue::class;
$p510_projectClass = App\Modules\Projects\Models\Project::class;
$p510_link = static function (string $sourceType, int $source, string $class, int $linkable, int $auto, string $created) use ($p510_at): void {
    DB::table('github_links')->insert([
        'source_type' => $sourceType, 'source_id' => $source, 'linkable_type' => $class, 'linkable_id' => $linkable,
        'auto' => $auto, 'created_at' => $p510_at($created), 'updated_at' => $p510_at($created),
    ]);
};
$p510_link('branch', $p510_feature, $p510_issueClass, $p510_issue($p510_a, 1), 0, '11:20:00');
$p510_link('pull_request', $p510_p12, $p510_issueClass, $p510_issue($p510_a, 1), 1, '11:21:00');
$p510_link('branch', $p510_gone, $p510_issueClass, $p510_issue($p510_a, 1), 0, '11:22:00');
$p510_link('pull_request', $p510_p3, $p510_issueClass, $p510_issue($p510_a, 1), 0, '11:23:00');
$p510_link('branch', $p510_never, $p510_issueClass, $p510_issue($p510_a, 1), 1, '11:24:00');
$p510_link('branch', $p510_main, $p510_projectClass, $p510_project, 0, '11:25:00');
$p510_link('pull_request', $p510_p1, $p510_projectClass, $p510_project, 1, '11:26:00');
$p510_link('pull_request', $p510_p12, $p510_issueClass, $p510_issue($p510_a, 2), 0, '11:27:00');
$p510_link('branch', $p510_bB, $p510_issueClass, $p510_issue($p510_b, 1), 0, '11:28:00');
$p510_link('pull_request', $p510_pB, $p510_issueClass, $p510_issue($p510_b, 1), 1, '11:29:00');

Carbon::setTestNow($p510_at('12:00:00'));
$p510_props = static function (string $uri, App\Models\User $user, array $keys) use ($inertia): stdClass {
    app()->forgetInstance('current.workspace');
    app('auth')->forgetGuards();
    app('session.store')->flush();
    $props = $inertia($uri, $user)->props;
    $out = new stdClass;
    foreach ($keys as $key) {
        if (! property_exists($props, $key)) {
            throw new RuntimeException("{$uri} has no prop {$key}");
        }
        $out->{$key} = $props->{$key};
    }
    // The picker mixes branch ids and pull request ids in one list: name each `id` after its kind,
    // so the placeholders of two tables never collide.
    foreach ($out->available_github_sources as $item) {
        $item->{$item->kind.'_id'} = $item->id;
        unset($item->id);
    }

    return $out;
};
$p510_issueKeys = ['legacy_linked_pull_requests', 'linked_branches', 'linked_pull_requests', 'available_github_sources'];
$p510_projectKeys = ['linked_branches', 'linked_pull_requests', 'available_github_sources'];
write_fixture($outDir, 'github-panel.json', normalize_document((object) [
    'issue' => $p510_props('/issues/ENG-1', $p510_a['user'], $p510_issueKeys),
    'project' => $p510_props('/projects/platform', $p510_a['user'], $p510_projectKeys),
    'bare_issue' => $p510_props('/issues/ENG-3', $p510_a['user'], $p510_issueKeys),
    'other_workspace' => $p510_props('/issues/OPS-1', $p510_b['user'], $p510_issueKeys),
], 'root'));

app('session.store')->flush();
DB::rollBack();
app()->forgetInstance('current.workspace');
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow('2026-01-15 12:00:00');
