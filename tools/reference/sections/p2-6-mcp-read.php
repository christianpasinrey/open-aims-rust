<?php

declare(strict_types=1);

/*
 * Phase 2, Task 2.6: the MCP read tools `issues-get`, `board-issues`, `board-issue`, `inbox-list`,
 * `labels-list` and `search`, as PHP answers them. Output: mcp-calls-issues-read.json.
 *
 * Included by dump-contract.php (see sections/README.md). The world is the core dataset's own shape
 * (two workspaces seeded by `$seedWorkspace` at the same minutes as the core's, so the rows and
 * times of the rich part are those `tests/support/php_dump.rs` builds) with `p26-` emails and slugs,
 * because the database already holds the core's users, plus what the cases need: a member (cleo),
 * a user who is not a member (eve), labels, a second project and cycle, an empty team, seven more
 * issues (one archived, one deleted), relations, comments and plans. `tests/mcp_issues_read.rs`
 * rebuilds the same world step by step; keep the two in the same order.
 */

use App\Modules\Cycles\Models\Cycle;
use App\Modules\Issues\Models\Comment;
use App\Modules\Issues\Models\Issue;
use App\Modules\Issues\Models\IssueRelation;
use App\Modules\Projects\Models\Project;
use App\Modules\Teams\Models\Label;
use App\Modules\Teams\Models\Team;
use App\Modules\Teams\Models\WorkflowState;
use App\Modules\Workspaces\Models\WorkspaceMember;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;

DB::beginTransaction();
$p26_savedTick = $tick;
$tick = 0;
Carbon::setTestNow(Carbon::parse('2026-01-15 09:00:00', 'UTC'));

$p26_a = $seedWorkspace('Ada Example', 'p26-ada@example.test', 'Alpha Lab', 'p26-alpha-lab', 'Engineering', 'ENG', 'backend', 'Platform', 'platform', [
    'Set up CI pipeline', 'Write onboarding guide', 'Fix login redirect',
]);
$p26_b = $seedWorkspace('Ben Example', 'p26-ben@example.test', 'Beta Works', 'p26-beta-works', 'Operations', 'OPS', 'infra', 'Rollout', 'rollout', [
    'Provision staging cluster', 'Document runbooks', 'Rotate API credentials',
]);
app()->forgetInstance('current.workspace');
$tick = $p26_savedTick;

// --- What the cases add. Every step has its own minute, the same ones the Rust world uses. ---
$p26_at = static function (string $time): void {
    Carbon::setTestNow(Carbon::parse("2026-01-15 {$time}", 'UTC'));
};
$p26_workspace = $p26_a['workspace'];
$p26_state = static fn (Team $team, string $name): WorkflowState => WorkflowState::query()->withoutGlobalScopes()->where('team_id', $team->id)->where('name', $name)->firstOrFail();

$p26_at('10:00:00');
$p26_user = static function (string $name, string $email): App\Models\User {
    $user = new App\Models\User(['name' => $name, 'email' => $email, 'password' => 'password']);
    $user->forceFill(['email_verified_at' => Carbon::now()])->save();

    return $user;
};
$p26_cleo = $p26_user('Cleo Example', 'p26-cleo@example.test');
WorkspaceMember::create(['workspace_id' => $p26_workspace->id, 'user_id' => $p26_cleo->id, 'role' => 'member', 'joined_at' => Carbon::now()]);
$p26_eve = $p26_user('Eve Example', 'p26-eve@example.test');

$p26_at('10:01:00');
app()->instance('current.workspace', $p26_workspace);
$p26_team = $p26_a['team'];
$p26_frontend = Label::create(['team_id' => $p26_team->id, 'name' => 'frontend', 'color' => '#ef4444', 'description' => 'UI work']);
$p26_bug = Label::create(['team_id' => $p26_team->id, 'name' => 'bug', 'color' => '#f59e0b']);
$p26_backend = Label::query()->withoutGlobalScopes()->where('team_id', $p26_team->id)->where('name', 'backend')->firstOrFail();

$p26_at('10:02:00');
$p26_platform = Project::query()->withoutGlobalScopes()->where('workspace_id', $p26_workspace->id)->where('slug', 'platform')->firstOrFail();
$p26_platform->update(['description' => 'Core 100% platform work']);

$p26_at('10:03:00');
Project::create([
    'workspace_id' => $p26_workspace->id, 'name' => 'Mobile_app', 'slug' => 'mobile',
    'creator_user_id' => $p26_a['user']->id, 'color' => '#a855f7', 'icon' => 'phone',
]);

$p26_at('10:04:00');
$p26_cycle2 = Cycle::create([
    'team_id' => $p26_team->id, 'name' => 'Sprint _two', 'number' => 2, 'description' => 'second sprint',
    'starts_at' => Carbon::parse('2026-01-26 00:00:00', 'UTC'), 'ends_at' => Carbon::parse('2026-02-09 00:00:00', 'UTC'),
]);

$p26_at('10:05:00');
Team::create(['workspace_id' => $p26_workspace->id, 'name' => 'Empty', 'key' => 'EMP', 'color' => '#6366f1', 'issue_counter' => 0]);

// ENG-1 and the two other seeded issues: the details the cases read.
$p26_issue = static fn (int $number): Issue => Issue::query()->withoutGlobalScopes()->where('team_id', $p26_team->id)->where('number', $number)->firstOrFail();
$p26_at('10:10:00');
$p26_eng1 = $p26_issue(1);
$p26_eng1->update([
    'description' => str_repeat("Línea con acentos é y más texto.\n", 130),
    'estimate' => 3,
    'due_date' => '2026-02-01',
    'started_at' => Carbon::parse('2026-01-15 09:30:00', 'UTC'),
]);
$p26_eng1->labels()->attach($p26_frontend->id);
$p26_at('10:11:00');
$p26_eng2 = $p26_issue(2);
$p26_eng2->update(['description' => 'Cover 50%', 'git_branch_name' => '  eng-2/onboarding-guide  ']);
$p26_eng3 = $p26_issue(3);

$p26_new = static function (int $number, array $attrs) use ($p26_team, $p26_workspace, $p26_a, $p26_state): Issue {
    $state = $p26_state($p26_team, $attrs['state']);
    unset($attrs['state']);

    return Issue::create($attrs + [
        'workspace_id' => $p26_workspace->id, 'team_id' => $p26_team->id, 'number' => $number,
        'workflow_state_id' => $state->id, 'creator_user_id' => $p26_a['user']->id,
    ]);
};
$p26_at('10:12:00');
$p26_eng4 = $p26_new(4, ['title' => 'Archived 100% scratch', 'state' => 'Done', 'priority' => 2, 'assignee_user_id' => $p26_eve->id, 'archived_at' => Carbon::now()]);
$p26_at('10:13:00');
$p26_eng5 = $p26_new(5, [
    'title' => 'Child: 100% coverage', 'state' => 'Todo', 'priority' => 2, 'assignee_user_id' => $p26_cleo->id,
    'parent_issue_id' => $p26_eng1->id, 'project_id' => $p26_platform->id, 'cycle_id' => $p26_cycle2->id,
]);
$p26_eng5->labels()->attach($p26_bug->id);
$p26_at('10:14:00');
$p26_eng6 = $p26_new(6, ['title' => 'snake_case rename! Refactor the naming across every UI service module', 'state' => 'Backlog', 'priority' => 4]);
$p26_at('10:15:00');
$p26_eng7 = $p26_new(7, [
    'title' => 'Café menu review', 'description' => 'Menú del día', 'state' => 'In Progress', 'priority' => 2,
    'assignee_user_id' => $p26_a['user']->id,
]);
$p26_at('10:16:00');
$p26_eng8 = $p26_new(8, ['title' => 'Deleted child', 'state' => 'Todo', 'parent_issue_id' => $p26_eng1->id]);
$p26_eng8->delete();
$p26_team->update(['issue_counter' => 8]);

$p26_at('10:17:00');
$p26_relate = static fn (Issue $source, Issue $target, string $type) => IssueRelation::create([
    'source_issue_id' => $source->id, 'target_issue_id' => $target->id, 'type' => $type, 'created_by_user_id' => $p26_a['user']->id,
]);
$p26_relate($p26_eng1, $p26_eng2, 'blocks');
$p26_relate($p26_eng6, $p26_eng1, 'blocks');
$p26_relate($p26_eng1, $p26_eng3, 'related');
$p26_relate($p26_eng3, $p26_eng1, 'related');
$p26_relate($p26_eng7, $p26_eng1, 'related');
$p26_relate($p26_eng1, $p26_eng5, 'duplicate');
$p26_relate($p26_eng1, $p26_eng8, 'blocks');
$p26_relate($p26_eng1, $p26_eng4, 'blocks');

$p26_comment = static fn (Issue $issue, App\Models\User $user, string $body) => Comment::create(['issue_id' => $issue->id, 'user_id' => $user->id, 'body' => $body]);
$p26_at('10:20:00');
$p26_comment($p26_eng1, $p26_a['user'], 'First note');
$p26_at('10:21:00');
$p26_comment($p26_eng1, $p26_cleo, 'Looks <b>good</b> to me, see <a href="https://x.test">the doc</a>');
$p26_at('10:22:00');
$p26_comment($p26_eng5, $p26_a['user'], 'Please take this');
$p26_at('10:23:00');
$p26_comment($p26_eng7, $p26_cleo, '<p>'.str_repeat('palabra ', 60).'</p>');

$p26_at('10:30:00');
$p26_plan = static fn (Issue $issue, int $version, bool $current, string $content) => App\Models\Plan::create([
    'planable_type' => $issue->getMorphClass(), 'planable_id' => $issue->id, 'format' => 'html', 'content' => $content,
    'libs' => ['mermaid', 'chart'], 'version' => $version, 'is_current' => $current, 'created_by_user_id' => $p26_a['user']->id,
]);
$p26_plan($p26_eng1, 1, false, '<p>Old plan</p>');
$p26_at('10:31:00');
$p26_plan($p26_eng1, 2, true, '<h1>Plan</h1>'.str_repeat("<p>Step line</p>\n", 60));

app()->forgetInstance('current.workspace');
$p26_at('12:00:00');

$p26_users = ['user_a' => $p26_a['user'], 'user_b' => $p26_b['user'], 'user_c' => $p26_cleo];
$p26_beta = 'p26-beta-works';
$p26_alpha = 'p26-alpha-lab';

// --- Cases. ---
$p26_cases = [];
$p26_add = static function (string $name, string $tool, string $as, array $arguments) use (&$p26_cases): void {
    $p26_cases[] = [$name, $tool, $as, $arguments];
};

// issues-get
$p26_add('issues_get_rich', 'issues-get', 'user_a', ['identifier' => 'ENG-1']);
$p26_add('issues_get_lowercase_identifier', 'issues-get', 'user_a', ['identifier' => 'eng-2']);
$p26_add('issues_get_plain', 'issues-get', 'user_a', ['identifier' => 'ENG-3']);
$p26_add('issues_get_child', 'issues-get', 'user_a', ['identifier' => 'ENG-5']);
$p26_add('issues_get_archived', 'issues-get', 'user_a', ['identifier' => 'ENG-4']);
$p26_add('issues_get_as_user_b', 'issues-get', 'user_b', ['identifier' => 'OPS-1']);
$p26_add('issues_get_explicit_workspace', 'issues-get', 'user_a', ['identifier' => 'ENG-1', 'workspace_slug' => $p26_alpha]);
$p26_add('issues_get_unknown_issue', 'issues-get', 'user_a', ['identifier' => 'ENG-99']);
$p26_add('issues_get_unknown_team', 'issues-get', 'user_a', ['identifier' => 'ZZZ-1']);
$p26_add('issues_get_deleted_issue', 'issues-get', 'user_a', ['identifier' => 'ENG-8']);
$p26_add('issues_get_foreign_identifier', 'issues-get', 'user_a', ['identifier' => 'OPS-1']);
$p26_add('issues_get_foreign_workspace_slug', 'issues-get', 'user_a', ['identifier' => 'OPS-1', 'workspace_slug' => $p26_beta]);
$p26_add('issues_get_missing_identifier', 'issues-get', 'user_a', []);
$p26_add('issues_get_invalid_identifier', 'issues-get', 'user_a', ['identifier' => 'not-an-identifier']);

// board-issues
$p26_add('board_issues_no_filters', 'board-issues', 'user_a', []);
$p26_add('board_issues_no_filters_user_b', 'board-issues', 'user_b', []);
$p26_add('board_issues_view_mine', 'board-issues', 'user_a', ['view' => 'mine']);
$p26_add('board_issues_view_mine_user_c', 'board-issues', 'user_c', ['view' => 'mine']);
$p26_add('board_issues_view_all', 'board-issues', 'user_a', ['view' => 'all']);
$p26_add('board_issues_query_text', 'board-issues', 'user_a', ['query' => 'rename']);
$p26_add('board_issues_query_uppercase', 'board-issues', 'user_a', ['query' => 'CAFÉ']);
$p26_add('board_issues_query_without_accent', 'board-issues', 'user_a', ['query' => 'cafe']);
$p26_add('board_issues_query_accent', 'board-issues', 'user_a', ['query' => 'café']);
$p26_add('board_issues_query_percent', 'board-issues', 'user_a', ['query' => '100%']);
$p26_add('board_issues_query_lone_percent', 'board-issues', 'user_a', ['query' => '%']);
$p26_add('board_issues_query_underscore', 'board-issues', 'user_a', ['query' => 'snake_case']);
$p26_add('board_issues_query_lone_underscore', 'board-issues', 'user_a', ['query' => '_']);
$p26_add('board_issues_query_bang', 'board-issues', 'user_a', ['query' => 'rename!']);
$p26_add('board_issues_query_backslash', 'board-issues', 'user_a', ['query' => '\\']);
$p26_add('board_issues_query_identifier', 'board-issues', 'user_a', ['query' => 'eng-2']);
$p26_add('board_issues_query_identifier_padded', 'board-issues', 'user_a', ['query' => '  ENG-7 ']);
$p26_add('board_issues_query_unknown_identifier', 'board-issues', 'user_a', ['query' => 'ENG-99']);
$p26_add('board_issues_query_foreign_identifier', 'board-issues', 'user_a', ['query' => 'OPS-1']);
$p26_add('board_issues_query_blank', 'board-issues', 'user_a', ['query' => '   ']);
$p26_add('board_issues_query_no_match', 'board-issues', 'user_a', ['query' => 'zzzxxqq']);
$p26_add('board_issues_query_too_long', 'board-issues', 'user_a', ['query' => str_repeat('q', 201)]);
$p26_add('board_issues_team', 'board-issues', 'user_a', ['team' => 'eng']);
$p26_add('board_issues_team_unknown', 'board-issues', 'user_a', ['team' => 'ZZZ']);
$p26_add('board_issues_team_foreign', 'board-issues', 'user_a', ['team' => 'OPS']);
$p26_add('board_issues_state_started', 'board-issues', 'user_a', ['state' => 'started']);
$p26_add('board_issues_state_invalid', 'board-issues', 'user_a', ['state' => 'bogus']);
$p26_add('board_issues_assignee_me', 'board-issues', 'user_a', ['assignee' => 'me']);
$p26_add('board_issues_assignee_email', 'board-issues', 'user_a', ['assignee' => 'p26-cleo@example.test']);
$p26_add('board_issues_assignee_unassigned', 'board-issues', 'user_a', ['assignee' => 'unassigned']);
$p26_add('board_issues_assignee_unknown_email', 'board-issues', 'user_a', ['assignee' => 'nobody@example.test']);
$p26_add('board_issues_priority_zero', 'board-issues', 'user_a', ['priority' => 0]);
$p26_add('board_issues_priority_urgent', 'board-issues', 'user_a', ['priority' => 1]);
$p26_add('board_issues_labels_two', 'board-issues', 'user_a', ['labels' => ['backend', 'frontend']]);
$p26_add('board_issues_labels_one', 'board-issues', 'user_a', ['labels' => ['bug']]);
$p26_add('board_issues_labels_unknown', 'board-issues', 'user_a', ['labels' => ['backend', 'nope']]);
$p26_add('board_issues_labels_foreign', 'board-issues', 'user_a', ['labels' => ['infra']]);
$p26_add('board_issues_project', 'board-issues', 'user_a', ['project' => 'platform']);
$p26_add('board_issues_project_foreign', 'board-issues', 'user_a', ['project' => 'rollout']);
$p26_add('board_issues_cycle_number', 'board-issues', 'user_a', ['cycle_number' => 2]);
$p26_add('board_issues_cycle_number_one', 'board-issues', 'user_a', ['cycle_number' => 1]);
$p26_add('board_issues_limit_one', 'board-issues', 'user_a', ['limit' => 1]);
$p26_add('board_issues_limit_max', 'board-issues', 'user_a', ['limit' => 200]);
$p26_add('board_issues_limit_zero', 'board-issues', 'user_a', ['limit' => 0]);
$p26_add('board_issues_limit_over_max', 'board-issues', 'user_a', ['limit' => 201]);
$p26_add('board_issues_combined', 'board-issues', 'user_a', ['team' => 'ENG', 'state' => 'unstarted', 'priority' => 2, 'project' => 'platform', 'labels' => ['bug'], 'cycle_number' => 2, 'view' => 'all', 'query' => 'child']);
$p26_add('board_issues_validation_errors', 'board-issues', 'user_a', ['view' => 'x', 'query' => str_repeat('q', 201), 'team' => str_repeat('t', 17), 'state' => 'bogus', 'priority' => 9, 'labels' => 'backend', 'cycle_number' => 0, 'limit' => 500]);
$p26_add('board_issues_foreign_workspace_slug', 'board-issues', 'user_a', ['workspace_slug' => $p26_beta]);
$p26_add('board_issues_explicit_workspace', 'board-issues', 'user_b', ['workspace_slug' => $p26_beta]);

// board-issue
$p26_add('board_issue_rich', 'board-issue', 'user_a', ['identifier' => 'ENG-1']);
$p26_add('board_issue_child', 'board-issue', 'user_a', ['identifier' => 'ENG-5']);
$p26_add('board_issue_stored_branch', 'board-issue', 'user_a', ['identifier' => 'eng-2']);
$p26_add('board_issue_long_title_branch', 'board-issue', 'user_a', ['identifier' => 'ENG-6']);
$p26_add('board_issue_accented_title_branch', 'board-issue', 'user_a', ['identifier' => 'ENG-7']);
$p26_add('board_issue_archived', 'board-issue', 'user_a', ['identifier' => 'ENG-4']);
$p26_add('board_issue_as_user_b', 'board-issue', 'user_b', ['identifier' => 'OPS-1']);
$p26_add('board_issue_unknown_issue', 'board-issue', 'user_a', ['identifier' => 'ENG-99']);
$p26_add('board_issue_unknown_team', 'board-issue', 'user_a', ['identifier' => 'ZZZ-1']);
$p26_add('board_issue_deleted_issue', 'board-issue', 'user_a', ['identifier' => 'ENG-8']);
$p26_add('board_issue_foreign_identifier', 'board-issue', 'user_a', ['identifier' => 'OPS-1']);
$p26_add('board_issue_foreign_workspace_slug', 'board-issue', 'user_a', ['identifier' => 'OPS-1', 'workspace_slug' => $p26_beta]);
$p26_add('board_issue_missing_identifier', 'board-issue', 'user_a', []);
$p26_add('board_issue_invalid_identifier', 'board-issue', 'user_a', ['identifier' => 'ENG']);

// inbox-list
$p26_add('inbox_list_user_a', 'inbox-list', 'user_a', []);
$p26_add('inbox_list_user_b', 'inbox-list', 'user_b', []);
$p26_add('inbox_list_user_c', 'inbox-list', 'user_c', []);
$p26_add('inbox_list_explicit_workspace', 'inbox-list', 'user_b', ['workspace_slug' => $p26_beta]);
$p26_add('inbox_list_foreign_workspace_slug', 'inbox-list', 'user_a', ['workspace_slug' => $p26_beta]);

// labels-list
$p26_add('labels_list_eng', 'labels-list', 'user_a', ['team_key' => 'ENG']);
$p26_add('labels_list_lowercase_key', 'labels-list', 'user_a', ['team_key' => 'eng']);
$p26_add('labels_list_as_user_b', 'labels-list', 'user_b', ['team_key' => 'OPS']);
$p26_add('labels_list_team_without_labels', 'labels-list', 'user_a', ['team_key' => 'EMP']);
$p26_add('labels_list_unknown_team', 'labels-list', 'user_a', ['team_key' => 'ZZZ']);
$p26_add('labels_list_foreign_team', 'labels-list', 'user_a', ['team_key' => 'OPS']);
$p26_add('labels_list_foreign_workspace_slug', 'labels-list', 'user_a', ['team_key' => 'OPS', 'workspace_slug' => $p26_beta]);
$p26_add('labels_list_missing_team_key', 'labels-list', 'user_a', []);
$p26_add('labels_list_team_key_too_long', 'labels-list', 'user_a', ['team_key' => str_repeat('k', 17)]);

// search
$p26_add('search_issue_title', 'search', 'user_a', ['query' => 'rename']);
$p26_add('search_case_insensitive', 'search', 'user_a', ['query' => 'ONBOARDING']);
$p26_add('search_description', 'search', 'user_a', ['query' => 'Menú']);
$p26_add('search_percent_is_literal', 'search', 'user_a', ['query' => '100%']);
$p26_add('search_lone_percent', 'search', 'user_a', ['query' => '%']);
$p26_add('search_underscore_is_literal', 'search', 'user_a', ['query' => '_']);
$p26_add('search_backslash_quirk', 'search', 'user_a', ['query' => '\\']);
$p26_add('search_project_and_cycle', 'search', 'user_a', ['query' => 'sprint']);
$p26_add('search_project_description', 'search', 'user_a', ['query' => 'platform']);
$p26_add('search_everything', 'search', 'user_a', ['query' => 'e', 'limit' => 50]);
$p26_add('search_limit_one', 'search', 'user_a', ['query' => 'e', 'limit' => 1]);
$p26_add('search_limit_slices_the_mix', 'search', 'user_a', ['query' => 'e', 'limit' => 4]);
$p26_add('search_no_results', 'search', 'user_a', ['query' => 'zzzxxqq']);
$p26_add('search_as_user_b', 'search', 'user_b', ['query' => 'staging']);
$p26_add('search_foreign_term', 'search', 'user_a', ['query' => 'staging']);
$p26_add('search_missing_query', 'search', 'user_a', []);
$p26_add('search_query_too_long', 'search', 'user_a', ['query' => str_repeat('q', 201)]);
$p26_add('search_limit_zero', 'search', 'user_a', ['query' => 'e', 'limit' => 0]);
$p26_add('search_limit_over_max', 'search', 'user_a', ['query' => 'e', 'limit' => 51]);
$p26_add('search_validation_errors', 'search', 'user_a', ['query' => '', 'limit' => 99]);
$p26_add('search_foreign_workspace_slug', 'search', 'user_a', ['query' => 'staging', 'workspace_slug' => $p26_beta]);

$p26_entries = mcp_cases($kernel, $p26_users, $p26_cases);
// A plan's URL carries its row id, which MySQL does not roll back: the only plan the cases show is
// the first of the world, as it would be on a fresh database (what tests/support/mcp.rs expects).
foreach ($p26_entries as &$p26_entry) {
    if (is_object($p26_entry['response']) && isset($p26_entry['response']->content[0]->text)) {
        $p26_entry['response']->content[0]->text = preg_replace('#/plans/\d+/raw#', '/plans/1/raw', $p26_entry['response']->content[0]->text);
    }
}
unset($p26_entry);
write_fixture($outDir, 'mcp-calls-issues-read.json', $p26_entries);

DB::rollBack();
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow(Carbon::parse('2026-01-15 12:00:00', 'UTC'));
app()->forgetInstance('current.workspace');
