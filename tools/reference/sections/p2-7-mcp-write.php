<?php

declare(strict_types=1);

/*
 * Phase 2, Task 2.7: the MCP write tools `issues-update`, `issues-transition` and `issues-link`, as PHP
 * answers them, with the rows each call left behind. Output: mcp-calls-issues-write.json.
 *
 * Included by dump-contract.php (see sections/README.md). The world is the one of
 * `p2-6-mcp-read.php` (same steps, same minutes; `tests/support/read_world.rs` builds it on the Rust
 * side) plus what the cases write to, added by `tests/support/write_world.rs` in the same order:
 * milestones, a second team, issues ENG-9 to ENG-16.
 *
 * The cases run in order on that one world, each at its own minute (`at`), and each entry carries
 * `snapshots`: the issue rows, activities, plans and relations of the issues named in its
 * arguments, read back by names (no ids). A case replays the writing cases before it.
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
$p27_savedTick = $tick;
$tick = 0;
Carbon::setTestNow(Carbon::parse('2026-01-15 09:00:00', 'UTC'));

$p27_a = $seedWorkspace('Ada Example', 'p26-ada@example.test', 'Alpha Lab', 'p26-alpha-lab', 'Engineering', 'ENG', 'backend', 'Platform', 'platform', [
    'Set up CI pipeline', 'Write onboarding guide', 'Fix login redirect',
]);
$p27_b = $seedWorkspace('Ben Example', 'p26-ben@example.test', 'Beta Works', 'p26-beta-works', 'Operations', 'OPS', 'infra', 'Rollout', 'rollout', [
    'Provision staging cluster', 'Document runbooks', 'Rotate API credentials',
]);
app()->forgetInstance('current.workspace');
$tick = $p27_savedTick;

// --- What the cases add. Every step has its own minute, the same ones the Rust world uses. ---
$p27_at = static function (string $time): void {
    Carbon::setTestNow(Carbon::parse("2026-01-15 {$time}", 'UTC'));
};
$p27_workspace = $p27_a['workspace'];
$p27_state = static fn (Team $team, string $name): WorkflowState => WorkflowState::query()->withoutGlobalScopes()->where('team_id', $team->id)->where('name', $name)->firstOrFail();

$p27_at('10:00:00');
$p27_user = static function (string $name, string $email): App\Models\User {
    $user = new App\Models\User(['name' => $name, 'email' => $email, 'password' => 'password']);
    $user->forceFill(['email_verified_at' => Carbon::now()])->save();

    return $user;
};
$p27_cleo = $p27_user('Cleo Example', 'p26-cleo@example.test');
WorkspaceMember::create(['workspace_id' => $p27_workspace->id, 'user_id' => $p27_cleo->id, 'role' => 'member', 'joined_at' => Carbon::now()]);
$p27_eve = $p27_user('Eve Example', 'p26-eve@example.test');

$p27_at('10:01:00');
app()->instance('current.workspace', $p27_workspace);
$p27_team = $p27_a['team'];
$p27_frontend = Label::create(['team_id' => $p27_team->id, 'name' => 'frontend', 'color' => '#ef4444', 'description' => 'UI work']);
$p27_bug = Label::create(['team_id' => $p27_team->id, 'name' => 'bug', 'color' => '#f59e0b']);
$p27_backend = Label::query()->withoutGlobalScopes()->where('team_id', $p27_team->id)->where('name', 'backend')->firstOrFail();

$p27_at('10:02:00');
$p27_platform = Project::query()->withoutGlobalScopes()->where('workspace_id', $p27_workspace->id)->where('slug', 'platform')->firstOrFail();
$p27_platform->update(['description' => 'Core 100% platform work']);

$p27_at('10:03:00');
Project::create([
    'workspace_id' => $p27_workspace->id, 'name' => 'Mobile_app', 'slug' => 'mobile',
    'creator_user_id' => $p27_a['user']->id, 'color' => '#a855f7', 'icon' => 'phone',
]);

$p27_at('10:04:00');
$p27_cycle2 = Cycle::create([
    'team_id' => $p27_team->id, 'name' => 'Sprint _two', 'number' => 2, 'description' => 'second sprint',
    'starts_at' => Carbon::parse('2026-01-26 00:00:00', 'UTC'), 'ends_at' => Carbon::parse('2026-02-09 00:00:00', 'UTC'),
]);

$p27_at('10:05:00');
Team::create(['workspace_id' => $p27_workspace->id, 'name' => 'Empty', 'key' => 'EMP', 'color' => '#6366f1', 'issue_counter' => 0]);

// ENG-1 and the two other seeded issues: the details the cases read.
$p27_issue = static fn (int $number): Issue => Issue::query()->withoutGlobalScopes()->where('team_id', $p27_team->id)->where('number', $number)->firstOrFail();
$p27_at('10:10:00');
$p27_eng1 = $p27_issue(1);
$p27_eng1->update([
    'description' => str_repeat("Línea con acentos é y más texto.\n", 130),
    'estimate' => 3,
    'due_date' => '2026-02-01',
    'started_at' => Carbon::parse('2026-01-15 09:30:00', 'UTC'),
]);
$p27_eng1->labels()->attach($p27_frontend->id);
$p27_at('10:11:00');
$p27_eng2 = $p27_issue(2);
$p27_eng2->update(['description' => 'Cover 50%', 'git_branch_name' => '  eng-2/onboarding-guide  ']);
$p27_eng3 = $p27_issue(3);

$p27_new = static function (int $number, array $attrs) use ($p27_team, $p27_workspace, $p27_a, $p27_state): Issue {
    $state = $p27_state($p27_team, $attrs['state']);
    unset($attrs['state']);

    return Issue::create($attrs + [
        'workspace_id' => $p27_workspace->id, 'team_id' => $p27_team->id, 'number' => $number,
        'workflow_state_id' => $state->id, 'creator_user_id' => $p27_a['user']->id,
    ]);
};
$p27_at('10:12:00');
$p27_eng4 = $p27_new(4, ['title' => 'Archived 100% scratch', 'state' => 'Done', 'priority' => 2, 'assignee_user_id' => $p27_eve->id, 'archived_at' => Carbon::now()]);
$p27_at('10:13:00');
$p27_eng5 = $p27_new(5, [
    'title' => 'Child: 100% coverage', 'state' => 'Todo', 'priority' => 2, 'assignee_user_id' => $p27_cleo->id,
    'parent_issue_id' => $p27_eng1->id, 'project_id' => $p27_platform->id, 'cycle_id' => $p27_cycle2->id,
]);
$p27_eng5->labels()->attach($p27_bug->id);
$p27_at('10:14:00');
$p27_eng6 = $p27_new(6, ['title' => 'snake_case rename! Refactor the naming across every UI service module', 'state' => 'Backlog', 'priority' => 4]);
$p27_at('10:15:00');
$p27_eng7 = $p27_new(7, [
    'title' => 'Café menu review', 'description' => 'Menú del día', 'state' => 'In Progress', 'priority' => 2,
    'assignee_user_id' => $p27_a['user']->id,
]);
$p27_at('10:16:00');
$p27_eng8 = $p27_new(8, ['title' => 'Deleted child', 'state' => 'Todo', 'parent_issue_id' => $p27_eng1->id]);
$p27_eng8->delete();
$p27_team->update(['issue_counter' => 8]);

$p27_at('10:17:00');
$p27_relate = static fn (Issue $source, Issue $target, string $type) => IssueRelation::create([
    'source_issue_id' => $source->id, 'target_issue_id' => $target->id, 'type' => $type, 'created_by_user_id' => $p27_a['user']->id,
]);
$p27_relate($p27_eng1, $p27_eng2, 'blocks');
$p27_relate($p27_eng6, $p27_eng1, 'blocks');
$p27_relate($p27_eng1, $p27_eng3, 'related');
$p27_relate($p27_eng3, $p27_eng1, 'related');
$p27_relate($p27_eng7, $p27_eng1, 'related');
$p27_relate($p27_eng1, $p27_eng5, 'duplicate');
$p27_relate($p27_eng1, $p27_eng8, 'blocks');
$p27_relate($p27_eng1, $p27_eng4, 'blocks');

$p27_comment = static fn (Issue $issue, App\Models\User $user, string $body) => Comment::create(['issue_id' => $issue->id, 'user_id' => $user->id, 'body' => $body]);
$p27_at('10:20:00');
$p27_comment($p27_eng1, $p27_a['user'], 'First note');
$p27_at('10:21:00');
$p27_comment($p27_eng1, $p27_cleo, 'Looks <b>good</b> to me, see <a href="https://x.test">the doc</a>');
$p27_at('10:22:00');
$p27_comment($p27_eng5, $p27_a['user'], 'Please take this');
$p27_at('10:23:00');
$p27_comment($p27_eng7, $p27_cleo, '<p>'.str_repeat('palabra ', 60).'</p>');

$p27_at('10:30:00');
$p27_plan = static fn (Issue $issue, int $version, bool $current, string $content) => App\Models\Plan::create([
    'planable_type' => $issue->getMorphClass(), 'planable_id' => $issue->id, 'format' => 'html', 'content' => $content,
    'libs' => ['mermaid', 'chart'], 'version' => $version, 'is_current' => $current, 'created_by_user_id' => $p27_a['user']->id,
]);
$p27_plan($p27_eng1, 1, false, '<p>Old plan</p>');
$p27_at('10:31:00');
$p27_plan($p27_eng1, 2, true, '<h1>Plan</h1>'.str_repeat("<p>Step line</p>\n", 60));

app()->forgetInstance('current.workspace');
$p27_at('12:00:00');

// --- What the cases write to. Rust mirror: tests/support/write_world.rs, same order, same minutes. ---
$p27_at('10:40:00');
$p27_milestone = static fn (App\Modules\Projects\Models\Project $project, string $name, int $sort) => App\Modules\Projects\Models\ProjectMilestone::create(['project_id' => $project->id, 'name' => $name, 'sort_order' => $sort]);
$p27_mobile = Project::query()->withoutGlobalScopes()->where('workspace_id', $p27_workspace->id)->where('slug', 'mobile')->firstOrFail();
$p27_milestone($p27_platform, 'Beta', 1);
$p27_milestone($p27_platform, 'Dup', 2);
$p27_milestone($p27_platform, 'dup', 3);
$p27_milestone($p27_mobile, 'Launch', 0);
$p27_alpha = App\Modules\Projects\Models\ProjectMilestone::query()->where('project_id', $p27_platform->id)->where('name', 'Alpha')->firstOrFail();

$p27_at('10:41:00');
app()->instance('current.workspace', $p27_workspace);
$p27_des = app(App\Modules\Teams\Support\TeamProvisioner::class)->create($p27_workspace, 'Design', 'DES');
app()->forgetInstance('current.workspace');
$p27_at('10:42:00');
$p27_desTodo = $p27_state($p27_des, 'Todo');
Issue::create([
    'workspace_id' => $p27_workspace->id, 'team_id' => $p27_des->id, 'number' => 1, 'title' => 'Design review',
    'workflow_state_id' => $p27_desTodo->id, 'creator_user_id' => $p27_a['user']->id,
]);
$p27_des->update(['issue_counter' => 1]);

$p27_at('10:43:00');
foreach (range(9, 14) as $p27_n) {
    $p27_new($p27_n, ['title' => "Write target {$p27_n}", 'state' => 'Todo']);
}
$p27_at('10:44:00');
$p27_new(15, ['title' => 'Platform work', 'state' => 'Todo', 'project_id' => $p27_platform->id, 'project_milestone_id' => $p27_alpha->id]);
$p27_at('10:45:00');
$p27_eng16 = $p27_new(16, ['title' => 'Labelled and assigned', 'state' => 'Todo', 'assignee_user_id' => $p27_cleo->id, 'parent_issue_id' => $p27_eng1->id]);
$p27_eng16->labels()->attach([$p27_frontend->id, $p27_bug->id]);
$p27_team->update(['issue_counter' => 16]);

app()->forgetInstance('current.workspace');
$p27_start = Carbon::parse('2026-02-01 10:00:00', 'UTC');
Carbon::setTestNow($p27_start);

$p27_users = ['user_a' => $p27_a['user'], 'user_b' => $p27_b['user'], 'user_c' => $p27_cleo];
$p27_beta = 'p26-beta-works';
$p27_alphaSlug = 'p26-alpha-lab';

// --- Reading back, by names. ---
$p27_iso = static fn ($date): ?string => $date === null ? null : Carbon::parse($date)->utc()->format('Y-m-d\TH:i:s\Z');
$p27_blind = static function (mixed $value) use (&$p27_blind): mixed {
    if (! is_array($value)) {
        return $value;
    }
    $out = [];
    foreach ($value as $key => $item) {
        $out[$key] = is_int($item) && is_string($key) && ($key === 'id' || str_ends_with($key, '_id')) ? '<id>' : $p27_blind($item);
    }

    return $out;
};
$p27_name = static fn (string $model, ?int $id, string $column = 'name') => $id === null ? null : $model::query()->withoutGlobalScopes()->where('id', $id)->value($column);
$p27_ident = static function (?int $issueId) use ($p27_name): ?string {
    if ($issueId === null) {
        return null;
    }
    $issue = Issue::query()->withoutGlobalScopes()->find($issueId);

    return $issue === null ? null : $p27_name(Team::class, $issue->team_id, 'key').'-'.$issue->number;
};
$p27_snap = static function (string $identifier) use ($p27_workspace, $p27_iso, $p27_blind, $p27_name, $p27_ident): ?array {
    [$key, $number] = explode('-', $identifier);
    $team = Team::query()->withoutGlobalScopes()->where('workspace_id', $p27_workspace->id)->where('key', $key)->first();
    $issue = $team === null ? null : Issue::query()->withoutGlobalScopes()->where('team_id', $team->id)->where('number', (int) $number)->first();
    if ($issue === null) {
        return null;
    }

    return [
        'identifier' => $identifier,
        'issue' => [
            'title' => $issue->title,
            'description' => $issue->description,
            'state' => $p27_name(WorkflowState::class, $issue->workflow_state_id),
            'priority' => (int) $issue->priority->value,
            'assignee' => $p27_name(App\Models\User::class, $issue->assignee_user_id, 'email'),
            'creator' => $p27_name(App\Models\User::class, $issue->creator_user_id, 'email'),
            'project' => $p27_name(Project::class, $issue->project_id, 'slug'),
            'milestone' => $p27_name(App\Modules\Projects\Models\ProjectMilestone::class, $issue->project_milestone_id),
            'cycle' => $p27_name(Cycle::class, $issue->cycle_id, 'number'),
            'estimate' => $issue->estimate === null ? null : (float) $issue->estimate,
            'due_date' => $issue->due_date?->toDateString(),
            'started_at' => $p27_iso($issue->started_at),
            'completed_at' => $p27_iso($issue->completed_at),
            'canceled_at' => $p27_iso($issue->canceled_at),
            'archived_at' => $p27_iso($issue->archived_at),
            'deleted_at' => $p27_iso($issue->deleted_at),
            'updated_at' => $p27_iso($issue->updated_at),
            'parent' => $p27_ident($issue->parent_issue_id),
            'labels' => DB::table('issue_labels')->join('labels', 'labels.id', '=', 'issue_labels.label_id')
                ->where('issue_labels.issue_id', $issue->id)->orderBy('labels.name')->pluck('labels.name')->all(),
        ],
        'activities' => App\Modules\Issues\Models\IssueActivity::query()->where('issue_id', $issue->id)->orderBy('id')->get()
            ->map(fn ($row): array => [
                'kind' => $row->kind,
                'payload' => $p27_blind($row->payload),
                'actor' => $p27_name(App\Models\User::class, $row->actor_user_id, 'email'),
                'occurred_at' => $p27_iso($row->occurred_at),
            ])->all(),
        'plans' => App\Models\Plan::query()->withoutGlobalScopes()->where('planable_type', $issue->getMorphClass())->where('planable_id', $issue->id)->orderBy('version')->orderBy('id')->get()
            ->map(fn ($plan): array => [
                'version' => (int) $plan->version,
                'is_current' => (bool) $plan->is_current,
                'format' => $plan->format,
                'libs' => $plan->libs,
                'content' => $plan->content,
                'creator' => $p27_name(App\Models\User::class, $plan->created_by_user_id, 'email'),
            ])->all(),
        'relations' => IssueRelation::query()->where(fn ($q) => $q->where('source_issue_id', $issue->id)->orWhere('target_issue_id', $issue->id))->orderBy('id')->get()
            ->map(fn ($row): array => [
                'from' => $p27_ident($row->source_issue_id),
                'to' => $p27_ident($row->target_issue_id),
                'type' => $row->type,
                'creator' => $p27_name(App\Models\User::class, $row->created_by_user_id, 'email'),
                'created_at' => $p27_iso($row->created_at),
            ])->all(),
    ];
};

// Milestone ids in a tool's own error text (`Alpha (id 3)`) are rewritten to their order of appearance.
$p27_ids = static function (string $text): string {
    $seen = [];

    return preg_replace_callback('/\(id (\d+)\)/', static function (array $m) use (&$seen): string {
        $seen[$m[1]] ??= count($seen) + 1;

        return '(id #'.$seen[$m[1]].')';
    }, $text);
};

// --- The cases. ---
$p27_entries = [];
$p27_minute = 0;
$p27_run = static function (string $name, string $tool, string $as, array $arguments) use (&$p27_entries, &$p27_minute, $p27_start, $p27_users, $p27_snap, $p27_ids, $kernel): void {
    Carbon::setTestNow($p27_start->copy()->addMinutes(++$p27_minute));
    $entry = mcp_cases($kernel, $p27_users, [[$name, $tool, $as, $arguments]])[0];
    $entry['at'] = Carbon::now()->utc()->format('Y-m-d\TH:i:s\Z');
    if (is_object($entry['response']) && isset($entry['response']->content[0]->text)) {
        $text = preg_replace('#/plans/\d+/raw#', '/plans/1/raw', $entry['response']->content[0]->text);
        $entry['response']->content[0]->text = ($entry['response']->isError ?? false) ? $p27_ids($text) : $text;
    }
    $snapshots = [];
    foreach (['identifier', 'from', 'to'] as $key) {
        $value = $arguments[$key] ?? null;
        if (is_string($value) && preg_match('/^(ENG|DES)-\d+$/i', trim($value)) === 1 && ! in_array(strtoupper(trim($value)), array_column($snapshots, 'identifier'), true)) {
            $snapshot = $p27_snap(strtoupper(trim($value)));
            if ($snapshot !== null) {
                $snapshots[] = $snapshot;
            }
        }
    }
    $entry['snapshots'] = $snapshots;
    $p27_entries[] = $entry;
};
$p27_update = static fn (string $name, array $arguments, string $as = 'user_a') => $p27_run($name, 'issues-update', $as, $arguments);
$p27_transition = static fn (string $name, array $arguments, string $as = 'user_a') => $p27_run($name, 'issues-transition', $as, $arguments);
$p27_link = static fn (string $name, array $arguments, string $as = 'user_a') => $p27_run($name, 'issues-link', $as, $arguments);
$skip = ['skip_plan' => true];

// issues-update: one field at a time.
$p27_update('issues_update_title', ['identifier' => 'ENG-9', 'title' => 'New title'] + $skip);
$p27_update('issues_update_lowercase_identifier', ['identifier' => 'eng-9', 'title' => 'Lowercase works'] + $skip);
$p27_update('issues_update_description', ['identifier' => 'ENG-9', 'description' => "Line one\n\nLine two"] + $skip);
$p27_update('issues_update_description_null', ['identifier' => 'ENG-9', 'description' => null] + $skip);
$p27_update('issues_update_description_empty', ['identifier' => 'ENG-9', 'description' => ''] + $skip);
$p27_update('issues_update_priority', ['identifier' => 'ENG-9', 'priority' => 2] + $skip);
$p27_update('issues_update_priority_string', ['identifier' => 'ENG-9', 'priority' => '3'] + $skip);
$p27_update('issues_update_priority_blank', ['identifier' => 'ENG-9', 'priority' => ''] + $skip);
$p27_update('issues_update_priority_out_of_range', ['identifier' => 'ENG-9', 'priority' => 5] + $skip);
$p27_update('issues_update_estimate', ['identifier' => 'ENG-9', 'estimate' => 5] + $skip);
$p27_update('issues_update_estimate_string', ['identifier' => 'ENG-9', 'estimate' => '2.5'] + $skip);
$p27_update('issues_update_estimate_null', ['identifier' => 'ENG-9', 'estimate' => null] + $skip);
$p27_update('issues_update_estimate_negative', ['identifier' => 'ENG-9', 'estimate' => -1] + $skip);
$p27_update('issues_update_estimate_blank', ['identifier' => 'ENG-9', 'estimate' => ''] + $skip);
$p27_update('issues_update_due_date', ['identifier' => 'ENG-9', 'due_date' => '2026-03-01'] + $skip);
$p27_update('issues_update_due_date_null', ['identifier' => 'ENG-9', 'due_date' => null] + $skip);
$p27_update('issues_update_due_date_with_a_time', ['identifier' => 'ENG-9', 'due_date' => '2026-03-02 14:30'] + $skip);
$p27_update('issues_update_due_date_tomorrow', ['identifier' => 'ENG-9', 'due_date' => 'tomorrow'] + $skip);
$p27_update('issues_update_due_date_not_a_date', ['identifier' => 'ENG-9', 'due_date' => 'someday'] + $skip);
$p27_update('issues_update_due_date_does_not_exist', ['identifier' => 'ENG-9', 'due_date' => '2026-02-30'] + $skip);
$p27_update('issues_update_due_date_blank', ['identifier' => 'ENG-9', 'due_date' => ''] + $skip);
$p27_update('issues_update_title_with_a_blank_title', ['identifier' => 'ENG-9', 'title' => '   '] + $skip);
$p27_update('issues_update_title_null', ['identifier' => 'ENG-9', 'title' => null] + $skip);
$p27_update('issues_update_title_255', ['identifier' => 'ENG-9', 'title' => str_repeat('t', 255)] + $skip);
$p27_update('issues_update_title_256_is_a_500_in_php', ['identifier' => 'ENG-9', 'title' => str_repeat('t', 256)] + $skip);
$p27_update('issues_update_title_501_is_refused', ['identifier' => 'ENG-9', 'title' => str_repeat('t', 501)] + $skip);
$p27_update('issues_update_no_fields', ['identifier' => 'ENG-9'] + $skip);
$p27_update('issues_update_same_value_again', ['identifier' => 'ENG-9', 'priority' => 3, 'title' => str_repeat('t', 255)] + $skip);

// State.
$p27_update('issues_update_state_started', ['identifier' => 'ENG-10', 'state' => 'in progress'] + $skip);
$p27_update('issues_update_state_completed', ['identifier' => 'ENG-10', 'state' => 'DONE'] + $skip);
$p27_update('issues_update_state_back_to_started_keeps_the_stamp', ['identifier' => 'ENG-10', 'state' => 'In Progress'] + $skip);
$p27_update('issues_update_state_canceled', ['identifier' => 'ENG-10', 'state' => 'Canceled'] + $skip);
$p27_update('issues_update_state_unstarted', ['identifier' => 'ENG-10', 'state' => 'Todo'] + $skip);
$p27_update('issues_update_state_same_again', ['identifier' => 'ENG-10', 'state' => 'Todo'] + $skip);
$p27_update('issues_update_state_triage', ['identifier' => 'ENG-10', 'state' => 'Triage'] + $skip);
$p27_update('issues_update_state_null', ['identifier' => 'ENG-10', 'state' => null] + $skip);
$p27_update('issues_update_state_empty', ['identifier' => 'ENG-10', 'state' => ''] + $skip);
$p27_update('issues_update_state_unknown', ['identifier' => 'ENG-10', 'state' => 'Nowhere'] + $skip);
$p27_update('issues_update_state_too_long', ['identifier' => 'ENG-10', 'state' => str_repeat('s', 65)] + $skip);

// Assignee.
$p27_update('issues_update_assignee_me', ['identifier' => 'ENG-11', 'assignee' => 'me'] + $skip);
$p27_update('issues_update_assignee_email', ['identifier' => 'ENG-11', 'assignee' => 'P26-Cleo@example.test'] + $skip);
$p27_update('issues_update_assignee_null', ['identifier' => 'ENG-11', 'assignee' => null] + $skip);
$p27_update('issues_update_assignee_blank', ['identifier' => 'ENG-16', 'assignee' => '  '] + $skip);
$p27_update('issues_update_assignee_not_a_member', ['identifier' => 'ENG-11', 'assignee' => 'p26-eve@example.test'] + $skip);
$p27_update('issues_update_assignee_unknown_email', ['identifier' => 'ENG-11', 'assignee' => 'nobody@example.test'] + $skip);
$p27_update('issues_update_assignee_zero', ['identifier' => 'ENG-11', 'assignee' => '0'] + $skip);
$p27_update('issues_update_assignee_of_another_workspace', ['identifier' => 'ENG-11', 'assignee' => 'p26-ben@example.test'] + $skip);
$p27_update('issues_update_assignee_as_member', ['identifier' => 'ENG-11', 'assignee' => 'me'] + $skip, 'user_c');

// Parent.
$p27_update('issues_update_parent_set', ['identifier' => 'ENG-12', 'parent' => 'ENG-1'] + $skip);
$p27_update('issues_update_parent_lowercase', ['identifier' => 'ENG-12', 'parent' => 'eng-2'] + $skip);
$p27_update('issues_update_parent_clear', ['identifier' => 'ENG-12', 'parent' => null] + $skip);
$p27_update('issues_update_parent_clear_blank', ['identifier' => 'ENG-16', 'parent' => ''] + $skip);
$p27_update('issues_update_parent_itself', ['identifier' => 'ENG-12', 'parent' => 'ENG-12'] + $skip);
$p27_update('issues_update_parent_in_another_workspace', ['identifier' => 'ENG-12', 'parent' => 'OPS-1'] + $skip);
$p27_update('issues_update_parent_unknown', ['identifier' => 'ENG-12', 'parent' => 'ENG-99'] + $skip);
$p27_update('issues_update_parent_deleted', ['identifier' => 'ENG-12', 'parent' => 'ENG-8'] + $skip);
$p27_update('issues_update_parent_malformed', ['identifier' => 'ENG-12', 'parent' => 'not a ref'] + $skip);
$p27_update('issues_update_parent_in_another_team', ['identifier' => 'ENG-12', 'parent' => 'DES-1'] + $skip);

// Project, cycle, milestone.
$p27_update('issues_update_project_set', ['identifier' => 'ENG-13', 'project_slug' => 'platform'] + $skip);
$p27_update('issues_update_project_unknown_slug_clears', ['identifier' => 'ENG-13', 'project_slug' => 'nope'] + $skip);
$p27_update('issues_update_project_set_again', ['identifier' => 'ENG-13', 'project_slug' => 'platform'] + $skip);
$p27_update('issues_update_project_of_another_workspace_clears', ['identifier' => 'ENG-13', 'project_slug' => 'rollout'] + $skip);
$p27_update('issues_update_project_null', ['identifier' => 'ENG-13', 'project_slug' => null] + $skip);
$p27_update('issues_update_project_change_drops_the_milestone', ['identifier' => 'ENG-15', 'project_slug' => 'mobile'] + $skip);
$p27_update('issues_update_project_and_milestone_in_one_call', ['identifier' => 'ENG-15', 'project_slug' => 'platform', 'milestone' => 'beta'] + $skip);
$p27_update('issues_update_milestone_of_another_project', ['identifier' => 'ENG-15', 'milestone' => 'Launch', 'title' => 'must not be saved'] + $skip);
$p27_update('issues_update_milestone_ambiguous', ['identifier' => 'ENG-15', 'milestone' => 'DUP'] + $skip);
$p27_update('issues_update_milestone_unknown', ['identifier' => 'ENG-15', 'milestone' => 'Gamma'] + $skip);
$p27_update('issues_update_milestone_without_a_project', ['identifier' => 'ENG-14', 'milestone' => 'Alpha'] + $skip);
$p27_update('issues_update_milestone_by_name', ['identifier' => 'ENG-15', 'milestone' => 'alpha'] + $skip);
$p27_update('issues_update_milestone_same_again', ['identifier' => 'ENG-15', 'milestone' => 'Alpha'] + $skip);
$p27_update('issues_update_milestone_null', ['identifier' => 'ENG-15', 'milestone' => null] + $skip);
$p27_update('issues_update_milestone_blank', ['identifier' => 'ENG-15', 'milestone' => '  '] + $skip);
$p27_update('issues_update_cycle_set', ['identifier' => 'ENG-13', 'cycle_number' => 2] + $skip);
$p27_update('issues_update_cycle_unknown_number_clears', ['identifier' => 'ENG-13', 'cycle_number' => 99] + $skip);
$p27_update('issues_update_cycle_set_by_string', ['identifier' => 'ENG-13', 'cycle_number' => '1'] + $skip);
$p27_update('issues_update_cycle_null', ['identifier' => 'ENG-13', 'cycle_number' => null] + $skip);
$p27_update('issues_update_cycle_zero', ['identifier' => 'ENG-13', 'cycle_number' => 0] + $skip);

// Labels.
$p27_update('issues_update_labels', ['identifier' => 'ENG-14', 'labels' => ['frontend', 'Bug', 'nope', 'bug', ' ']] + $skip);
$p27_update('issues_update_labels_replace', ['identifier' => 'ENG-14', 'labels' => ['backend']] + $skip);
$p27_update('issues_update_labels_only_unknown', ['identifier' => 'ENG-14', 'labels' => ['typo-label']] + $skip);
$p27_update('issues_update_labels_empty_clears', ['identifier' => 'ENG-16', 'labels' => []] + $skip);
$p27_update('issues_update_labels_of_another_workspace', ['identifier' => 'ENG-14', 'labels' => ['infra']] + $skip);
$p27_update('issues_update_labels_not_a_list', ['identifier' => 'ENG-14', 'labels' => 'backend'] + $skip);
$p27_update('issues_update_labels_too_long', ['identifier' => 'ENG-14', 'labels' => [str_repeat('l', 65)]] + $skip);

// Several fields at once.
$p27_update('issues_update_many_fields', [
    'identifier' => 'ENG-14', 'title' => 'Everything at once', 'description' => 'All of it', 'state' => 'Done', 'priority' => 1,
    'assignee' => 'me', 'estimate' => 3, 'due_date' => '2026-04-01', 'labels' => ['bug', 'frontend'], 'cycle_number' => 2,
    'project_slug' => 'platform', 'milestone' => 'Alpha', 'parent' => 'ENG-1',
] + $skip);

// Plans.
$p27_update('issues_update_plan_required', ['identifier' => 'ENG-9', 'title' => 'no plan']);
$p27_update('issues_update_plan_empty_content', ['identifier' => 'ENG-9', 'plan_content' => '']);
$p27_update('issues_update_plan_md', ['identifier' => 'ENG-9', 'plan_content' => '# Plan v1']);
$p27_update('issues_update_plan_html_with_libs_demotes_the_previous', ['identifier' => 'ENG-9', 'plan_content' => '<pre class="mermaid">graph TD; A-->B</pre>', 'plan_format' => 'html', 'plan_libs' => ['mermaid', 'chart', 'mermaid']]);
$p27_update('issues_update_plan_with_other_fields', ['identifier' => 'ENG-9', 'state' => 'In Progress', 'priority' => 1, 'plan_content' => 'v3 body', 'plan_format' => 'md']);
$p27_update('issues_update_plan_and_skip_plan_stores_the_plan', ['identifier' => 'ENG-9', 'plan_content' => 'v4 body', 'skip_plan' => true]);
$p27_update('issues_update_plan_libs_with_md', ['identifier' => 'ENG-9', 'plan_content' => 'x', 'plan_format' => 'md', 'plan_libs' => ['mermaid']]);
$p27_update('issues_update_plan_libs_without_a_format', ['identifier' => 'ENG-9', 'plan_content' => 'x', 'plan_libs' => ['mermaid']]);
$p27_update('issues_update_plan_libs_unknown_library', ['identifier' => 'ENG-9', 'plan_content' => 'x', 'plan_format' => 'html', 'plan_libs' => ['d3']]);
$p27_update('issues_update_plan_format_invalid', ['identifier' => 'ENG-9', 'plan_content' => 'x', 'plan_format' => 'pdf']);
$p27_update('issues_update_plan_libs_empty_list', ['identifier' => 'ENG-10', 'plan_content' => '<p>no libs</p>', 'plan_format' => 'html', 'plan_libs' => []]);
$p27_update('issues_update_plan_failing_title_saves_no_plan', ['identifier' => 'ENG-10', 'plan_content' => 'lost', 'title' => str_repeat('t', 501)]);

// Which issue.
$p27_update('issues_update_unknown_issue', ['identifier' => 'ENG-99'] + $skip);
$p27_update('issues_update_unknown_team', ['identifier' => 'ZZZ-1'] + $skip);
$p27_update('issues_update_deleted_issue', ['identifier' => 'ENG-8', 'title' => 'ghost'] + $skip);
$p27_update('issues_update_archived_issue', ['identifier' => 'ENG-4', 'title' => 'archived but writable'] + $skip);
$p27_update('issues_update_identifier_of_another_workspace', ['identifier' => 'OPS-1', 'title' => 'not mine'] + $skip);
$p27_update('issues_update_foreign_workspace_slug', ['identifier' => 'OPS-1', 'title' => 'not mine', 'workspace_slug' => $p27_beta] + $skip);
$p27_update('issues_update_explicit_workspace_slug', ['identifier' => 'ENG-9', 'title' => 'explicit slug', 'workspace_slug' => $p27_alphaSlug] + $skip);
$p27_update('issues_update_as_user_b_in_workspace_b', ['identifier' => 'OPS-1', 'state' => 'Done', 'workspace_slug' => $p27_beta] + $skip, 'user_b');
$p27_update('issues_update_missing_identifier', ['title' => 'x'] + $skip);
$p27_update('issues_update_invalid_identifier', ['identifier' => 'ENG', 'title' => 'x'] + $skip);
$p27_update('issues_update_validation_errors', [
    'identifier' => 'bad', 'title' => 'fine', 'priority' => 9, 'estimate' => -1, 'cycle_number' => 0,
    'due_date' => 'x', 'labels' => 'y', 'plan_format' => 'pdf', 'skip_plan' => 'maybe', 'state' => str_repeat('s', 65),
]);

// issues-transition.
$p27_transition('issues_transition_to_started', ['identifier' => 'ENG-9', 'to' => 'in progress']);
$p27_transition('issues_transition_to_completed', ['identifier' => 'ENG-9', 'to' => 'Done']);
$p27_transition('issues_transition_to_canceled', ['identifier' => 'ENG-9', 'to' => 'canceled']);
$p27_transition('issues_transition_to_unstarted', ['identifier' => 'ENG-9', 'to' => 'TODO']);
$p27_transition('issues_transition_to_backlog', ['identifier' => 'ENG-9', 'to' => 'Backlog']);
$p27_transition('issues_transition_to_triage', ['identifier' => 'ENG-9', 'to' => 'Triage']);
$p27_transition('issues_transition_to_the_same_state', ['identifier' => 'ENG-9', 'to' => 'Triage']);
$p27_transition('issues_transition_started_twice_keeps_the_first_stamp', ['identifier' => 'ENG-9', 'to' => 'In Progress']);
$p27_transition('issues_transition_lowercase_identifier', ['identifier' => 'eng-10', 'to' => 'Done']);
$p27_transition('issues_transition_archived_issue', ['identifier' => 'ENG-4', 'to' => 'Todo']);
$p27_transition('issues_transition_unknown_state', ['identifier' => 'ENG-9', 'to' => 'Nowhere']);
$p27_transition('issues_transition_unknown_state_and_unknown_issue', ['identifier' => 'ENG-99', 'to' => 'Nowhere']);
$p27_transition('issues_transition_unknown_issue', ['identifier' => 'ENG-99', 'to' => 'Done']);
$p27_transition('issues_transition_unknown_team', ['identifier' => 'ZZZ-1', 'to' => 'Done']);
$p27_transition('issues_transition_deleted_issue', ['identifier' => 'ENG-8', 'to' => 'Done']);
$p27_transition('issues_transition_identifier_of_another_workspace', ['identifier' => 'OPS-1', 'to' => 'Done']);
$p27_transition('issues_transition_foreign_workspace_slug', ['identifier' => 'OPS-1', 'to' => 'Done', 'workspace_slug' => $p27_beta]);
$p27_transition('issues_transition_explicit_workspace_slug', ['identifier' => 'ENG-11', 'to' => 'Done', 'workspace_slug' => $p27_alphaSlug]);
$p27_transition('issues_transition_in_workspace_b', ['identifier' => 'OPS-2', 'to' => 'Done', 'workspace_slug' => $p27_beta], 'user_b');
$p27_transition('issues_transition_as_member', ['identifier' => 'ENG-12', 'to' => 'Done'], 'user_c');
$p27_transition('issues_transition_missing_to', ['identifier' => 'ENG-9']);
$p27_transition('issues_transition_to_too_long', ['identifier' => 'ENG-9', 'to' => str_repeat('s', 65)]);
$p27_transition('issues_transition_validation_errors', ['identifier' => 'bad', 'to' => '']);

// issues-link.
$p27_link('issues_link_blocks', ['from' => 'ENG-9', 'to' => 'ENG-10', 'type' => 'blocks']);
$p27_link('issues_link_blocks_again_is_refused', ['from' => 'ENG-9', 'to' => 'ENG-10', 'type' => 'blocks']);
$p27_link('issues_link_blocks_in_the_reverse_direction', ['from' => 'ENG-10', 'to' => 'ENG-9', 'type' => 'blocks']);
$p27_link('issues_link_related', ['from' => 'ENG-9', 'to' => 'ENG-11', 'type' => 'related']);
$p27_link('issues_link_related_in_the_reverse_direction_is_refused', ['from' => 'ENG-11', 'to' => 'ENG-9', 'type' => 'related']);
$p27_link('issues_link_duplicate', ['from' => 'ENG-9', 'to' => 'ENG-12', 'type' => 'duplicate']);
$p27_link('issues_link_duplicate_in_the_reverse_direction', ['from' => 'ENG-12', 'to' => 'ENG-9', 'type' => 'duplicate']);
$p27_link('issues_link_two_types_between_the_same_issues', ['from' => 'ENG-9', 'to' => 'ENG-12', 'type' => 'blocks']);
$p27_link('issues_link_lowercase_identifiers', ['from' => 'eng-13', 'to' => 'eng-14', 'type' => 'blocks']);
$p27_link('issues_link_with_an_issue_that_has_relations', ['from' => 'ENG-1', 'to' => 'ENG-9', 'type' => 'related']);
$p27_link('issues_link_across_teams', ['from' => 'ENG-9', 'to' => 'DES-1', 'type' => 'blocks']);
$p27_link('issues_link_remove_explicit_false', ['from' => 'ENG-9', 'to' => 'DES-1', 'type' => 'blocks', 'remove' => false]);
$p27_link('issues_link_remove', ['from' => 'ENG-9', 'to' => 'DES-1', 'type' => 'blocks', 'remove' => true]);
$p27_link('issues_link_remove_related_from_the_far_end', ['from' => 'ENG-11', 'to' => 'ENG-9', 'type' => 'related', 'remove' => true]);
$p27_link('issues_link_remove_a_missing_edge', ['from' => 'ENG-9', 'to' => 'ENG-14', 'type' => 'blocks', 'remove' => true]);
$p27_link('issues_link_remove_blocks_does_not_look_at_the_reverse', ['from' => 'ENG-10', 'to' => 'ENG-9', 'type' => 'blocks', 'remove' => true]);
$p27_link('issues_link_remove_the_wrong_type', ['from' => 'ENG-9', 'to' => 'ENG-12', 'type' => 'related', 'remove' => true]);
$p27_link('issues_link_self', ['from' => 'ENG-9', 'to' => 'ENG-9', 'type' => 'blocks']);
$p27_link('issues_link_self_lowercase_and_padded', ['from' => 'eng-09', 'to' => 'ENG-9', 'type' => 'related']);
$p27_link('issues_link_target_of_another_workspace', ['from' => 'ENG-9', 'to' => 'OPS-1', 'type' => 'blocks']);
$p27_link('issues_link_source_of_another_workspace', ['from' => 'OPS-1', 'to' => 'ENG-9', 'type' => 'blocks']);
$p27_link('issues_link_unknown_target', ['from' => 'ENG-9', 'to' => 'ENG-99', 'type' => 'blocks']);
$p27_link('issues_link_unknown_source', ['from' => 'ENG-99', 'to' => 'ENG-9', 'type' => 'blocks']);
$p27_link('issues_link_unknown_team', ['from' => 'ENG-9', 'to' => 'ZZZ-1', 'type' => 'blocks']);
$p27_link('issues_link_deleted_target', ['from' => 'ENG-9', 'to' => 'ENG-8', 'type' => 'blocks']);
$p27_link('issues_link_deleted_source', ['from' => 'ENG-8', 'to' => 'ENG-9', 'type' => 'blocks']);
$p27_link('issues_link_remove_with_a_deleted_target', ['from' => 'ENG-1', 'to' => 'ENG-8', 'type' => 'blocks', 'remove' => true]);
$p27_link('issues_link_archived_issues', ['from' => 'ENG-4', 'to' => 'ENG-9', 'type' => 'duplicate']);
$p27_link('issues_link_foreign_workspace_slug', ['from' => 'OPS-1', 'to' => 'OPS-2', 'type' => 'blocks', 'workspace_slug' => $p27_beta]);
$p27_link('issues_link_in_workspace_b', ['from' => 'OPS-1', 'to' => 'OPS-2', 'type' => 'blocks', 'workspace_slug' => $p27_beta], 'user_b');
$p27_link('issues_link_explicit_workspace_slug', ['from' => 'ENG-13', 'to' => 'ENG-9', 'type' => 'related', 'workspace_slug' => $p27_alphaSlug]);
$p27_link('issues_link_as_member', ['from' => 'ENG-14', 'to' => 'ENG-9', 'type' => 'related'], 'user_c');
$p27_link('issues_link_unknown_type', ['from' => 'ENG-9', 'to' => 'ENG-10', 'type' => 'parent']);
$p27_link('issues_link_malformed_identifiers', ['from' => 'ENG', 'to' => '9', 'type' => 'blocks']);
$p27_link('issues_link_missing_fields', []);
$p27_link('issues_link_remove_not_a_boolean', ['from' => 'ENG-9', 'to' => 'ENG-10', 'type' => 'blocks', 'remove' => 'yes']);
$p27_link('issues_link_remove_as_a_string_one', ['from' => 'ENG-9', 'to' => 'ENG-12', 'type' => 'duplicate', 'remove' => '1']);

write_fixture($outDir, 'mcp-calls-issues-write.json', $p27_entries);

DB::rollBack();
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow(Carbon::parse('2026-01-15 12:00:00', 'UTC'));
app()->forgetInstance('current.workspace');
