<?php

declare(strict_types=1);

/*
 * Phase 3, Task 3.5: the resources of a project (POST /projects/{slug}/resources and
 * DELETE /projects/{slug}/resources/{id}) and of a cycle (POST /cycles/{number}/resources and
 * DELETE /cycles/{number}/resources/{id}), as PHP answers them, with what each case left behind: the
 * resource rows (`is_plan` included), the spatie/laravel-medialibrary `media` rows, the files on the
 * `public` disk and, for projects, the activity rows. Output: projects-resources.json and
 * cycles-resources.json.
 *
 * The cases are those of issues-resources.json (section p2-4) for each owner, plus what is the
 * owner's own: a trashed project, a project or cycle of another workspace, and for cycles the team
 * from the query, from the body, none (the workspace's first team by id) and an unknown one.
 *
 * An entry with an `action` is not a request: `trash_project` trashes the project named by `target`
 * with the case's clock, which the replay does the same way.
 *
 * Included by dump-contract.php (see sections/README.md). Ids never reach the fixture (`<id>`); the
 * random 40-character name of a stored file is `<hash>` and keeps its extension. The section removes
 * every file it wrote.
 */

use Illuminate\Http\UploadedFile;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;

DB::beginTransaction();
$p35_start = Carbon::parse('2026-03-01 10:00:00', 'UTC');
Carbon::setTestNow($p35_start);

$p35_a = $seedWorkspace('Rex Ada', 'p35-ada@example.test', 'Alpha Lab', 'p35-alpha-lab', 'Engineering', 'ENG', 'backend', 'Platform', 'platform', [
    'Set up CI pipeline', 'Write onboarding guide', 'Fix login redirect',
]);
$p35_b = $seedWorkspace('Rex Ben', 'p35-ben@example.test', 'Beta Works', 'p35-beta-works', 'Operations', 'OPS', 'infra', 'Rollout', 'rollout', [
    'Provision staging cluster', 'Document runbooks', 'Rotate API credentials',
]);
app()->forgetInstance('current.workspace');
Carbon::setTestNow($p35_start);

// A second and a third project and a trashed-later one in A, a second cycle in A.
foreach ([['Website', 'website'], ['Old', 'old']] as [$p35_name, $p35_slug]) {
    App\Modules\Projects\Models\Project::create([
        'workspace_id' => $p35_a['workspace']->id,
        'name' => $p35_name,
        'slug' => $p35_slug,
        'creator_user_id' => $p35_a['user']->id,
        'color' => '#0ea5e9',
        'icon' => 'rocket',
    ]);
}
App\Modules\Cycles\Models\Cycle::create([
    'team_id' => $p35_a['team']->id,
    'name' => 'Cycle 2',
    'number' => 2,
    'starts_at' => Carbon::parse('2026-01-26 00:00:00', 'UTC'),
    'ends_at' => Carbon::parse('2026-02-09 00:00:00', 'UTC'),
]);

// A second team in A with a cycle numbered like ENG's first one: only the team tells them apart.
app()->instance('current.workspace', $p35_a['workspace']);
$p35_design = app(App\Modules\Teams\Support\TeamProvisioner::class)->create($p35_a['workspace'], 'Design', 'DES');
app()->forgetInstance('current.workspace');
App\Modules\Cycles\Models\Cycle::create([
    'team_id' => $p35_design->id,
    'name' => 'Design cycle',
    'number' => 1,
    'starts_at' => Carbon::parse('2026-01-12 00:00:00', 'UTC'),
    'ends_at' => Carbon::parse('2026-01-26 00:00:00', 'UTC'),
]);

$p35_users = ['ada' => $p35_a['user'], 'ben' => $p35_b['user']];
$p35_gus = new App\Models\User(['name' => 'Gus Example', 'email' => 'p35-gus@example.test', 'password' => 'password']);
$p35_gus->forceFill(['email_verified_at' => Carbon::now()])->save();
App\Modules\Workspaces\Models\WorkspaceMember::create([
    'workspace_id' => $p35_a['workspace']->id,
    'user_id' => $p35_gus->id,
    'role' => 'guest',
    'joined_at' => Carbon::now(),
]);
$p35_users['gus'] = $p35_gus;

$p35_disk = storage_path('app/public');
$p35_work = sys_get_temp_dir().DIRECTORY_SEPARATOR.'aims-p35-uploads';
if (! is_dir($p35_work)) {
    mkdir($p35_work, 0777, true);
}

$p35_png = base64_decode('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==');
$p35_files = [
    'pdf' => ['report.pdf', "%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\ntrailer\n<< /Root 1 0 R >>\n%%EOF\n"],
    'png' => ['photo.png', $p35_png],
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
    'empty_client_name' => ['', "hello\n"],
    'windows_1252_txt' => ['latin1.txt', "Caf\xe9 cr\xe8me br\xfbl\xe9e\nsecond line\n"],
    'windows_1252_csv' => ['latin1.csv', "id,name,city\n1,Jos\xe9,M\xe1laga\n2,Ren\xe9e,Orl\xe9ans\n"],
];

$p35_upload = static function (array $spec) use ($p35_work): UploadedFile {
    [$name, $content] = $spec;
    $path = $p35_work.DIRECTORY_SEPARATOR.bin2hex(random_bytes(6));
    if (is_array($content)) {
        $handle = fopen($path, 'wb');
        ftruncate($handle, $content['zeros']);
        fclose($handle);
    } else {
        file_put_contents($path, $content);
    }

    return new UploadedFile($path, $name, 'application/octet-stream', null, true);
};

$p35_iso = static fn ($date): ?string => $date === null ? null : Carbon::parse($date)->utc()->format('Y-m-d\TH:i:s\Z');
$p35_blind = static function (mixed $value) use (&$p35_blind): mixed {
    if (! is_array($value)) {
        return $value;
    }
    $out = [];
    foreach ($value as $key => $item) {
        $out[$key] = is_int($item) && is_string($key) && ($key === 'id' || str_ends_with($key, '_id')) ? '<id>' : $p35_blind($item);
    }

    return $out;
};
$p35_hashName = static fn (string $fileName): string => preg_replace('/^[A-Za-z0-9]{40}(?=\.|$)/', '<hash>', $fileName);
$p35_email = static fn (?int $id) => $id === null ? null : DB::table('users')->where('id', $id)->value('email');
$p35_workspaces = [$p35_a['workspace']->id, $p35_b['workspace']->id];

// How each owner type is stored and named.
$p35_kinds = [
    'project' => [
        'table' => 'project_resources',
        'fk' => 'project_id',
        'class' => App\Modules\Projects\Models\ProjectResource::class,
        'fixture' => 'projects-resources.json',
        'owners' => static fn () => DB::table('projects')->whereIn('workspace_id', $p35_workspaces)->pluck('id'),
        'name' => static fn (int $id): string => (string) DB::table('projects')->where('id', $id)->value('slug'),
    ],
    'cycle' => [
        'table' => 'cycle_resources',
        'fk' => 'cycle_id',
        'class' => App\Modules\Cycles\Models\CycleResource::class,
        'fixture' => 'cycles-resources.json',
        'owners' => static fn () => DB::table('cycles')->whereIn('team_id', DB::table('teams')->whereIn('workspace_id', $p35_workspaces)->pluck('id'))->pluck('id'),
        'name' => static function (int $id): string {
            $cycle = DB::table('cycles')->where('id', $id)->first();

            return DB::table('teams')->where('id', $cycle->team_id)->value('key').'#'.$cycle->number;
        },
    ],
];

foreach ($p35_kinds as $p35_kind => $p35_cfg) {
    $p35_cases = [];
    $p35_minute = 0;
    $p35_made = [];

    $p35_scope = static function () use ($p35_cfg, $p35_kind, $p35_workspaces): array {
        $owners = ($p35_cfg['owners'])();

        return [
            'resources' => DB::table($p35_cfg['table'])->whereIn($p35_cfg['fk'], $owners)->orderBy('id')->get()->keyBy('id'),
            'media' => DB::table('media')->where('model_type', $p35_cfg['class'])->orderBy('id')->get()->keyBy('id'),
            'activities' => $p35_kind === 'project'
                ? DB::table('project_activities')->whereIn('project_id', $owners)->orderBy('id')->get()->keyBy('id')
                : collect(),
        ];
    };
    $p35_row = static function ($row) use ($p35_cfg, $p35_iso, $p35_email): array {
        return [
            'owner' => ($p35_cfg['name'])((int) $row->{$p35_cfg['fk']}),
            'type' => $row->type,
            'is_plan' => property_exists($row, 'is_plan') ? (bool) $row->is_plan : null,
            'name' => $row->name,
            'url' => $row->url,
            'created_by' => $p35_email($row->created_by_user_id === null ? null : (int) $row->created_by_user_id),
            'created_at' => $p35_iso($row->created_at),
            'updated_at' => $p35_iso($row->updated_at),
        ];
    };
    $p35_media = static function ($row) use ($p35_iso, $p35_hashName, $p35_disk): array {
        $path = $p35_disk.DIRECTORY_SEPARATOR.$row->id.DIRECTORY_SEPARATOR.$row->file_name;

        return [
            'model_type' => $row->model_type,
            'uuid_is_v4' => preg_match('/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/', (string) $row->uuid) === 1,
            'collection_name' => $row->collection_name,
            'name' => $row->name,
            'file_name' => $p35_hashName($row->file_name),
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
            'created_at' => $p35_iso($row->created_at),
            'updated_at' => $p35_iso($row->updated_at),
            'stored' => is_file($path),
            'stored_size' => is_file($path) ? filesize($path) : null,
        ];
    };

    $p35_send = static function (string $name, string $who, string $method, string $uri, array $fields = [], ?string $file = null, array $fileOverride = []) use (&$p35_cases, &$p35_minute, &$p35_made, $p35_start, $p35_users, $p35_files, $p35_upload, $p35_scope, $p35_row, $p35_media, $p35_blind, $p35_iso, $p35_email, $p35_disk, $p35_cfg, $p35_kind, $kernel): void {
        Carbon::setTestNow($p35_start->copy()->addMinutes(++$p35_minute));
        app('session.store')->flush();
        $auth = app('auth');
        $auth->shouldUse('web');
        $auth->guard('web')->setUser(App\Models\User::findOrFail($p35_users[$who]->id));

        $spec = null;
        $upload = [];
        if ($file !== null) {
            $spec = $p35_files[$file];
            $spec = array_replace([$spec[0], $spec[1]], $fileOverride);
            // A part with `filename=""` never reaches the app as a file (PHP's multipart parser marks it
            // UPLOAD_ERR_NO_FILE); the kernel is driven without the SAPI, so hand over that `$_FILES` entry.
            $upload = ['file' => $spec[0] === ''
                ? ['name' => '', 'type' => '', 'tmp_name' => '', 'error' => UPLOAD_ERR_NO_FILE, 'size' => 0]
                : $p35_upload($spec)];
        }
        $resolvedUri = preg_replace_callback('/\{made:([a-z0-9_]+)\}/', static fn (array $m): string => (string) $p35_made[$m[1]], $uri);
        $referer = $p35_kind === 'project'
            ? '/projects/'.(preg_match('#^/projects/([^/]+)#', $resolvedUri, $m) === 1 ? $m[1] : 'platform')
            : '/cycles/'.(preg_match('#^/cycles/([0-9]+)#', $resolvedUri, $m) === 1 ? $m[1] : '1');

        $before = $p35_scope();
        app()->forgetInstance('current.workspace');
        $request = Illuminate\Http\Request::create(BASE_URL.$resolvedUri, $method, $fields, [], $upload, ['HTTP_REFERER' => BASE_URL.$referer, 'HTTP_ACCEPT' => 'application/json']);
        $response = $kernel->handle($request);
        $after = $p35_scope();

        $entry = ['name' => $name, 'as' => $who, 'at' => Carbon::now()->utc()->format('Y-m-d\TH:i:s\Z'), 'method' => $method, 'uri' => $uri,
            'referer' => $referer, 'fields' => $fields === [] ? (object) [] : $fields, 'status' => $response->getStatusCode()];
        if ($spec !== null) {
            $entry['file'] = ['client_name' => $spec[0]] + (is_array($spec[1]) ? ['zeros' => $spec[1]['zeros']] : ['content_b64' => base64_encode($spec[1])]);
        }
        if ($response->isRedirection()) {
            $entry['location'] = $response->headers->get('Location');
        } else {
            $json = json_decode((string) $response->getContent(), true);
            $entry['response'] = $json === null ? '' : array_intersect_key($json, ['message' => 1, 'errors' => 1]);
        }

        $entry['resources_added'] = array_values(array_map($p35_row, $after['resources']->diffKeys($before['resources'])->all()));
        $entry['resources_removed'] = array_values(array_map($p35_row, $before['resources']->diffKeys($after['resources'])->all()));
        $entry['media_added'] = array_values(array_map($p35_media, $after['media']->diffKeys($before['media'])->all()));
        $removedMedia = $before['media']->diffKeys($after['media'])->all();
        $entry['media_removed'] = array_values(array_map(static fn ($row): array => [
            'name' => $row->name,
            'file_still_stored' => is_file($p35_disk.DIRECTORY_SEPARATOR.$row->id.DIRECTORY_SEPARATOR.$row->file_name),
        ], $removedMedia));
        if ($p35_kind === 'project') {
            $entry['activities_added'] = array_values(array_map(fn ($row): array => [
                'owner' => DB::table('projects')->where('id', $row->project_id)->value('slug'),
                'kind' => $row->kind,
                'payload' => $p35_blind(json_decode((string) $row->payload, true)),
                'actor' => $p35_email($row->actor_user_id === null ? null : (int) $row->actor_user_id),
                'occurred_at' => $p35_iso($row->occurred_at),
            ], $after['activities']->diffKeys($before['activities'])->all()));
        }
        $created = $after['resources']->diffKeys($before['resources'])->keys()->last();
        if ($created !== null) {
            $p35_made[$name] = $created;
        }
        $p35_cases[] = $entry;
    };

    // Owner addresses: [the plain one, one of the same workspace's others, another workspace's,
    // one that does not exist].
    [$p35_main, $p35_second, $p35_foreign, $p35_nobody] = $p35_kind === 'project'
        ? ['platform', 'website', 'rollout', 'nope']
        : ['1', '2', '1', '99'];
    $p35_path = static fn (string $owner, string $query = ''): string => ($p35_kind === 'project' ? "/projects/{$owner}/resources" : "/cycles/{$owner}/resources").$query;
    // For cycles every address names the team (the first team is what no team means).
    $p35_team = static fn (string $key): string => $p35_kind === 'cycle' ? "?team={$key}" : '';

    $add = static fn (string $name, string $owner, array $fields, ?string $file = null, string $who = 'ada', array $override = [], ?string $query = null) => $p35_send($name, $who, 'POST', $p35_path($owner, $query ?? $p35_team('ENG')), $fields, $file, $override);
    $remove = static fn (string $name, string $uri, string $who = 'ada') => $p35_send($name, $who, 'DELETE', $uri);
    $at = static fn (string $owner, string $id, ?string $query = null): string => $p35_path($owner, '')."/{$id}".($query ?? $p35_team('ENG'));

    // Links.
    $add('link_valid', $p35_main, ['type' => 'link', 'name' => 'Design doc', 'url' => 'https://example.test/design']);
    $add('link_http_with_query_and_unicode_name', $p35_main, ['type' => 'link', 'name' => 'Informe ñ', 'url' => 'http://example.test/a/b?x=1&y=2#frag']);
    $add('link_as_guest', $p35_main, ['type' => 'link', 'name' => 'By a guest', 'url' => 'https://example.test/guest'], null, 'gus');
    $add('link_on_another_owner', $p35_second, ['type' => 'link', 'name' => 'On the second one', 'url' => 'https://example.test/two']);
    $add('link_name_200_is_accepted', $p35_main, ['type' => 'link', 'name' => str_repeat('n', 200), 'url' => 'https://example.test/n']);
    $add('link_name_201', $p35_main, ['type' => 'link', 'name' => str_repeat('n', 201), 'url' => 'https://example.test/n']);
    $add('link_missing_name', $p35_main, ['type' => 'link', 'url' => 'https://example.test/x']);
    $add('link_missing_url', $p35_main, ['type' => 'link', 'name' => 'No url']);
    $add('link_missing_both', $p35_main, ['type' => 'link']);
    $add('link_bad_url', $p35_main, ['type' => 'link', 'name' => 'Bad', 'url' => 'not a url']);
    $add('link_url_without_scheme', $p35_main, ['type' => 'link', 'name' => 'Bad', 'url' => 'example.test/design']);
    $add('link_url_1024_is_accepted', $p35_main, ['type' => 'link', 'name' => 'Long url', 'url' => 'https://example.test/'.str_repeat('a', 1024 - 21)]);
    $add('link_url_1025', $p35_main, ['type' => 'link', 'name' => 'Long url', 'url' => 'https://example.test/'.str_repeat('a', 1025 - 21)]);
    $add('link_url_javascript', $p35_main, ['type' => 'link', 'name' => 'Script', 'url' => 'javascript:alert(1)']);
    $add('link_url_javascript_with_slashes', $p35_main, ['type' => 'link', 'name' => 'Script', 'url' => 'javascript://example.test/%0Aalert(1)']);
    $add('link_url_data', $p35_main, ['type' => 'link', 'name' => 'Data', 'url' => 'data:text/html,<script>alert(1)</script>']);
    $add('link_url_ftp', $p35_main, ['type' => 'link', 'name' => 'Ftp', 'url' => 'ftp://example.test/file']);
    $add('link_url_mailto', $p35_main, ['type' => 'link', 'name' => 'Mail', 'url' => 'mailto:someone@example.test']);
    $add('link_name_and_url_are_trimmed', $p35_main, ['type' => 'link', 'name' => "  Padded name \t", 'url' => '  https://example.test/padded  ']);
    $add('link_empty_name', $p35_main, ['type' => 'link', 'name' => '', 'url' => 'https://example.test/x']);
    $add('link_blank_name', $p35_main, ['type' => 'link', 'name' => '   ', 'url' => 'https://example.test/x']);
    $add('link_name_not_a_string', $p35_main, ['type' => 'link', 'name' => ['x'], 'url' => 'https://example.test/x']);

    // The type.
    $add('type_missing', $p35_main, ['name' => 'x', 'url' => 'https://example.test/x']);
    $add('type_other', $p35_main, ['type' => 'other', 'name' => 'x', 'url' => 'https://example.test/x']);
    $add('type_uppercase', $p35_main, ['type' => 'LINK', 'name' => 'x', 'url' => 'https://example.test/x']);
    $add('type_with_spaces_is_trimmed', $p35_main, ['type' => ' link ', 'name' => 'Trimmed type', 'url' => 'https://example.test/t']);
    $add('type_array', $p35_main, ['type' => ['link'], 'name' => 'x', 'url' => 'https://example.test/x']);

    // Files, by what the bytes are.
    foreach (['pdf', 'png', 'txt', 'csv', 'html', 'svg', 'svg_bare', 'xml', 'js', 'php_content', 'binary', 'empty'] as $p35_what) {
        $add("file_{$p35_what}", $p35_main, ['type' => 'file'], $p35_what);
    }
    $add('file_with_a_display_name', $p35_main, ['type' => 'file', 'name' => 'Quarterly report'], 'pdf');
    $add('file_with_a_blank_display_name', $p35_main, ['type' => 'file', 'name' => '   '], 'txt');
    $add('file_with_an_empty_display_name', $p35_main, ['type' => 'file', 'name' => ''], 'txt');
    $add('file_with_a_padded_display_name', $p35_main, ['type' => 'file', 'name' => "  Padded \t"], 'txt');
    $add('file_display_name_200_is_accepted', $p35_main, ['type' => 'file', 'name' => str_repeat('d', 200)], 'txt');
    $add('file_display_name_201', $p35_main, ['type' => 'file', 'name' => str_repeat('d', 201)], 'txt');
    $add('file_display_name_not_a_string', $p35_main, ['type' => 'file', 'name' => ['x']], 'txt');
    $add('file_as_guest', $p35_main, ['type' => 'file'], 'txt', 'gus');
    $add('file_on_another_owner', $p35_second, ['type' => 'file'], 'png');
    $add('file_traversal_name', $p35_main, ['type' => 'file'], 'traversal_name');
    $add('file_windows_traversal_name', $p35_main, ['type' => 'file'], 'win_traversal_name');
    $add('file_unicode_name', $p35_main, ['type' => 'file'], 'unicode_name');
    $add('file_original_name_246_chars_without_a_display_name', $p35_main, ['type' => 'file'], 'long_name');
    $add('file_original_name_250_chars_with_a_display_name', $p35_main, ['type' => 'file', 'name' => 'Short'], 'long_name', 'ada', [str_repeat('n', 246).'.txt']);
    $add('file_missing', $p35_main, ['type' => 'file']);
    $add('file_field_is_text', $p35_main, ['type' => 'file', 'file' => 'not a file']);
    $add('file_9mb', $p35_main, ['type' => 'file'], 'zeros_9mb');
    $add('file_11mb', $p35_main, ['type' => 'file'], 'zeros_11mb');
    $add('file_exactly_25600_kb', $p35_main, ['type' => 'file'], 'zeros_25mb');
    $add('file_25601_kb', $p35_main, ['type' => 'file'], 'zeros_25mb_1kb');
    $add('file_with_an_empty_client_name', $p35_main, ['type' => 'file'], 'empty_client_name');
    $add('file_windows_1252_text', $p35_main, ['type' => 'file'], 'windows_1252_txt');
    $add('file_windows_1252_csv', $p35_main, ['type' => 'file'], 'windows_1252_csv');

    // The owner.
    $add('add_to_an_unknown_owner', $p35_nobody, ['type' => 'link', 'name' => 'x', 'url' => 'https://example.test/x']);
    $add('add_to_an_unknown_owner_invalid_type', $p35_nobody, ['type' => 'other']);
    $add('add_to_an_owner_of_another_workspace', $p35_foreign, ['type' => 'link', 'name' => 'x', 'url' => 'https://example.test/x'], null, 'ada', [], $p35_kind === 'cycle' ? '?team=OPS' : null);
    $add('add_to_an_owner_of_another_workspace_invalid_type', $p35_foreign, ['type' => 'other'], null, 'ada', [], $p35_kind === 'cycle' ? '?team=OPS' : null);
    $add('b_link', $p35_foreign, ['type' => 'link', 'name' => 'B link', 'url' => 'https://example.test/b'], null, 'ben', [], $p35_kind === 'cycle' ? '?team=OPS' : null);
    $add('b_file', $p35_foreign, ['type' => 'file'], 'pdf', 'ben', [], $p35_kind === 'cycle' ? '?team=OPS' : null);
    $add('add_as_ben_to_an_owner_of_alpha', $p35_main, ['type' => 'link', 'name' => 'x', 'url' => 'https://example.test/x'], null, 'ben');
    // MySQL's collation ignores case in a slug; a number far beyond any cycle is just a cycle that is not there.
    $add($p35_kind === 'project' ? 'add_to_a_slug_in_another_case' : 'add_to_a_huge_number', $p35_kind === 'project' ? 'Platform' : '99999999999', ['type' => 'link', 'name' => 'x', 'url' => 'https://example.test/x']);

    if ($p35_kind === 'cycle') {
        // The team: the query, the body, neither, an unknown one, and PHP's precedence.
        $add('team_from_the_query_in_lower_case', '1', ['type' => 'link', 'name' => 'Query team', 'url' => 'https://example.test/q'], null, 'ada', [], '?team=eng');
        $add('team_from_the_body', '1', ['type' => 'link', 'name' => 'Body team', 'url' => 'https://example.test/b', 'team' => 'ENG'], null, 'ada', [], '');
        $add('team_from_the_body_lower_case_file', '1', ['type' => 'file', 'team' => 'eng'], 'txt', 'ada', [], '');
        $add('no_team_is_the_first_team', '1', ['type' => 'link', 'name' => 'No team', 'url' => 'https://example.test/n'], null, 'ada', [], '');
        $add('empty_team_is_the_first_team', '1', ['type' => 'link', 'name' => 'Empty team', 'url' => 'https://example.test/e'], null, 'ada', [], '?team=');
        $add('team_array_in_the_query_is_the_first_team', '1', ['type' => 'link', 'name' => 'Array team', 'url' => 'https://example.test/a'], null, 'ada', [], '?team[]=OPS');
        $add('query_team_wins_over_the_body', '1', ['type' => 'link', 'name' => 'Query wins', 'url' => 'https://example.test/w', 'team' => 'OPS'], null, 'ada', [], '?team=ENG');
        $add('body_team_of_another_workspace', '1', ['type' => 'link', 'name' => 'x', 'url' => 'https://example.test/x', 'team' => 'OPS'], null, 'ada', [], '');
        $add('unknown_team', '1', ['type' => 'link', 'name' => 'x', 'url' => 'https://example.test/x'], null, 'ada', [], '?team=NOPE');
        $add('unknown_team_invalid_type', '1', ['type' => 'other'], null, 'ada', [], '?team=NOPE');
        $add('ben_without_a_team_is_his_first_team', '1', ['type' => 'link', 'name' => 'Ben default', 'url' => 'https://example.test/bd'], null, 'ben', [], '');
        $add('second_cycle_no_team', '2', ['type' => 'link', 'name' => 'Second cycle', 'url' => 'https://example.test/c2'], null, 'ada', [], '');
    }

    // A project that is trashed afterwards: its resource exists first.
    if ($p35_kind === 'project') {
        $add('old_project_link_while_live', 'old', ['type' => 'link', 'name' => 'Before the trash', 'url' => 'https://example.test/old']);
        $p35_minute++;
        Carbon::setTestNow($p35_start->copy()->addMinutes($p35_minute));
        App\Modules\Projects\Models\Project::query()->where('slug', 'old')->firstOrFail()->delete();
        $p35_cases[] = ['name' => 'trash_old_project', 'action' => 'trash_project', 'target' => 'old', 'at' => Carbon::now()->utc()->format('Y-m-d\TH:i:s\Z')];
        $add('add_a_link_to_a_trashed_project', 'old', ['type' => 'link', 'name' => 'x', 'url' => 'https://example.test/x']);
        $add('add_a_file_to_a_trashed_project', 'old', ['type' => 'file'], 'txt');
        $add('add_to_a_trashed_project_invalid_type', 'old', ['type' => 'other']);
        $remove('delete_from_a_trashed_project', '/projects/old/resources/{made:old_project_link_while_live}');
    }

    // Delete.
    $remove('delete_a_link', $at($p35_main, '{made:link_valid}'));
    $remove('delete_a_link_twice_is_not_found', $at($p35_main, '{made:link_valid}'));
    $remove('delete_a_file', $at($p35_main, '{made:file_pdf}'));
    $remove('delete_a_file_with_a_display_name', $at($p35_main, '{made:file_with_a_display_name}'));
    $remove('delete_as_guest', $at($p35_main, '{made:link_as_guest}'), 'gus');
    $remove('delete_an_unknown_id', $at($p35_main, '999999'));
    $remove('delete_id_of_another_owner', $at($p35_main, '{made:link_on_another_owner}'));
    $remove('delete_through_the_right_owner', $at($p35_second, '{made:link_on_another_owner}'));
    $remove('delete_id_of_another_workspace_link', $at($p35_main, '{made:b_link}'));
    $remove('delete_id_of_another_workspace_file', $at($p35_main, '{made:b_file}'));
    $remove('delete_through_an_owner_of_another_workspace', $at($p35_foreign, '{made:link_http_with_query_and_unicode_name}', $p35_kind === 'cycle' ? '?team=OPS' : null));
    $remove('delete_unknown_owner', $at($p35_nobody, '1'));
    $remove('delete_non_numeric_id', $at($p35_main, 'abc'));
    $remove('delete_id_with_a_plus_sign', $at($p35_main, '+{made:link_name_200_is_accepted}'));
    $remove('delete_by_ben_his_own_file', $at($p35_foreign, '{made:b_file}', $p35_kind === 'cycle' ? '?team=OPS' : null), 'ben');
    if ($p35_kind === 'cycle') {
        $remove('delete_a_link_without_a_team', '/cycles/1/resources/{made:team_from_the_body}');
        $remove('delete_with_an_unknown_team', '/cycles/1/resources/{made:team_from_the_query_in_lower_case}?team=NOPE');
        $remove('delete_without_a_team', '/cycles/1/resources/{made:team_from_the_query_in_lower_case}');
        $remove('delete_a_file_of_the_body_team', '/cycles/1/resources/{made:team_from_the_body_lower_case_file}?team=ENG');
        // The team of a DELETE comes from the query or from the body, as for a POST.
        $p35_send('delete_with_the_body_team_of_a_sibling_team', 'ada', 'DELETE', '/cycles/1/resources/{made:no_team_is_the_first_team}', ['team' => 'DES']);
        $p35_send('delete_with_a_body_team_of_another_workspace', 'ada', 'DELETE', '/cycles/1/resources/{made:no_team_is_the_first_team}', ['team' => 'OPS']);
        $p35_send('delete_with_the_query_team_over_the_body_team', 'ada', 'DELETE', '/cycles/1/resources/{made:no_team_is_the_first_team}?team=ENG', ['team' => 'DES']);
        $p35_send('delete_with_the_body_team', 'ada', 'DELETE', '/cycles/1/resources/{made:empty_team_is_the_first_team}', ['team' => 'eng']);
    }

    write_fixture($outDir, $p35_cfg['fixture'], $p35_cases);

    foreach (glob($p35_work.DIRECTORY_SEPARATOR.'*') ?: [] as $p35_leftover) {
        @unlink($p35_leftover);
    }
}

foreach (DB::table('media')->whereIn('model_type', [App\Modules\Projects\Models\ProjectResource::class, App\Modules\Cycles\Models\CycleResource::class])->pluck('id') as $p35_mediaId) {
    $p35_dir = $p35_disk.DIRECTORY_SEPARATOR.$p35_mediaId;
    foreach (glob($p35_dir.DIRECTORY_SEPARATOR.'*') ?: [] as $p35_stored) {
        @unlink($p35_stored);
    }
    @rmdir($p35_dir);
}

DB::rollBack();
app('auth')->forgetGuards();
app('cache')->store()->flush();
Carbon::setTestNow(Carbon::parse('2026-01-15 12:00:00', 'UTC'));
app()->forgetInstance('current.workspace');
