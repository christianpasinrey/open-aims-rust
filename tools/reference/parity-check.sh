#!/usr/bin/env bash
# Mechanical counts behind docs/parity.md, derived from this repository alone.
# Usage: tools/reference/parity-check.sh            print the counts and the Summary rows
#        tools/reference/parity-check.sh --write    also rewrite the Summary table and the test total of
#                                                   docs/parity.md in place (between the parity-* markers)
# Every number is a count, not a verdict: the Status column of docs/parity.md decides what is `done`.
set -u
cd "$(dirname "$0")/../.."

LARAVEL="${LARAVEL_BIN:-$HOME/.laravel/bin/laravel}"
FIXTURE=tests/fixtures/php/mcp-tools-list.json
PARITY=docs/parity.md
WRITE=0
[ "${1:-}" = "--write" ] && WRITE=1

echo "== Routes registered in Rust"
if [ -x "$LARAVEL" ]; then
  # Not `command -v laravel`: Composer's installer of the same name may come first on PATH.
  # `route:list --json` builds the app first (about 90 s from a clean target/).
  n=$("$LARAVEL" route:list --json 2>/dev/null | grep -o '"uri"' | wc -l | tr -d ' ')
  echo "route:list entries: $n   (exact; one entry per method set and URI, like PHP's 157)"
else
  # Approximation: registrations in src/routes/*.rs, not counting fallbacks or framework routes.
  n=$(grep -hE '\broute(\s*\.|\s*$)|\.(get|post|put|patch|delete|any|on)\(' src/routes/*.rs \
        | grep -cE '\.(get|post|put|patch|delete|any|on)\(')
  echo "route registrations in src/routes: $n   (APPROXIMATE: laravel CLI not found; PHP has 157 entries)"
fi

echo
echo "== MCP tools: fixture vs registered"
names=$(grep -oE '"name": *"[a-z][a-z-]*"' "$FIXTURE" | sed -E 's/.*"([a-z-]+)"$/\1/' | sort -u)
total=$(printf '%s\n' "$names" | grep -c .)
found=0; missing=""
# A tool counts as ported when its name is a string literal in a file that implements `Tool`.
# Tools live under src/modules/<module>/mcp/; only the protocol core (src/mcp/) is excluded.
impls=$(grep -rlE 'impl .*\bTool for' src --include=*.rs 2>/dev/null | grep -v '^src/mcp/' || true)
for t in $names; do
  if [ -n "$impls" ] && grep -qF "\"$t\"" $impls; then found=$((found + 1)); else missing="$missing $t"; fi
done
echo "tools in PHP fixture: $total"
echo "tools with a Rust definition: $found / $total"
[ -n "$missing" ] && echo "not yet ported:$missing" | fold -s -w 100

echo
echo "== Rust test functions"
count() { grep -rEo '#\[(laravel::test|tokio::test|test)\b' "$@" 2>/dev/null | wc -l | tr -d ' '; }
t_tests=$(count tests)
t_src=$(count src)
# `fixture_cases![a, b, ...]` (tests/mcp_tools.rs) generates one test per name from a single
# `#[laravel::test]` inside its `macro_rules!`: add the names, take the template's attribute off.
t_macro=$(awk '/^fixture_cases!\[/{on=1; next} on && /^\];/{on=0} on && /^[[:space:]]*[a-z_0-9]+,[[:space:]]*$/{n++} END{print n+0}' tests/mcp_tools.rs)
[ "$t_macro" -gt 0 ] && t_macro=$((t_macro - 1))
t_total=$((t_tests + t_src + t_macro))
echo "tests/ attributes : $t_tests"
echo "src/ attributes   : $t_src (inline unit tests)"
echo "fixture_cases!    : $t_macro extra (names minus the macro's own attribute)"
echo "total             : $t_total   (compare with the sum of 'test result' lines of cargo test)"

echo
echo "== docs/parity.md Summary (Status column of every table in sections 1 to 8)"
# Section = the number after "## "; a table's Status column is found from its header row.
# 1.15 (Rust-only routes) is not part of the PHP matrix.
summary=$(awk '
  function trim(s) { gsub(/^[ \t]+|[ \t]+$/, "", s); return s }
  /^## [0-9]+\./ { split($2, a, "."); sec = a[1] + 0; col = 0; hdr = 0; next }
  /^### 1\.15/ { sec = 0; col = 0; hdr = 0; next }
  /^\|/ {
    line = $0
    gsub(/\\\|/, "\001", line)           # an escaped pipe inside a cell is not a separator
    n = split(line, c, "|")
    if (col == 0) {
      for (i = 2; i < n; i++) if (trim(c[i]) == "Status") col = i
      hdr = 1
      next
    }
    if (hdr) { hdr = 0; next }          # the |---| separator
    if (sec >= 1 && sec <= 8) { st = trim(c[col]); tot[sec]++; cnt[sec, st]++ }
    next
  }
  { col = 0; hdr = 0 }
  END {
    split("Routes|Inertia pages|MCP surface (tools, resources, prompts)|Models and tables|Background work|Integrations|Middleware and cross-cutting|PHP tests (files)", name, "|")
    for (s = 1; s <= 8; s++) {
      printf "| %d. %s | %d | %d | %d | %d | %d |\n", s, name[s], tot[s], cnt[s, "done"], cnt[s, "partial"], cnt[s, "todo"], cnt[s, "n/a"]
      T += tot[s]; D += cnt[s, "done"]; P += cnt[s, "partial"]; O += cnt[s, "todo"]; N += cnt[s, "n/a"]
      other += tot[s] - cnt[s, "done"] - cnt[s, "partial"] - cnt[s, "todo"] - cnt[s, "n/a"]
    }
    printf "| **Total** | **%d** | **%d** | **%d** | **%d** | **%d** |\n", T, D, P, O, N
    if (other) printf "WARNING: %d rows have a Status other than done/partial/todo/n/a\n", other > "/dev/stderr"
  }' "$PARITY")
header='| Section | Total | done | partial | todo | n/a |
|---|---|---|---|---|---|'
printf '%s\n%s\n' "$header" "$summary"

if [ "$WRITE" = 1 ]; then
  table=$(printf '%s\n%s\n' "$header" "$summary")
  tests_line="Total Rust test functions: $t_total as run by \`cargo test\` (\`tools/reference/parity-check.sh\` counts the test attributes in \`tests/\` and \`src/\` plus the tests \`fixture_cases!\` generates)."
  tmp=$(mktemp)
  awk -v table="$table" -v tests_line="$tests_line" '
    /<!-- parity-summary:start -->/ { print; print table; skip = 1; next }
    /<!-- parity-summary:end -->/   { skip = 0 }
    /<!-- parity-tests:start -->/   { print; print tests_line; skip = 1; next }
    /<!-- parity-tests:end -->/     { skip = 0 }
    !skip { print }' "$PARITY" > "$tmp" && cat "$tmp" > "$PARITY"
  rm -f "$tmp"
  echo
  echo "rewrote the marked blocks of $PARITY"
fi

echo
echo "== PHP side (fixed, from docs/parity.md)"
echo "route:list entries 157 | tools 40 | resources 4 | prompts 3 | tables 48 | PHP test cases 533 in 94 files"
