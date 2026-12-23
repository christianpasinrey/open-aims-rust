"""Generates resources/views/mail/workspace.html from PHP's emails/notification.blade.php.

Blade compiles each directive line to a PHP tag, and PHP drops the one newline right after `?>`;
the Jinja template reproduces that by writing each directive with no newline after it.
"""
import re
import sys

blade_path, out_path = sys.argv[1], sys.argv[2]
blade = open(blade_path, encoding='utf-8', newline='').read()

# The @php block at the top renders nothing (its newline is eaten too).
blade = re.sub(r'\A@php.*?@endphp\n', '', blade, flags=re.S)
# Blade comments render nothing; the line keeps its indentation and newline.
blade = re.sub(r'\{\{--.*?--\}\}', '', blade)

echoes = {
    "{{ $heading }}": "{{ heading|safe }}",
    "{{ $headline }}": "{{ headline|safe }}",
    "{{ $intro }}": "{{ intro|safe }}",
    "{{ $badge }}": "{{ badge|safe }}",
    "{{ config('app.name') }}": "{{ app_name|safe }}",
    "{{ $row['label'] }}": "{{ row.label|safe }}",
    "{{ $row['value'] }}": "{{ row.value|safe }}",
    "{{ $statusFrom ?? '—' }}": "{% if status_from is none %}—{% else %}{{ status_from|safe }}{% endif %}",
    "{{ $statusTo ?? '—' }}": "{% if status_to is none %}—{% else %}{{ status_to|safe }}{% endif %}",
    "{{ $accent }}": "#6366f1",
    "{{ $actionUrl }}": "{{ action_url|safe }}",
    "{{ $actionText }}": "{{ action_text|safe }}",
    "{{ $footnote }}": "{{ footnote|safe }}",
}
for php, jinja in echoes.items():
    blade = blade.replace(php, jinja)

directives = {
    "@if (!empty($intro))": "{% if intro %}",
    "@if (!empty($badge))": "{% if badge %}",
    "@if (!empty($statusFrom) || !empty($statusTo))": "{% if status_from or status_to %}",
    "@if (!empty($meta))": "{% if meta %}",
    "@foreach ($meta as $row)": "{% for row in meta %}",
    "@endforeach": "{% endfor %}",
    "@if (!empty($footnote))": "{% if footnote %}",
    "@else": "{% else %}",
    "@endif": "{% endif %}",
}
lines = blade.split('\n')
out = []
pending = ''
for line in lines:
    stripped = line.strip()
    if stripped in directives:
        indent = line[: len(line) - len(line.lstrip())]
        pending += indent + directives[stripped]
        continue
    out.append(pending + line)
    pending = ''
assert pending == ''
body = '\n'.join(out)
leftover = re.findall(r'\{\{\s*\$|@(if|else|endif|foreach|endforeach|php)\b', body)
assert not leftover, leftover

header = """{#- The PHP app's `emails.notification` layout (Spanish), generated from
    `resources/views/emails/notification.blade.php` (PHP @ 7076386): each Blade directive is written
    without the newline after it, because PHP drops the newline that follows a closing `?>`, so the
    output is byte for byte Blade's. Every value arrives escaped as Blade's `e()` does
    (`crate::mail::layout::escaped`) and is printed with `safe`. Only the HTML body exists; PHP sends
    no plain-text part. The extra newline at the end survives the engine's trailing-newline trim. -#}
"""
open(out_path, 'w', encoding='utf-8', newline='\n').write(header + body + '\n')
