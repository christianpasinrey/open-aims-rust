#!/usr/bin/env bash
# Mechanical counts behind docs/parity.md, derived from this repository alone.
# Usage: tools/reference/parity-check.sh   (run from anywhere inside the repo)
# Every number is a count, not a verdict: docs/parity.md decides what is `done`.
set -u
cd "$(dirname "$0")/../.."

LARAVEL="${LARAVEL_BIN:-$HOME/.laravel/bin/laravel}"
FIXTURE=tests/fixtures/php/mcp-tools-list.json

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
# A tool counts as ported when its name is a string literal in a file that implements `Tool`
# outside the protocol core (src/mcp).
impls=$(grep -rlE 'impl .*\bTool for' src --include=*.rs --exclude-dir=mcp 2>/dev/null || true)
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
echo "tests/ : $t_tests"
echo "src/   : $t_src (inline unit tests)"
echo "total  : $((t_tests + t_src))"

echo
echo "== PHP side (fixed, from docs/parity.md)"
echo "route:list entries 157 | tools 40 | resources 4 | prompts 3 | tables 48 | PHP test cases 533 in 94 files"
