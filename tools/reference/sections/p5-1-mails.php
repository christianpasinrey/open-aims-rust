<?php

declare(strict_types=1);

/*
 * Phase 5, Task 5.1 (D101): the four issue and project notifications, rendered by PHP for fixed rows.
 * Output: one `mail-<name>.json` per mail in the shape of the other mail fixtures
 * (`{subject, from, to, text, html}`, read from the array transport with the core's placeholders).
 *
 * Each notification is sent with `Notification::sendNow`, so the queue never serialises the model
 * (a hostile title set in memory reaches the template as it is). Every notification that words a
 * missing actor differently is rendered twice: with an actor name and with `null`.
 *
 * The Rust test (tests/notifications_mail.rs, `the_mails_match_the_php_fixtures`) builds the same
 * rows (team key `MAI`, issue 1 "Ship the mail port", project "Mail Port" `mail-port`) and compares
 * every mail byte for byte. Synthetic data only; ids never reach a fixture.
 */

use App\Modules\Issues\Notifications\IssueAssignedNotification;
use App\Modules\Issues\Notifications\IssueStatusChangedNotification;
use App\Modules\Projects\Notifications\NewProjectNotification;
use App\Modules\Projects\Notifications\ProjectStatusChangedNotification;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Notification;

DB::beginTransaction();
Carbon::setTestNow(Carbon::parse('2026-04-01 09:00:00', 'UTC'));

$p51_seed = $seedWorkspace('Rita Recipient', 'rita@mails.test', 'Mail Lab', 'p51-mail-lab', 'Mailroom', 'MAI', 'mail', 'Mail Port', 'mail-port', [
    'Ship the mail port', 'Second mail issue', 'Third mail issue',
]);
$p51_user = App\Models\User::query()->findOrFail($p51_seed['user']->id);
$p51_issue = App\Modules\Issues\Models\Issue::query()
    ->where('team_id', $p51_seed['team']->id)
    ->where('number', 1)
    ->firstOrFail();
$p51_project = App\Modules\Projects\Models\Project::query()->where('slug', 'mail-port')->firstOrFail();
$p51_project->state = 'started';
$capturedMails(); // the seeding's own observer mails

$p51_send = static function (string $fixture, object $notification) use ($p51_user, $capturedMails, $mailPlaceholders, $outDir): void {
    Notification::sendNow($p51_user, $notification);
    $mails = $capturedMails();
    if (count($mails) !== 1) {
        throw new RuntimeException("{$fixture}: expected one mail, got ".count($mails));
    }
    write_fixture($outDir, $fixture, $mailPlaceholders($mails[0], 0));
};

$p51_send('mail-issue-assigned.json', new IssueAssignedNotification($p51_issue, 'Abel Actor'));
$p51_send('mail-issue-assigned-no-actor.json', new IssueAssignedNotification($p51_issue, null));
$p51_send('mail-issue-status-changed.json', new IssueStatusChangedNotification($p51_issue, 'Todo', 'In Progress', 'Abel Actor'));
$p51_send('mail-issue-status-changed-no-actor.json', new IssueStatusChangedNotification($p51_issue, 'In Progress', 'Done', null));
$p51_send('mail-issue-status-changed-unknown-from.json', new IssueStatusChangedNotification($p51_issue, null, 'Done', 'Abel Actor'));
$p51_send('mail-project-created.json', new NewProjectNotification($p51_project, 'Abel Actor'));
$p51_send('mail-project-created-no-actor.json', new NewProjectNotification($p51_project, null));
$p51_send('mail-project-state-changed.json', new ProjectStatusChangedNotification($p51_project, 'started', 'completed', 'Abel Actor'));
$p51_send('mail-project-state-changed-no-actor.json', new ProjectStatusChangedNotification($p51_project, 'paused', 'nonsense', null));

// Blade escapes every variable: a title, a project name and an actor name with markup and quotes.
$p51_issue->title = 'Fix <b>bold</b> & \'single\' "double"';
$p51_send('mail-issue-assigned-escaped.json', new IssueAssignedNotification($p51_issue, 'O\'Brien <i>x</i>'));
$p51_project->name = 'Port <script>alert(\'x\')</script> & co';
$p51_send('mail-project-created-escaped.json', new NewProjectNotification($p51_project, 'O\'Brien <i>x</i>'));

DB::rollBack();
app()->forgetInstance('current.workspace');
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow('2026-01-15 12:00:00');
