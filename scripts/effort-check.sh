#!/usr/bin/env bash
# R119 E2: refuse an effort the model does not offer, before any spend.
#
#   scripts/effort-check.sh <model> <effort> [--soft]
#   scripts/effort-check.sh --self-test
#
# OpenRouter's public /api/v1/models (no key) lists per model
# `reasoning.supported_efforts`. An effort missing from a non-null list is
# refused (exit 1): the harness would otherwise send a variant the provider
# rejects, and opencode's "Variant unavailable" path retries prose-only, so
# the cell would silently run at another level. A null list (every level
# accepted), a model without `supported_efforts`, or no `reasoning` field
# passes: that is how every cell ran before round 119.
#
# A failed fetch or an unlisted model stops the check (exit 1); with
# --soft (smoke and pilot cells) it only warns (exit 0).
#
# SDB_EFFORT_MODELS_JSON: a canned /api/v1/models response (self-test).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

check() {
    local model="$1" effort="$2" soft="$3" json
    json="$(mktemp)"
    # shellcheck disable=SC2064
    trap "rm -f '$json'" RETURN
    if [[ -n "${SDB_EFFORT_MODELS_JSON:-}" ]]; then
        cp "$SDB_EFFORT_MODELS_JSON" "$json"
    elif ! curl -fsS --max-time 20 https://openrouter.ai/api/v1/models -o "$json" 2>/dev/null; then
        if [[ "$soft" == "1" ]]; then
            echo "[effort-check] warning: cannot read OpenRouter's model list; $effort not checked for $model"
            return 0
        fi
        echo "[effort-check] FATAL: cannot read OpenRouter's model list; $effort not checked for $model" >&2
        return 1
    fi
    python3 -I - "$json" "$model" "$effort" "$soft" <<'PY'
import json, sys
path, model, effort, soft = sys.argv[1:5]
bare = model[len("openrouter/"):] if model.startswith("openrouter/") else model
level = effort.strip().lower()
if level in ("", "default", "auto"):
    level = "high"
def out(msg, ok):
    print(f"[effort-check] {msg}", file=sys.stdout if ok else sys.stderr)
    sys.exit(0 if ok else 1)
try:
    data = json.load(open(path)).get("data") or []
except Exception as e:
    out(f"{'warning' if soft == '1' else 'FATAL'}: the model list is not JSON ({e})", soft == "1")
row = next((m for m in data if m.get("id") == bare), None)
if row is None:
    out(f"{'warning' if soft == '1' else 'FATAL'}: {bare} is not in OpenRouter's model list", soft == "1")
reasoning = row.get("reasoning")
if not isinstance(reasoning, dict) or "supported_efforts" not in reasoning:
    out(f"{bare}: no effort list; {level} is not checked", True)
levels = reasoning.get("supported_efforts")
if levels is None:
    out(f"{bare}: every effort accepted; {level} ok", True)
if level in [str(x).lower() for x in levels]:
    out(f"{bare}: {level} is offered ({','.join(levels)})", True)
out(f"FATAL: {bare} does not offer effort {level}; it offers {','.join(levels)}", False)
PY
}

self_test() {
    local dir rc out
    dir="$(mktemp -d)"
    # shellcheck disable=SC2064
    trap "rm -rf '$dir'" RETURN
    cat > "$dir/models.json" <<'EOF'
{"data": [
 {"id": "baidu/ernie-5.5-flash-preview", "reasoning": {"supported_efforts": ["high", "medium", "low", "none"]}},
 {"id": "qwen/qwen4-35b-a3b", "reasoning": {"supported_efforts": ["xhigh", "high", "low", "none"]}},
 {"id": "meta/any-effort", "reasoning": {"supported_efforts": null}},
 {"id": "xiaomi/mimo-v2.6-flash", "reasoning": {"mandatory": false}},
 {"id": "old/no-reasoning"}
]}
EOF
    export SDB_EFFORT_MODELS_JSON="$dir/models.json"
    rc=0; out="$(check openrouter/baidu/ernie-5.5-flash-preview xhigh 0 2>&1)" || rc=$?
    [[ "$rc" -eq 1 && "$out" == *"offers high,medium,low,none"* ]] || {
        echo "[self-test] ernie xhigh was not refused with its list: rc=$rc $out" >&2; return 1; }
    echo "[self-test] ernie xhigh refused, naming high,medium,low,none"
    check openrouter/qwen/qwen4-35b-a3b xhigh 0 >/dev/null || {
        echo "[self-test] qwen xhigh was refused" >&2; return 1; }
    rc=0; check qwen/qwen4-35b-a3b max 0 >/dev/null 2>&1 || rc=$?
    [[ "$rc" -eq 1 ]] || { echo "[self-test] qwen max was accepted" >&2; return 1; }
    check openrouter/baidu/ernie-5.5-flash-preview "" 0 >/dev/null || {
        echo "[self-test] the default effort (high) was refused for ernie" >&2; return 1; }
    echo "[self-test] qwen xhigh accepted, qwen max refused, the default is high"
    check openrouter/meta/any-effort minimal 0 >/dev/null || {
        echo "[self-test] a null list refused minimal" >&2; return 1; }
    check openrouter/xiaomi/mimo-v2.6-flash high 0 >/dev/null || {
        echo "[self-test] a model without a list was refused" >&2; return 1; }
    check openrouter/old/no-reasoning high 0 >/dev/null || {
        echo "[self-test] a model without reasoning was refused" >&2; return 1; }
    echo "[self-test] a null list, no list and no reasoning field pass"
    rc=0; check openrouter/not/listed high 0 >/dev/null 2>&1 || rc=$?
    [[ "$rc" -eq 1 ]] || { echo "[self-test] an unlisted model passed a paid check" >&2; return 1; }
    check openrouter/not/listed high 1 >/dev/null || {
        echo "[self-test] an unlisted model stopped a soft check" >&2; return 1; }
    echo "not json" > "$dir/bad.json"
    export SDB_EFFORT_MODELS_JSON="$dir/bad.json"
    rc=0; check openrouter/qwen/qwen4-35b-a3b high 0 >/dev/null 2>&1 || rc=$?
    [[ "$rc" -eq 1 ]] || { echo "[self-test] a bad model list passed a paid check" >&2; return 1; }
    out="$(check openrouter/qwen/qwen4-35b-a3b high 1 2>&1)" || {
        echo "[self-test] a bad model list stopped a soft check" >&2; return 1; }
    [[ "$out" == *warning* ]] || { echo "[self-test] the soft check did not warn: $out" >&2; return 1; }
    echo "[self-test] an unlisted model or a bad list stops a paid check and warns in a soft one"
    unset SDB_EFFORT_MODELS_JSON
    echo "RESULT: PASS (effort-check self-test)"
}

case "${1:-}" in
    --self-test) self_test; exit $? ;;
    ""|-h|--help) sed -n '2,19p' "$0"; exit 2 ;;
esac
[[ $# -ge 2 ]] || { echo "usage: effort-check.sh <model> <effort> [--soft]" >&2; exit 2; }
soft=0
[[ "${3:-}" == "--soft" ]] && soft=1
check "$1" "$2" "$soft"
