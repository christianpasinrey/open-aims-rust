<?php

declare(strict_types=1);

/*
 * Phase 2, Task 2.4: the resources of an issue (POST /issues/{identifier}/resources and
 * DELETE /issues/{identifier}/resources/{id}), as PHP answers them, with what each case left behind:
 * the `issue_resources` rows, the spatie/laravel-medialibrary `media` rows and the files on the
 * `public` disk, the activity rows. Output: issues-resources.json.
 *
 * Included by dump-contract.php (see sections/README.md). The script redirects PHP's storage to a
 * temporary directory, so the `public` disk is `<that>/app/public`; this section removes every file
 * it wrote. Ids never reach the fixture (`<id>`); the random 40-character name of a stored file is
 * `<hash>` and keeps its extension.
 */

use Illuminate\Http\UploadedFile;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;

DB::beginTransaction();
$p24_start = Carbon::parse('2026-03-01 10:00:00', 'UTC');
Carbon::setTestNow($p24_start);

$p24_a = $seedWorkspace('Rex Ada', 'p24-ada@example.test', 'Alpha Lab', 'p24-alpha-lab', 'Engineering', 'ENG', 'backend', 'Platform', 'platform', [
    'Set up CI pipeline', 'Write onboarding guide', 'Fix login redirect',
]);
$p24_b = $seedWorkspace('Rex Ben', 'p24-ben@example.test', 'Beta Works', 'p24-beta-works', 'Operations', 'OPS', 'infra', 'Rollout', 'rollout', [
    'Provision staging cluster', 'Document runbooks', 'Rotate API credentials',
]);
app()->forgetInstance('current.workspace');
Carbon::setTestNow($p24_start);

$p24_users = ['ada' => $p24_a['user'], 'ben' => $p24_b['user']];
$p24_gus = new App\Models\User(['name' => 'Gus Example', 'email' => 'p24-gus@example.test', 'password' => 'password']);
$p24_gus->forceFill(['email_verified_at' => Carbon::now()])->save();
App\Modules\Workspaces\Models\WorkspaceMember::create([
    'workspace_id' => $p24_a['workspace']->id,
    'user_id' => $p24_gus->id,
    'role' => 'guest',
    'joined_at' => Carbon::now(),
]);
$p24_users['gus'] = $p24_gus;

$p24_disk = storage_path('app/public');
$p24_work = sys_get_temp_dir().DIRECTORY_SEPARATOR.'aims-p24-uploads';
if (! is_dir($p24_work)) {
    mkdir($p24_work, 0777, true);
}

// --- The files the cases upload: [client name, content, client-declared type]. Zeros of a given
// size are `['zeros' => bytes]`. ---
$p24_png = base64_decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==');
$p24_files = [
    'pdf' => ['report.pdf', "%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\ntrailer\n<< /Root 1 0 R >>\n%%EOF\n"],
    'png' => ['photo.png', $p24_png],
    'txt' => ['notes.txt', "hello world\nsecond line\n"],
    'csv' => ['table.csv', "id,name,total\n1,Ada,10\n2,Ben,20\n3,Cleo,30\n"],
    'html' => ['plan.html', "<!doctype html>\n<html><head><title>Plan</title></head><body><script>alert(document.domain)</script></body></html>\n"],
    'svg' => ['logo.svg', "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"><script>alert(1)</script><rect width=\"10\" height=\"10\"/></svg>\n"],
    'svg_bare' => ['bare.svg', "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"><rect width=\"10\" height=\"10\"/></svg>\n"],
    'xml' => ['data.xml', "<?xml version=\"1.0\"?>\n<root><item>1</item></root>\n"],
    'js' => ['app.js', "function run() { return document.cookie; }\nrun();\n"],
    'php_content' => ['harmless.txt', "<?php echo 'x';\n"],
    'binary' => ['blob.dat', "\x00\x01\x02\x03binary\xff\xfe\x00"],
    'empty' => ['empty.txt', ''],
    'traversal_name' => ['../../x.php', "plain text\n"],
    'win_traversal_name' => ['..\\..\\evil.txt', "plain text\n"],
    'unicode_name' => ['Informe final (v2) ñ.pdf', "%PDF-1.4\n%%EOF\n"],
    'long_name' => [str_repeat('n', 246).'.txt', "plain text\n"],
    'zeros_9mb' => ['nine.bin', ['zeros' => 9 * 1000 * 1000]],
    'zeros_11mb' => ['eleven.bin', ['zeros' => 11 * 1000 * 1000]],
    'zeros_25mb' => ['twentyfive.bin', ['zeros' => 25600 * 1024]],
    'zeros_25mb_1kb' => ['over.bin', ['zeros' => 25601 * 1024]],
    // Close-out (review 2.4 M7 and M4).
    'empty_client_name' => ['', "hello\n"],
    'windows_1252_txt' => ['latin1.txt', "Caf\xe9 cr\xe8me br\xfbl\xe9e\nsecond line\n"],
    'windows_1252_csv' => ['latin1.csv', "id,name,city\n1,Jos\xe9,M\xe1laga\n2,Ren\xe9e,Orl\xe9ans\n"],
];

$p24_upload = static function (array $spec) use ($p24_work): UploadedFile {
    [$name, $content] = $spec;
    $path = $p24_work.DIRECTORY_SEPARATOR.bin2hex(random_bytes(6));
    if (is_array($content)) {
        $handle = fopen($path, 'wb');
        ftruncate($handle, $content['zeros']);
        fclose($handle);
    } else {
        file_put_contents($path, $content);
    }

    return new UploadedFile($path, $name, 'application/octet-stream', null, true);
};

// --- Reading back. ---
$p24_iso = static fn ($date): ?string => $date === null ? null : Carbon::parse($date)->utc()->format('Y-m-d\TH:i:s\Z');
$p24_blind = static function (mixed $value) use (&$p24_blind): mixed {
    if (! is_array($value)) {
        return $value;
    }
    $out = [];
    foreach ($value as $key => $item) {
        $out[$key] = is_int($item) && is_string($key) && ($key === 'id' || str_ends_with($key, '_id')) ? '<id>' : $p24_blind($item);
    }

    return $out;
};
$p24_scope = static fn () => [
    'resources' => DB::table('issue_resources')->whereIn('issue_id', DB::table('issues')->whereIn('team_id', [$p24_a['team']->id, $p24_b['team']->id])->pluck('id'))->orderBy('id')->get()->keyBy('id'),
    'media' => DB::table('media')->where('model_type', App\Modules\Issues\Models\IssueResource::class)->orderBy('id')->get()->keyBy('id'),
    'activities' => DB::table('issue_activities')->whereIn('issue_id', DB::table('issues')->whereIn('team_id', [$p24_a['team']->id, $p24_b['team']->id])->pluck('id'))->orderBy('id')->get()->keyBy('id'),
];
$p24_issueName = static function (int $issueId) use ($p24_a, $p24_b): string {
    $issue = DB::table('issues')->where('id', $issueId)->first();
    $team = DB::table('teams')->where('id', $issue->team_id)->first();

    return $team->key.'-'.$issue->number;
};
$p24_hashName = static fn (string $fileName): string => preg_replace('/^[A-Za-z0-9]{40}(?=\.|$)/', '<hash>', $fileName);
$p24_email = static fn (?int $id) => $id === null ? null : DB::table('users')->where('id', $id)->value('email');
$p24_row = static function ($row) use ($p24_iso, $p24_issueName, $p24_email): array {
    return [
        'issue' => $p24_issueName((int) $row->issue_id),
        'type' => $row->type,
        'is_plan' => (bool) $row->is_plan,
        'name' => $row->name,
        'url' => $row->url,
        'created_by' => $p24_email($row->created_by_user_id === null ? null : (int) $row->created_by_user_id),
        'created_at' => $p24_iso($row->created_at),
        'updated_at' => $p24_iso($row->updated_at),
    ];
};
$p24_media = static function ($row) use ($p24_iso, $p24_hashName, $p24_disk, $p24_blind): array {
    $path = $p24_disk.DIRECTORY_SEPARATOR.$row->id.DIRECTORY_SEPARATOR.$row->file_name;

    return [
        'model_type' => $row->model_type,
        'uuid_is_v4' => preg_match('/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/', (string) $row->uuid) === 1,
        'collection_name' => $row->collection_name,
        'name' => $row->name,
        'file_name' => $p24_hashName($row->file_name),
        'file_name_hash_is_40_chars' => preg_match('/^[A-Za-z0-9]{40}(\.|$)/', $row->file_name) === 1,
        'mime_type' => $row->mime_type,
        'disk' => $row->disk,
        'conversions_disk' => $row->conversions_disk,
        'size' => (int) $row->size,
        'manipulations' => $row->manipulations,
        'custom_properties' => $row->custom_properties,
        'generated_conversions' => $row->generated_conversions,
        'responsive_images' => $row->responsive_images,
        'order_column' => $row->order_column === null ? null : (int) $row->order_column,
        'created_at' => $p24_iso($row->created_at),
        'updated_at' => $p24_iso($row->updated_at),
        'stored' => is_file($path),
        'stored_size' => is_file($path) ? filesize($path) : null,
    ];
};

// --- The cases. ---
$p24_cases = [];
$p24_minute = 0;
$p24_made = [];
$p24_send = static function (string $name, string $who, string $method, string $uri, array $fields = [], ?string $file = null, array $fileOverride = []) use (&$p24_cases, &$p24_minute, &$p24_made, $p24_start, $p24_users, $p24_files, $p24_upload, $p24_scope, $p24_row, $p24_media, $p24_issueName, $p24_blind, $p24_iso, $p24_email, $p24_disk, $kernel): void {
    Carbon::setTestNow($p24_start->copy()->addMinutes(++$p24_minute));
    app('session.store')->flush();
    $auth = app('auth');
    $auth->shouldUse('web');
    $auth->guard('web')->setUser(App\Models\User::findOrFail($p24_users[$who]->id));

    $spec = null;
    $upload = [];
    if ($file !== null) {
        $spec = $p24_files[$file];
        $spec = array_replace([$spec[0], $spec[1]], $fileOverride);
        // A part with `filename=""` never reaches the app as a file: PHP's multipart parser
        // (`rfc1867.c`) marks it `UPLOAD_ERR_NO_FILE` and drops its bytes, and Symfony's `FileBag`
        // turns that `$_FILES` entry into `null`. The kernel is driven without the SAPI, so the
        // case hands over exactly that `$_FILES` entry.
        $upload = ['file' => $spec[0] === ''
            ? ['name' => '', 'type' => '', 'tmp_name' => '', 'error' => UPLOAD_ERR_NO_FILE, 'size' => 0]
            : $p24_upload($spec)];
    }
    $resolvedUri = preg_replace_callback('/\{made:([a-z0-9_]+)\}/', static fn (array $m): string => (string) $p24_made[$m[1]], $uri);

    $before = $p24_scope();
    app()->forgetInstance('current.workspace');
    $request = Illuminate\Http\Request::create(BASE_URL.$resolvedUri, $method, $fields, [], $upload, ['HTTP_REFERER' => BASE_URL.'/issues/'.(preg_match('#^/issues/([A-Za-z]+-[0-9]+)#', $resolvedUri, $p24_m) === 1 ? $p24_m[1] : 'ENG-1'), 'HTTP_ACCEPT' => 'application/json']);
    $response = $kernel->handle($request);
    $after = $p24_scope();

    $entry = ['name' => $name, 'as' => $who, 'at' => Carbon::now()->utc()->format('Y-m-d\TH:i:s\Z'), 'method' => $method, 'uri' => $uri,
        'fields' => $fields === [] ? (object) [] : $fields, 'status' => $response->getStatusCode()];
    if ($spec !== null) {
        $entry['file'] = ['client_name' => $spec[0]] + (is_array($spec[1]) ? ['zeros' => $spec[1]['zeros']] : ['content_b64' => base64_encode($spec[1])]);
    }
    if ($response->isRedirection()) {
        $entry['location'] = $response->headers->get('Location');
    } else {
        $json = json_decode((string) $response->getContent(), true);
        $entry['response'] = $json === null ? '' : array_intersect_key($json, ['message' => 1, 'errors' => 1]);
    }

    $entry['resources_added'] = array_values(array_map($p24_row, $after['resources']->diffKeys($before['resources'])->all()));
    $entry['resources_removed'] = array_values(array_map($p24_row, $before['resources']->diffKeys($after['resources'])->all()));
    $entry['media_added'] = array_values(array_map($p24_media, $after['media']->diffKeys($before['media'])->all()));
    $removedMedia = $before['media']->diffKeys($after['media'])->all();
    $entry['media_removed'] = array_values(array_map(static fn ($row): array => [
        'name' => $row->name,
        'file_still_stored' => is_file($p24_disk.DIRECTORY_SEPARATOR.$row->id.DIRECTORY_SEPARATOR.$row->file_name),
    ], $removedMedia));
    $entry['activities_added'] = array_values(array_map(fn ($row): array => [
        'issue' => $p24_issueName((int) $row->issue_id),
        'kind' => $row->kind,
        'payload' => $p24_blind(json_decode((string) $row->payload, true)),
        'actor' => $p24_email($row->actor_user_id === null ? null : (int) $row->actor_user_id),
        'occurred_at' => $p24_iso($row->occurred_at),
    ], $after['activities']->diffKeys($before['activities'])->all()));
    // The media of the resource this request created, by the same name the Rust replay uses.
    $created = $after['resources']->diffKeys($before['resources'])->keys()->last();
    if ($created !== null) {
        $p24_made[$name] = $created;
    }
    $p24_cases[] = $entry;
};
$add = static fn (string $name, string $issue, array $fields, ?string $file = null, string $who = 'ada', array $override = []) => $p24_send($name, $who, 'POST', "/issues/{$issue}/resources", $fields, $file, $override);
$remove = static fn (string $name, string $uri, string $who = 'ada') => $p24_send($name, $who, 'DELETE', $uri);

// Links.
$add('link_valid', 'ENG-1', ['type' => 'link', 'name' => 'Design doc', 'url' => 'https://example.test/design']);
$add('link_http_with_query_and_unicode_name', 'ENG-1', ['type' => 'link', 'name' => 'Informe ñ', 'url' => 'http://example.test/a/b?x=1&y=2#frag']);
$add('link_as_guest', 'ENG-1', ['type' => 'link', 'name' => 'By a guest', 'url' => 'https://example.test/guest'], null, 'gus');
$add('link_on_another_issue', 'ENG-2', ['type' => 'link', 'name' => 'On the second issue', 'url' => 'https://example.test/two']);
$add('link_name_200_is_accepted', 'ENG-1', ['type' => 'link', 'name' => str_repeat('n', 200), 'url' => 'https://example.test/n']);
$add('link_name_201', 'ENG-1', ['type' => 'link', 'name' => str_repeat('n', 201), 'url' => 'https://example.test/n']);
$add('link_missing_name', 'ENG-1', ['type' => 'link', 'url' => 'https://example.test/x']);
$add('link_missing_url', 'ENG-1', ['type' => 'link', 'name' => 'No url']);
$add('link_missing_both', 'ENG-1', ['type' => 'link']);
$add('link_bad_url', 'ENG-1', ['type' => 'link', 'name' => 'Bad', 'url' => 'not a url']);
$add('link_url_without_scheme', 'ENG-1', ['type' => 'link', 'name' => 'Bad', 'url' => 'example.test/design']);
$add('link_url_1024_is_accepted', 'ENG-1', ['type' => 'link', 'name' => 'Long url', 'url' => 'https://example.test/'.str_repeat('a', 1024 - 21)]);
$add('link_url_1025', 'ENG-1', ['type' => 'link', 'name' => 'Long url', 'url' => 'https://example.test/'.str_repeat('a', 1025 - 21)]);
$add('link_url_javascript', 'ENG-1', ['type' => 'link', 'name' => 'Script', 'url' => 'javascript:alert(1)']);
$add('link_url_javascript_with_slashes', 'ENG-1', ['type' => 'link', 'name' => 'Script', 'url' => 'javascript://example.test/%0Aalert(1)']);
$add('link_url_data', 'ENG-1', ['type' => 'link', 'name' => 'Data', 'url' => 'data:text/html,<script>alert(1)</script>']);
$add('link_url_ftp', 'ENG-1', ['type' => 'link', 'name' => 'Ftp', 'url' => 'ftp://example.test/file']);
$add('link_url_mailto', 'ENG-1', ['type' => 'link', 'name' => 'Mail', 'url' => 'mailto:someone@example.test']);
$add('link_name_and_url_are_trimmed', 'ENG-1', ['type' => 'link', 'name' => "  Padded name \t", 'url' => '  https://example.test/padded  ']);
$add('link_empty_name', 'ENG-1', ['type' => 'link', 'name' => '', 'url' => 'https://example.test/x']);
$add('link_blank_name', 'ENG-1', ['type' => 'link', 'name' => '   ', 'url' => 'https://example.test/x']);
$add('link_name_not_a_string','ENG-1', ['type' => 'link', 'name' => ['x'], 'url' => 'https://example.test/x']);

// The type.
$add('type_missing', 'ENG-1', ['name' => 'x', 'url' => 'https://example.test/x']);
$add('type_other', 'ENG-1', ['type' => 'other', 'name' => 'x', 'url' => 'https://example.test/x']);
$add('type_uppercase', 'ENG-1', ['type' => 'LINK', 'name' => 'x', 'url' => 'https://example.test/x']);
$add('type_with_spaces_is_trimmed', 'ENG-1', ['type' => ' link ', 'name' => 'Trimmed type', 'url' => 'https://example.test/t']);
$add('type_array','ENG-1', ['type' => ['link'], 'name' => 'x', 'url' => 'https://example.test/x']);

// Files, by what the bytes are.
foreach (['pdf', 'png', 'txt', 'csv', 'html', 'svg', 'svg_bare', 'xml', 'js', 'php_content', 'binary', 'empty'] as $p24_kind) {
    $add("file_{$p24_kind}", 'ENG-1', ['type' => 'file'], $p24_kind);
}
$add('file_with_a_display_name', 'ENG-1', ['type' => 'file', 'name' => 'Quarterly report'], 'pdf');
$add('file_with_a_blank_display_name', 'ENG-1', ['type' => 'file', 'name' => '   '], 'txt');
$add('file_with_an_empty_display_name', 'ENG-1', ['type' => 'file', 'name' => ''], 'txt');
$add('file_with_a_padded_display_name', 'ENG-1', ['type' => 'file', 'name' => "  Padded \t"], 'txt');
$add('file_display_name_200_is_accepted', 'ENG-1', ['type' => 'file', 'name' => str_repeat('d', 200)], 'txt');
$add('file_display_name_201', 'ENG-1', ['type' => 'file', 'name' => str_repeat('d', 201)], 'txt');
$add('file_display_name_not_a_string', 'ENG-1', ['type' => 'file', 'name' => ['x']], 'txt');
$add('file_as_guest', 'ENG-1', ['type' => 'file'], 'txt', 'gus');
$add('file_on_another_issue', 'ENG-2', ['type' => 'file'], 'png');
$add('file_traversal_name', 'ENG-1', ['type' => 'file'], 'traversal_name');
$add('file_windows_traversal_name', 'ENG-1', ['type' => 'file'], 'win_traversal_name');
$add('file_unicode_name', 'ENG-1', ['type' => 'file'], 'unicode_name');
$add('file_original_name_246_chars_without_a_display_name', 'ENG-1', ['type' => 'file'], 'long_name');
$add('file_original_name_250_chars_with_a_display_name', 'ENG-1', ['type' => 'file', 'name' => 'Short'], 'long_name', 'ada', [str_repeat('n', 246).'.txt']);
$add('file_missing', 'ENG-1', ['type' => 'file']);
$add('file_field_is_text', 'ENG-1', ['type' => 'file', 'file' => 'not a file']);
$add('file_9mb', 'ENG-1', ['type' => 'file'], 'zeros_9mb');
$add('file_11mb', 'ENG-1', ['type' => 'file'], 'zeros_11mb');
$add('file_exactly_25600_kb', 'ENG-1', ['type' => 'file'], 'zeros_25mb');
$add('file_25601_kb', 'ENG-1', ['type' => 'file'], 'zeros_25mb_1kb');

// The issue.
$add('add_to_a_bad_identifier', 'ENG-x', ['type' => 'link', 'name' => 'x', 'url' => 'https://example.test/x']);
$add('add_to_an_unknown_team', 'NOPE-1', ['type' => 'link', 'name' => 'x', 'url' => 'https://example.test/x']);
$add('add_to_an_unknown_issue', 'ENG-999', ['type' => 'link', 'name' => 'x', 'url' => 'https://example.test/x']);
$add('add_to_an_issue_of_another_workspace', 'OPS-1', ['type' => 'link', 'name' => 'x', 'url' => 'https://example.test/x']);
$add('add_to_an_issue_of_another_workspace_invalid_type', 'OPS-1', ['type' => 'other']);
$add('b_link', 'OPS-1', ['type' => 'link', 'name' => 'B link', 'url' => 'https://example.test/b'], null, 'ben');
$add('b_file', 'OPS-1', ['type' => 'file'], 'pdf', 'ben');
$add('add_as_ben_to_an_issue_of_alpha', 'ENG-1', ['type' => 'link', 'name' => 'x', 'url' => 'https://example.test/x'], null, 'ben');

// Delete.
$remove('delete_a_link', '/issues/ENG-1/resources/{made:link_valid}');
$remove('delete_a_link_twice_is_not_found', '/issues/ENG-1/resources/{made:link_valid}');
$remove('delete_a_file', '/issues/ENG-1/resources/{made:file_pdf}');
$remove('delete_a_file_with_a_display_name', '/issues/ENG-1/resources/{made:file_with_a_display_name}');
$remove('delete_as_guest', '/issues/ENG-1/resources/{made:link_as_guest}', 'gus');
$remove('delete_an_unknown_id', '/issues/ENG-1/resources/999999');
$remove('delete_id_of_another_issue', '/issues/ENG-1/resources/{made:link_on_another_issue}');
$remove('delete_through_the_right_issue', '/issues/ENG-2/resources/{made:link_on_another_issue}');
$remove('delete_id_of_another_workspace_link', '/issues/ENG-1/resources/{made:b_link}');
$remove('delete_id_of_another_workspace_file', '/issues/ENG-1/resources/{made:b_file}');
$remove('delete_through_an_issue_of_another_workspace', '/issues/OPS-1/resources/{made:link_http_with_query_and_unicode_name}');
$remove('delete_bad_identifier', '/issues/ENG-x/resources/1');
$remove('delete_unknown_team', '/issues/NOPE-1/resources/1');
$remove('delete_unknown_issue', '/issues/ENG-999/resources/1');
$remove('delete_non_numeric_id', '/issues/ENG-1/resources/abc');
$remove('delete_by_ben_his_own_file', '/issues/OPS-1/resources/{made:b_file}', 'ben');

// Close-out cases, appended so every earlier entry stays as it was.
$add('file_with_an_empty_client_name', 'ENG-1', ['type' => 'file'], 'empty_client_name');
$add('file_windows_1252_text', 'ENG-1', ['type' => 'file'], 'windows_1252_txt');
$add('file_windows_1252_csv', 'ENG-1', ['type' => 'file'], 'windows_1252_csv');

write_fixture($outDir, 'issues-resources.json', $p24_cases);

// The files this section stored and its temporary uploads.
foreach (glob($p24_work.DIRECTORY_SEPARATOR.'*') ?: [] as $p24_leftover) {
    @unlink($p24_leftover);
}
foreach (DB::table('media')->where('model_type', App\Modules\Issues\Models\IssueResource::class)->pluck('id') as $p24_mediaId) {
    $p24_dir = $p24_disk.DIRECTORY_SEPARATOR.$p24_mediaId;
    foreach (glob($p24_dir.DIRECTORY_SEPARATOR.'*') ?: [] as $p24_stored) {
        @unlink($p24_stored);
    }
    @rmdir($p24_dir);
}

DB::rollBack();
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow(Carbon::parse('2026-01-15 12:00:00', 'UTC'));
app()->forgetInstance('current.workspace');
