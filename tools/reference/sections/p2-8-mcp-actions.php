<?php

declare(strict_types=1);

/*
 * Phase 2, Task 2.8: the MCP tools `issues-start`, `issues-archive`, `issues-delete`,
 * `issues-comment` and `labels-ensure`, as PHP answers them. Output: mcp-calls-issues-actions.json.
 *
 * Included by dump-contract.php (see sections/README.md). Every case writes, so the cases of the
 * file replay in order on one world: the core dataset's shape (two workspaces seeded by
 * `$seedWorkspace` at the core's own minutes, with `p28-` emails and slugs because the database
 * already holds the core's users) plus a member (cleo), a team whose only state is a backlog
 * (NOS), and the ENG issues the cases point at. `tests/support/actions_world.rs` rebuilds the same
 * world step by step; keep the two in the same order.
 */

use App\Modules\Issues\Models\Issue;
use App\Modules\Teams\Models\Label;
use App\Modules\Teams\Models\Team;
use App\Modules\Teams\Models\WorkflowState;
use App\Modules\Workspaces\Models\WorkspaceMember;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;

DB::beginTransaction();
$p28_savedTick = $tick;
$tick = 0;
Carbon::setTestNow(Carbon::parse('2026-01-15 09:00:00', 'UTC'));

$p28_a = $seedWorkspace('Ada Example', 'p28-ada@example.test', 'Alpha Lab', 'p28-alpha-lab', 'Engineering', 'ENG', 'backend', 'Platform', 'platform', [
    'Set up CI pipeline', 'Write onboarding guide', 'Fix login redirect',
]);
$p28_b = $seedWorkspace('Ben Example', 'p28-ben@example.test', 'Beta Works', 'p28-beta-works', 'Operations', 'OPS', 'infra', 'Rollout', 'rollout', [
    'Provision staging cluster', 'Document runbooks', 'Rotate API credentials',
]);
app()->forgetInstance('current.workspace');
$tick = $p28_savedTick;

$p28_at = static function (string $time): void {
    Carbon::setTestNow(Carbon::parse("2026-01-15 {$time}", 'UTC'));
};
$p28_workspace = $p28_a['workspace'];
$p28_team = $p28_a['team'];
$p28_state = static fn (Team $team, string $name): WorkflowState => WorkflowState::query()->withoutGlobalScopes()->where('team_id', $team->id)->where('name', $name)->firstOrFail();

$p28_at('10:00:00');
$p28_cleo = new App\Models\User(['name' => 'Cleo Example', 'email' => 'p28-cleo@example.test', 'password' => 'password']);
$p28_cleo->forceFill(['email_verified_at' => Carbon::now()])->save();
WorkspaceMember::create(['workspace_id' => $p28_workspace->id, 'user_id' => $p28_cleo->id, 'role' => 'member', 'joined_at' => Carbon::now()]);

$p28_at('10:01:00');
app()->instance('current.workspace', $p28_workspace);
Label::create(['team_id' => $p28_team->id, 'name' => 'Bug', 'color' => '#ef4444', 'description' => 'Broken things']);

$p28_at('10:02:00');
$p28_nos = Team::create(['workspace_id' => $p28_workspace->id, 'name' => 'No started', 'key' => 'NOS', 'color' => '#6366f1', 'issue_counter' => 0]);
WorkflowState::create(['team_id' => $p28_nos->id, 'name' => 'Backlog', 'type' => 'backlog', 'color' => '#64748b', 'position' => 0]);

$p28_new = static function (Team $team, int $number, array $attrs) use ($p28_workspace, $p28_a, $p28_state): Issue {
    $state = $p28_state($team, $attrs['state']);
    unset($attrs['state']);

    return Issue::create($attrs + [
        'workspace_id' => $p28_workspace->id, 'team_id' => $team->id, 'number' => $number,
        'workflow_state_id' => $state->id, 'creator_user_id' => $p28_a['user']->id,
    ]);
};
$p28_at('10:03:00');
$p28_new($p28_nos, 1, ['title' => 'Nowhere to start', 'state' => 'Backlog']);
$p28_nos->update(['issue_counter' => 1]);
$p28_new($p28_team, 4, ['title' => 'Triage me', 'state' => 'Triage']);
$p28_new($p28_team, 5, ['title' => 'Already done', 'state' => 'Done', 'completed_at' => Carbon::now()]);
$p28_new($p28_team, 6, ['title' => 'Archived scratch', 'state' => 'Todo', 'archived_at' => Carbon::now()]);
$p28_deleted = $p28_new($p28_team, 7, ['title' => 'Deleted scratch', 'state' => 'Todo']);
$p28_deleted->delete();
$p28_new($p28_team, 8, ['title' => 'Refactor the naming across every UI service module and keep going well past the cut', 'state' => 'Todo']);
$p28_new($p28_team, 9, ['title' => 'Stored branch', 'state' => 'Todo', 'git_branch_name' => 'custom/keep-me']);
foreach (range(10, 16) as $p28_number) {
    $p28_new($p28_team, $p28_number, ['title' => 'Spare '.$p28_number, 'state' => 'Todo']);
}
$p28_team->update(['issue_counter' => 16]);

app()->forgetInstance('current.workspace');
$p28_at('12:00:00');

$p28_users = ['user_a' => $p28_a['user'], 'user_b' => $p28_b['user'], 'user_c' => $p28_cleo];
$p28_beta = 'p28-beta-works';
$p28_alpha = 'p28-alpha-lab';

// --- Cases. ---
$p28_cases = [];
$p28_add = static function (string $name, string $tool, string $as, array $arguments) use (&$p28_cases): void {
    $p28_cases[] = [$name, $tool, $as, $arguments];
};

// issues-start
$p28_add('issues_start_backlog', 'issues-start', 'user_a', ['identifier' => 'ENG-3']);
$p28_add('issues_start_twice', 'issues-start', 'user_c', ['identifier' => 'ENG-3']);
$p28_add('issues_start_unstarted_as_member', 'issues-start', 'user_c', ['identifier' => 'ENG-2']);
$p28_add('issues_start_triage', 'issues-start', 'user_a', ['identifier' => 'ENG-4']);
$p28_add('issues_start_already_started', 'issues-start', 'user_c', ['identifier' => 'ENG-1']);
$p28_add('issues_start_completed', 'issues-start', 'user_a', ['identifier' => 'ENG-5']);
$p28_add('issues_start_archived', 'issues-start', 'user_a', ['identifier' => 'ENG-6']);
$p28_add('issues_start_deleted', 'issues-start', 'user_a', ['identifier' => 'ENG-7']);
$p28_add('issues_start_long_title_branch', 'issues-start', 'user_a', ['identifier' => 'eng-8']);
$p28_add('issues_start_stored_branch_kept', 'issues-start', 'user_a', ['identifier' => 'ENG-9']);
$p28_add('issues_start_team_without_started_state', 'issues-start', 'user_a', ['identifier' => 'NOS-1']);
$p28_add('issues_start_unknown_issue', 'issues-start', 'user_a', ['identifier' => 'ENG-99']);
$p28_add('issues_start_unknown_team', 'issues-start', 'user_a', ['identifier' => 'ZZZ-1']);
$p28_add('issues_start_foreign_identifier', 'issues-start', 'user_a', ['identifier' => 'OPS-1']);
$p28_add('issues_start_foreign_workspace_slug', 'issues-start', 'user_a', ['identifier' => 'OPS-1', 'workspace_slug' => $p28_beta]);
$p28_add('issues_start_explicit_workspace', 'issues-start', 'user_b', ['identifier' => 'OPS-3', 'workspace_slug' => $p28_beta]);
$p28_add('issues_start_missing_identifier', 'issues-start', 'user_a', []);
$p28_add('issues_start_invalid_identifier', 'issues-start', 'user_a', ['identifier' => 'ENG']);

// issues-archive
$p28_add('issues_archive_valid', 'issues-archive', 'user_a', ['identifier' => 'ENG-10']);
$p28_add('issues_archive_lowercase_identifier', 'issues-archive', 'user_c', ['identifier' => 'eng-11']);
$p28_add('issues_archive_again', 'issues-archive', 'user_a', ['identifier' => 'ENG-10']);
$p28_add('issues_unarchive', 'issues-archive', 'user_a', ['identifier' => 'ENG-10', 'unarchive' => true]);
$p28_add('issues_unarchive_string_one', 'issues-archive', 'user_a', ['identifier' => 'ENG-11', 'unarchive' => '1']);
$p28_add('issues_archive_unarchive_false', 'issues-archive', 'user_a', ['identifier' => 'ENG-10', 'unarchive' => false]);
$p28_add('issues_archive_unarchive_zero_string', 'issues-archive', 'user_a', ['identifier' => 'ENG-11', 'unarchive' => '0']);
$p28_add('issues_archive_unarchive_not_boolean', 'issues-archive', 'user_a', ['identifier' => 'ENG-11', 'unarchive' => 'yes']);
$p28_add('issues_archive_unarchive_null', 'issues-archive', 'user_a', ['identifier' => 'ENG-11', 'unarchive' => null]);
$p28_add('issues_archive_trashed_issue', 'issues-archive', 'user_a', ['identifier' => 'ENG-7']);
$p28_add('issues_archive_unknown_issue', 'issues-archive', 'user_a', ['identifier' => 'ENG-99']);
$p28_add('issues_archive_unknown_team', 'issues-archive', 'user_a', ['identifier' => 'ZZZ-1']);
$p28_add('issues_archive_foreign_identifier', 'issues-archive', 'user_a', ['identifier' => 'OPS-1']);
$p28_add('issues_archive_foreign_workspace_slug', 'issues-archive', 'user_a', ['identifier' => 'OPS-1', 'workspace_slug' => $p28_beta]);
$p28_add('issues_archive_explicit_workspace', 'issues-archive', 'user_b', ['identifier' => 'OPS-2', 'workspace_slug' => $p28_beta]);
$p28_add('issues_archive_validation_errors', 'issues-archive', 'user_a', ['identifier' => 'nope', 'unarchive' => 'maybe']);
$p28_add('issues_archive_missing_identifier', 'issues-archive', 'user_a', []);

// issues-delete
$p28_add('issues_delete_confirm_true', 'issues-delete', 'user_a', ['identifier' => 'ENG-12', 'confirm' => true]);
$p28_add('issues_delete_again', 'issues-delete', 'user_a', ['identifier' => 'ENG-12', 'confirm' => true]);
$p28_add('issues_delete_confirm_one', 'issues-delete', 'user_a', ['identifier' => 'ENG-13', 'confirm' => 1]);
$p28_add('issues_delete_echoes_the_identifier_as_given', 'issues-delete', 'user_c', ['identifier' => 'eng-14', 'confirm' => true]);
$p28_add('issues_delete_confirm_string_one', 'issues-delete', 'user_a', ['identifier' => 'ENG-15', 'confirm' => '1']);
$p28_add('issues_delete_confirm_string_true', 'issues-delete', 'user_a', ['identifier' => 'ENG-15', 'confirm' => 'true']);
$p28_add('issues_delete_confirm_false', 'issues-delete', 'user_a', ['identifier' => 'ENG-15', 'confirm' => false]);
$p28_add('issues_delete_confirm_zero', 'issues-delete', 'user_a', ['identifier' => 'ENG-15', 'confirm' => 0]);
$p28_add('issues_delete_confirm_missing', 'issues-delete', 'user_a', ['identifier' => 'ENG-15']);
$p28_add('issues_delete_confirm_null', 'issues-delete', 'user_a', ['identifier' => 'ENG-15', 'confirm' => null]);
$p28_add('issues_delete_validation_errors', 'issues-delete', 'user_a', ['identifier' => 'nope', 'confirm' => 'maybe']);
$p28_add('issues_delete_trashed_issue', 'issues-delete', 'user_a', ['identifier' => 'ENG-7', 'confirm' => true]);
$p28_add('issues_delete_unknown_issue', 'issues-delete', 'user_a', ['identifier' => 'ENG-99', 'confirm' => true]);
$p28_add('issues_delete_unknown_team', 'issues-delete', 'user_a', ['identifier' => 'ZZZ-1', 'confirm' => true]);
$p28_add('issues_delete_foreign_identifier', 'issues-delete', 'user_a', ['identifier' => 'OPS-1', 'confirm' => true]);
$p28_add('issues_delete_foreign_workspace_slug', 'issues-delete', 'user_a', ['identifier' => 'OPS-1', 'confirm' => true, 'workspace_slug' => $p28_beta]);
$p28_add('issues_delete_explicit_workspace', 'issues-delete', 'user_b', ['identifier' => 'OPS-3', 'confirm' => true, 'workspace_slug' => $p28_beta]);
$p28_add('issues_delete_missing_identifier', 'issues-delete', 'user_a', ['confirm' => true]);

// issues-comment
$p28_add('issues_comment_valid', 'issues-comment', 'user_a', ['identifier' => 'ENG-1', 'body' => "Looks **good**\n\n<b>raw</b> <script>alert(1)</script> @cleo"]);
$p28_add('issues_comment_lowercase_identifier', 'issues-comment', 'user_c', ['identifier' => 'eng-2', 'body' => 'From a member']);
$p28_add('issues_comment_on_archived_issue', 'issues-comment', 'user_a', ['identifier' => 'ENG-6', 'body' => 'Still commentable']);
$p28_add('issues_comment_body_20000', 'issues-comment', 'user_a', ['identifier' => 'ENG-1', 'body' => str_repeat('é', 20000)]);
$p28_add('issues_comment_body_20001', 'issues-comment', 'user_a', ['identifier' => 'ENG-1', 'body' => str_repeat('é', 20001)]);
$p28_add('issues_comment_empty_body', 'issues-comment', 'user_a', ['identifier' => 'ENG-1', 'body' => '']);
$p28_add('issues_comment_blank_body', 'issues-comment', 'user_a', ['identifier' => 'ENG-1', 'body' => "  \n "]);
$p28_add('issues_comment_missing_body', 'issues-comment', 'user_a', ['identifier' => 'ENG-1']);
$p28_add('issues_comment_non_string_body', 'issues-comment', 'user_a', ['identifier' => 'ENG-1', 'body' => 5]);
$p28_add('issues_comment_validation_errors', 'issues-comment', 'user_a', ['identifier' => 'nope', 'body' => str_repeat('x', 20001)]);
$p28_add('issues_comment_trashed_issue', 'issues-comment', 'user_a', ['identifier' => 'ENG-7', 'body' => 'hi']);
$p28_add('issues_comment_unknown_issue', 'issues-comment', 'user_a', ['identifier' => 'ENG-99', 'body' => 'hi']);
$p28_add('issues_comment_unknown_team', 'issues-comment', 'user_a', ['identifier' => 'ZZZ-1', 'body' => 'hi']);
$p28_add('issues_comment_foreign_identifier', 'issues-comment', 'user_a', ['identifier' => 'OPS-1', 'body' => 'hi']);
$p28_add('issues_comment_foreign_workspace_slug', 'issues-comment', 'user_a', ['identifier' => 'OPS-1', 'body' => 'hi', 'workspace_slug' => $p28_beta]);
$p28_add('issues_comment_explicit_workspace', 'issues-comment', 'user_b', ['identifier' => 'OPS-1', 'body' => 'hi', 'workspace_slug' => $p28_beta]);
$p28_add('issues_comment_missing_identifier', 'issues-comment', 'user_a', ['body' => 'hi']);

// labels-ensure
$p28_add('labels_ensure_new', 'labels-ensure', 'user_a', ['team_key' => 'ENG', 'labels' => ['Design', 'QA']]);
$p28_add('labels_ensure_twice', 'labels-ensure', 'user_a', ['team_key' => 'ENG', 'labels' => ['Design', 'QA']]);
$p28_add('labels_ensure_mixed_existing_with_different_case', 'labels-ensure', 'user_c', ['team_key' => 'ENG', 'labels' => ['BUG', 'Fresh', 'BACKEND', 'design']]);
$p28_add('labels_ensure_default_colour', 'labels-ensure', 'user_a', ['team_key' => 'ENG', 'labels' => ['plain']]);
$p28_add('labels_ensure_given_colour', 'labels-ensure', 'user_a', ['team_key' => 'ENG', 'labels' => ['colourful', 'Bug'], 'color' => '#22c55e']);
$p28_add('labels_ensure_short_colour', 'labels-ensure', 'user_a', ['team_key' => 'eng', 'labels' => ['tiny'], 'color' => '#abc']);
$p28_add('labels_ensure_empty_colour', 'labels-ensure', 'user_a', ['team_key' => 'ENG', 'labels' => ['nocolour'], 'color' => '']);
$p28_add('labels_ensure_null_colour', 'labels-ensure', 'user_a', ['team_key' => 'ENG', 'labels' => ['nullcolour'], 'color' => null]);
$p28_add('labels_ensure_trims_and_skips_blanks', 'labels-ensure', 'user_a', ['team_key' => 'ENG', 'labels' => ['  Padded  ', '', '   ', "\t"]]);
$p28_add('labels_ensure_duplicates_in_one_call', 'labels-ensure', 'user_a', ['team_key' => 'ENG', 'labels' => ['dup', 'DUP', ' dup ']]);
$p28_add('labels_ensure_only_blanks', 'labels-ensure', 'user_a', ['team_key' => 'ENG', 'labels' => ['  ']]);
$p28_add('labels_ensure_unicode_case', 'labels-ensure', 'user_a', ['team_key' => 'ENG', 'labels' => ['ÁRBOL', 'árbol']]);
$p28_add('labels_ensure_accent_variant_is_a_500_in_php', 'labels-ensure', 'user_a', ['team_key' => 'ENG', 'labels' => ['Café', 'Cafe']]);
$p28_add('labels_ensure_in_the_other_team_is_independent', 'labels-ensure', 'user_a', ['team_key' => 'NOS', 'labels' => ['Design']]);
$p28_add('labels_ensure_label_of_the_name_64', 'labels-ensure', 'user_a', ['team_key' => 'ENG', 'labels' => [str_repeat('n', 64)]]);
$p28_add('labels_ensure_label_65', 'labels-ensure', 'user_a', ['team_key' => 'ENG', 'labels' => [str_repeat('n', 65)]]);
$p28_add('labels_ensure_unknown_team', 'labels-ensure', 'user_a', ['team_key' => 'ZZZ', 'labels' => ['x']]);
$p28_add('labels_ensure_foreign_team', 'labels-ensure', 'user_a', ['team_key' => 'OPS', 'labels' => ['x']]);
$p28_add('labels_ensure_foreign_workspace_slug', 'labels-ensure', 'user_a', ['team_key' => 'OPS', 'labels' => ['x'], 'workspace_slug' => $p28_beta]);
$p28_add('labels_ensure_explicit_workspace', 'labels-ensure', 'user_b', ['team_key' => 'OPS', 'labels' => ['infra', 'new'], 'workspace_slug' => $p28_beta]);
$p28_add('labels_ensure_missing_team_key', 'labels-ensure', 'user_a', ['labels' => ['x']]);
$p28_add('labels_ensure_missing_labels', 'labels-ensure', 'user_a', ['team_key' => 'ENG']);
$p28_add('labels_ensure_empty_labels', 'labels-ensure', 'user_a', ['team_key' => 'ENG', 'labels' => []]);
$p28_add('labels_ensure_labels_not_an_array', 'labels-ensure', 'user_a', ['team_key' => 'ENG', 'labels' => 'x']);
$p28_add('labels_ensure_non_string_label', 'labels-ensure', 'user_a', ['team_key' => 'ENG', 'labels' => [5, 'ok']]);
$p28_add('labels_ensure_bad_colour', 'labels-ensure', 'user_a', ['team_key' => 'ENG', 'labels' => ['x'], 'color' => 'red']);
$p28_add('labels_ensure_colour_too_long', 'labels-ensure', 'user_a', ['team_key' => 'ENG', 'labels' => ['x'], 'color' => '#1234567890']);
$p28_add('labels_ensure_validation_errors', 'labels-ensure', 'user_a', ['team_key' => str_repeat('k', 17), 'labels' => [str_repeat('n', 65), 7], 'color' => 'nope']);

// What the writes left behind, read back through the read tools.
$p28_add('read_back_started_issue', 'issues-get', 'user_a', ['identifier' => 'ENG-3']);
$p28_add('read_back_stored_branch', 'issues-get', 'user_a', ['identifier' => 'ENG-9']);
$p28_add('read_back_completed_is_not_started', 'issues-get', 'user_a', ['identifier' => 'ENG-5']);
$p28_add('read_back_comments', 'issues-get', 'user_a', ['identifier' => 'ENG-1']);
$p28_add('read_back_archived_by_a_string_zero', 'issues-get', 'user_a', ['identifier' => 'ENG-11']);
$p28_add('read_back_labels', 'labels-list', 'user_a', ['team_key' => 'ENG']);
$p28_add('read_back_labels_of_the_other_team', 'labels-list', 'user_a', ['team_key' => 'NOS']);
$p28_add('read_back_board', 'board-issues', 'user_a', ['team' => 'ENG', 'view' => 'all', 'limit' => 200]);

$p28_entries = mcp_cases($kernel, $p28_users, $p28_cases);
write_fixture($outDir, 'mcp-calls-issues-actions.json', $p28_entries);

DB::rollBack();
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow(Carbon::parse('2026-01-15 12:00:00', 'UTC'));
app()->forgetInstance('current.workspace');
