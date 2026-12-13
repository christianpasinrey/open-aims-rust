<?php

declare(strict_types=1);

/*
 * Phase 5, Task 5.2 (D101): what PHP's Telegram formatters, its batch message builder and the PHP
 * string helpers they lean on answer for fixed inputs. Output: `telegram-format.json`, every case
 * with its inputs beside its output, so the Rust test (tests/telegram_format.rs) feeds the same
 * inputs to the pure functions of `src/modules/telegram/` and compares byte for byte.
 *
 * Activities and comments are built in memory with their relations set (nothing is saved: the
 * Telegram observers never run); only the issue and the project are real rows, because
 * `Issue::identifier()` reads the team. Synthetic data only; ids never reach the fixture.
 */

use App\Models\TelegramPendingEvent;
use App\Models\User;
use App\Modules\Issues\Models\Comment;
use App\Modules\Issues\Models\IssueActivity;
use App\Modules\Issues\Support\CommentTelegramFormatter;
use App\Modules\Issues\Support\IssueActivityTelegramFormatter;
use App\Modules\Projects\Models\ProjectActivity;
use App\Modules\Projects\Support\ProjectActivityTelegramFormatter;
use App\Support\Telegram\TelegramBatchMessage;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Str;

DB::beginTransaction();
Carbon::setTestNow(Carbon::parse('2026-04-02 09:00:00', 'UTC'));

$p52_seed = $seedWorkspace('Tina Telegram', 'tina@telegram.test', 'Telegram Lab', 'p52-telegram-lab', 'Feed', 'TGM', 'feed', 'Feed Port', 'feed-port', [
    'Ship the feed port', 'Second feed issue', 'Third feed issue',
]);
$p52_issue = App\Modules\Issues\Models\Issue::query()
    ->where('team_id', $p52_seed['team']->id)
    ->where('number', 1)
    ->firstOrFail();
$p52_project = App\Modules\Projects\Models\Project::query()->where('slug', 'feed-port')->firstOrFail();

$p52_actor = static fn (?string $name): ?User => $name === null ? null : (new User)->forceFill(['name' => $name]);

$p52_titles = ['Ship the feed port', 'Fix <b>bold</b> & \'single\' "double"'];
$p52_actors = ['Abel Actor', null, 'O\'Brien <i>x</i>'];

// 1. Issue activities: every kind PHP words, each with a full payload, an empty one and odd values.
$p52_issue_cases = [
    ['created', null],
    ['created', []],
    ['status_changed', ['from' => ['id' => 1, 'name' => 'Todo'], 'to' => ['id' => 2, 'name' => 'In Progress']]],
    ['status_changed', ['from' => null, 'to' => ['name' => 'Done <x>']]],
    ['status_changed', ['from' => 'Todo', 'to' => 7]],
    ['status_changed', []],
    ['status_changed', ['to' => ['name' => 'Done'], 'auto' => true, 'reason' => 'pr_merged']],
    ['assigned', ['user_id' => 5, 'user_name' => 'Ana & Co']],
    ['assigned', ['user_id' => 5]],
    ['assigned', ['user_name' => 42]],
    ['assigned', ['user_name' => true]],
    ['assigned', ['user_name' => false]],
    ['assigned', ['user_name' => 1.5]],
    ['assigned', ['user_name' => 2.0]],
    ['unassigned', []],
    ['priority_changed', ['from' => 1, 'to' => 3, 'from_label' => 'Urgente', 'to_label' => 'Media']],
    ['priority_changed', ['from_label' => null, 'to_label' => 'Alta']],
    ['priority_changed', []],
    ['title_changed', ['from' => 'a', 'to' => 'b']],
    ['description_changed', []],
    ['project_set', ['project_id' => 1, 'project_name' => 'Feed <Port>']],
    ['project_set', []],
    ['project_unset', []],
    ['cycle_set', ['cycle_name' => 'Cycle 1']],
    ['cycle_set', []],
    ['cycle_unset', []],
    ['milestone_set', ['milestone_name' => 'Alpha']],
    ['milestone_set', []],
    ['milestone_unset', []],
    ['due_date_changed', ['from' => '2026-04-01', 'to' => '2026-04-09']],
    ['due_date_changed', ['from' => null, 'to' => '2026-04-09']],
    ['due_date_changed', ['from' => '2026-04-01', 'to' => null]],
    ['estimate_changed', ['from' => 1, 'to' => 2.5]],
    ['estimate_changed', ['from' => null, 'to' => 3]],
    ['estimate_changed', ['from' => '1.50', 'to' => '0.125']],
    ['estimate_changed', ['from' => 0, 'to' => 1000.005]],
    ['estimate_changed', ['from' => 0.005, 'to' => 2.675]],
    ['estimate_changed', ['from' => -0.001, 'to' => 12345.6789]],
    ['estimate_changed', ['from' => 'abc', 'to' => true]],
    ['label_added', ['label_id' => 1, 'label_name' => 'backend']],
    ['label_added', []],
    ['label_removed', ['label_name' => 'back&end']],
    ['label_removed', []],
    ['archived', []],
    ['unarchived', []],
    ['branch_linked', ['branch' => 'main']],
    ['branch_merged', []],
    ['pull_request_linked', []],
    ['restored', []],
    ['', []],
];
$p52_issues = [];
foreach ($p52_issue_cases as $index => [$kind, $payload]) {
    $title = $p52_titles[$index % count($p52_titles)];
    $actor = $p52_actors[$index % count($p52_actors)];
    $p52_issue->title = $title;
    $activity = (new IssueActivity)->forceFill(['kind' => $kind, 'payload' => $payload]);
    $activity->setRelation('issue', $p52_issue);
    $activity->setRelation('actor', $p52_actor($actor));
    $p52_issues[] = [
        'kind' => $kind,
        'payload' => $payload,
        'identifier' => $p52_issue->identifier(),
        'title' => $title,
        'url' => url('/issues/'.$p52_issue->identifier()),
        'actor' => $actor,
        'output' => IssueActivityTelegramFormatter::format($activity),
    ];
}

// 2. Project activities.
$p52_project_cases = [
    ['created', null],
    ['state_changed', ['from' => 'planned', 'to' => 'started']],
    ['state_changed', ['from' => 'backlog', 'to' => 'nonsense']],
    ['state_changed', ['from' => null, 'to' => 'completed']],
    ['state_changed', ['from' => 3, 'to' => ['x']]],
    ['state_changed', ['from' => 'paused', 'to' => 'canceled']],
    ['state_changed', []],
    ['priority_changed', ['from_label' => 'Baja', 'to_label' => 'Alta']],
    ['priority_changed', []],
    ['name_changed', ['from' => 'a', 'to' => 'b']],
    ['description_changed', []],
    ['lead_set', ['user_id' => 3, 'user_name' => 'Lea <Lead>']],
    ['lead_set', []],
    ['lead_set', ['user_name' => 9]],
    ['lead_unset', []],
    ['start_date_changed', ['from' => null, 'to' => '2026-05-01']],
    ['start_date_changed', []],
    ['target_date_changed', ['from' => '2026-05-01', 'to' => null]],
    ['milestone_added', ['milestone_name' => 'Alpha']],
    ['milestone_added', []],
    ['milestone_updated', ['milestone_name' => 'Alpha & Beta']],
    ['milestone_completed', ['milestone_name' => 'Alpha']],
    ['milestone_reopened', ['milestone_name' => 'Alpha']],
    ['member_added', ['user_name' => 'Mia']],
    ['member_added', []],
    ['member_removed', ['user_name' => 'Mia']],
    ['label_added', ['label_name' => 'infra']],
    ['label_removed', ['label_name' => 'infra']],
    ['label_removed', []],
    ['trashed', []],
    ['restored', []],
    ['branch_linked', []],
    ['pull_request_linked', []],
    ['force_deleted', []],
];
$p52_project_names = ['Feed Port', 'Port <script>alert(\'x\')</script> & co'];
$p52_projects = [];
foreach ($p52_project_cases as $index => [$kind, $payload]) {
    $name = $p52_project_names[$index % count($p52_project_names)];
    $actor = $p52_actors[$index % count($p52_actors)];
    $p52_project->name = $name;
    $activity = (new ProjectActivity)->forceFill(['kind' => $kind, 'payload' => $payload]);
    $activity->setRelation('project', $p52_project);
    $activity->setRelation('actor', $p52_actor($actor));
    $p52_projects[] = [
        'kind' => $kind,
        'payload' => $payload,
        'name' => $name,
        'url' => url('/projects/'.$p52_project->slug),
        'actor' => $actor,
        'output' => ProjectActivityTelegramFormatter::format($activity),
    ];
}

// 3. Comments: `e(Str::limit(trim(strip_tags($body)), 280))`.
$p52_bodies = [
    'A plain comment.',
    '<p>Hello <strong>world</strong></p>',
    "  \n\t padded \r\n ",
    '<p>Tom & Jerry\'s "plan" <3 and 1 < 2 > 0</p>',
    'a < b and c > d',
    'x <b y',
    'tag with <a href="https://example.test/?a=1&b=2" title="a > b">quoted gt</a> end',
    "tag with <a title='it > that'>single quoted</a> end",
    'before <!-- a comment > still --> after',
    'before <!doctype html> after',
    'php <?php echo 1; ?> gone',
    'unclosed <b at the end',
    'a<br/>b<br />c',
    '<script>alert(1)</script>text<style>p{}</style>',
    'entities &amp; &lt;kept&gt; as they are',
    'lone > and "quotes" outside',
    '<<b>>double<</b>>',
    '< b>space after lt</b>',
    '<1>digit tag',
    '</>empty close',
    '',
    '<p></p>',
    str_repeat('a', 280),
    str_repeat('a', 281),
    str_repeat('a', 279).' b',
    str_repeat('word ', 80),
    str_repeat('日本語', 60),
    str_repeat('日本語', 47),
    str_repeat('a', 279).'日',
    str_repeat('a', 278).'日',
    str_repeat('😀', 150),
    str_repeat('😀', 140),
    str_repeat('é', 300),
    str_repeat('e'."\u{0301}", 200),
    str_repeat('ｱ', 300),
    str_repeat('한', 150),
    str_repeat('a', 276)."   \n tail that is cut",
    '<p>'.str_repeat('<b>x</b> & ', 60).'</p>',
    str_repeat('ab&', 100),
];
$p52_comments = [];
foreach ($p52_bodies as $index => $body) {
    $title = $p52_titles[$index % count($p52_titles)];
    $author = $p52_actors[$index % count($p52_actors)];
    $isReply = $index % 3 === 1;
    $p52_issue->title = $title;
    $comment = (new Comment)->forceFill(['body' => $body, 'parent_comment_id' => $isReply ? 1 : null]);
    $comment->setRelation('issue', $p52_issue);
    $comment->setRelation('user', $p52_actor($author));
    $p52_comments[] = [
        'body' => $body,
        'is_reply' => $isReply,
        'identifier' => $p52_issue->identifier(),
        'title' => $title,
        'url' => url('/issues/'.$p52_issue->identifier()),
        'author' => $author,
        'stripped' => strip_tags($body),
        'excerpt' => Str::limit(trim(strip_tags($body)), 280),
        'output' => CommentTelegramFormatter::format($comment),
    ];
}

// 4. Batch messages.
$p52_event = static fn (string $html, ?string $mention = null): TelegramPendingEvent => (new TelegramPendingEvent)->forceFill(['html' => $html, 'mention' => $mention]);
$p52_batch_cases = [
    ['Engineering', []],
    ['Engineering', [['🆕 <b>ENG-1</b> — Bug', null]]],
    ['Engineering', [['👤 <b>ENG-1</b> — Bug', '@ana']]],
    ['Engineering', [['👤 <b>ENG-1</b> — Bug', '']]],
    ['Engineering', [['🆕 <b>ENG-1</b> — Bug', null], ['👤 <b>ENG-2</b> — Task', '@ana']]],
    ['A & B <x> \'q\'', [['a', null], ['b', null]]],
    [null, [['a', null], ['b', '@x']]],
    ['Engineering', array_map(static fn (int $n): array => [str_repeat("line-{$n} ", 20), $n % 7 === 0 ? '@ana' : null], range(1, 60))],
    ['Engineering', array_map(static fn (int $n): array => [str_repeat('日本😀', 250), null], range(1, 9))],
    ['Engineering', [[str_repeat('x', 4064), null], ['y', null]]],
    ['Engineering', [[str_repeat('x', 4065), null], ['y', null]]],
    ['Engineering', [['y', null], [str_repeat('x', 4096), null], ['z', null]]],
    // The boundary: the header without a workspace name is 23 characters, plus the blank line.
    [null, [[str_repeat('x', 4071), null], ['y', null]]],
    [null, [[str_repeat('x', 4072), null], ['y', null]]],
    [null, [['y', null], [str_repeat('日', 4068), null], ['z', null]]],
    [null, [['y', null], [str_repeat('日', 4069), null], ['z', null]]],
];
$p52_batches = [];
foreach ($p52_batch_cases as [$workspace, $events]) {
    $p52_batches[] = [
        'workspace' => $workspace,
        'events' => array_map(static fn (array $e): array => ['html' => $e[0], 'mention' => $e[1]], $events),
        'messages' => TelegramBatchMessage::build(
            collect(array_map(static fn (array $e): TelegramPendingEvent => $p52_event($e[0], $e[1]), $events)),
            $workspace,
        ),
    ];
}

write_fixture($outDir, 'telegram-format.json', [
    'issue_activities' => $p52_issues,
    'project_activities' => $p52_projects,
    'comments' => $p52_comments,
    'batches' => $p52_batches,
]);

DB::rollBack();
app()->forgetInstance('current.workspace');
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow('2026-01-15 12:00:00');
