#!/usr/bin/env bash
# Publish the sdb-sql career grid.
#
#   scripts/publish.sh              # export + checked dry run
#   scripts/publish.sh --yes        # export + checked rsync
#   scripts/publish.sh --self-test  # fixture checks, no network
#
# The target and public URL come from SDB_PUBLISH_TARGET and
# SDB_PUBLISH_URL (environment or .env). Only those two values are ever
# printed; the rest of .env is never sourced or echoed. With a public URL
# the pages also get the site's own tags and files (R139 S3).
set -euo pipefail
cd "$(git rev-parse --show-toplevel)" || exit 1

# R130 S1 / R132 B2: the size cap on each public page, in KB (raw bytes).
PAGE_CAP_KB=512
mode=dry
self_test=0
key_only=0
bar_only=0
check_dir=""
check_bar=""
while [[ $# -gt 0 ]]; do
    case "$1" in
        --yes) mode=push; shift ;;
        --self-test) self_test=1; shift ;;
        --key) key_only=1; shift ;;
        --bar) bar_only=1; shift ;;
        --check)
            [[ $# -ge 3 ]] || { echo '[publish] --check needs a directory and a bar record' >&2; exit 2; }
            check_dir="$2"; check_bar="$3"; shift 3 ;;
        -h|--help)
            sed -n '1,12p' "$0"; exit 0 ;;
        *) echo "[publish] unknown argument: $1" >&2; exit 2 ;;
    esac
done

env_value() {
    local key="$1"
    if [[ -n "${!key:-}" ]]; then
        printf '%s' "${!key}"
    elif [[ -f .env ]]; then
        sed -n "s/^[[:space:]]*${key}=//p" .env | tail -1 | tr -d '\r'
    fi
}

# R65 F4: one key computation for the bar, the cell, the grid and the
# publish. This used to hash `graded-paths.txt` itself, including its
# `exclude-name`/`keep` data lines and `tests.rs`, so every publish asked
# for a record no bar ever wrote.
#
# R68 F1: the bar record is keyed by the grader paths only; `--key` stays
# the full key. A plumbing change moves the full key but needs no bar.
flake_key() {
    "$PWD/scripts/flake-bar.sh" --key
}

grader_key() {
    "$PWD/scripts/flake-bar.sh" --grader-key
}

bar_record() {
    if [[ -n "${SDB_BAR_RECORD:-}" ]]; then
        printf '%s' "$SDB_BAR_RECORD"
    else
        printf '%s/sdb-gates/flake-%s.txt' \
            "$(git rev-parse --path-format=absolute --git-common-dir)" "$(grader_key)"
    fi
}

# R51 F2 (R44-10): the binary owns the secret list. In a self-test or a
# fresh checkout without a release build, build the debug binary once.
secret_scan_bin() {
    if [[ -n "${SDB_BIN:-}" && -x "$SDB_BIN" ]]; then
        printf '%s' "$SDB_BIN"
        return 0
    fi
    if [[ -x "$PWD/target/release/subdollarbench" ]]; then
        printf '%s' "$PWD/target/release/subdollarbench"
        return 0
    fi
    if cargo build --quiet --bin subdollarbench >/dev/null 2>&1; then
        printf '%s' "$PWD/target/debug/subdollarbench"
        return 0
    fi
    return 1
}

validate_export() {
    local dir="$1" bar="$2" rc=0
    [[ -s "$dir/index.html" ]] || { echo "[publish] refusal: index.html missing" >&2; return 1; }
    [[ -s "$dir/results.html" ]] || { echo "[publish] refusal: results.html missing" >&2; return 1; }
    [[ -s "$dir/grid.json" ]] || { echo "[publish] refusal: grid.json missing" >&2; return 1; }
    # R71 F1 (R70-2): a size cap on each public page; R76 F2/F3: the
    # archived .45 report is a page too. R130 S1: the cap is 256 KB raw
    # (sized at 60 careers across 15 models; round 71's 150 KB held 30
    # careers across 10), and each page's gzip size is printed beside it.
    local page bytes gz
    local pages=(index.html results.html)
    [[ -f "$dir/results-45.html" ]] && pages+=(results-45.html)
    for page in "${pages[@]}"; do
        bytes=$(wc -c < "$dir/$page")
        if (( bytes > PAGE_CAP_KB * 1024 )); then
            echo "[publish] refusal: $page is $bytes bytes, over the $PAGE_CAP_KB KB cap" >&2
            return 1
        fi
        gz=$(gzip -9c "$dir/$page" | wc -c)
        echo "[publish] $page: $bytes bytes (gzip $gz), cap $PAGE_CAP_KB KB"
    done
    [[ -z "$(find "$dir" -type d -name runs -print -quit)" ]] || {
        echo "[publish] refusal: export contains runs/ logs or workspaces" >&2
        return 1
    }
    python3 - "$dir/grid.json" "$dir" <<'PY' || return 1
import json, os, sys
v = json.load(open(sys.argv[1]))
export_dir = sys.argv[2]
rules = v.get("ranked_rules") or []
current = v.get("current_rules")
if not rules:
    print("[publish] refusal: no ranked careers", file=sys.stderr)
    raise SystemExit(1)
if len(rules) != 1 or rules[0] != current:
    print("[publish] refusal: ranked careers are not all on the current rules: %r" % (rules,), file=sys.stderr)
    raise SystemExit(1)
if not int(v.get("ranked") or 0) > 0:
    print("[publish] refusal: no ranked careers", file=sys.stderr)
    raise SystemExit(1)
if int(v.get("ranked_rehearsal") or 0) > 0:
    print("[publish] refusal: a rehearsal or smoke cell is in the ranked set", file=sys.stderr)
    raise SystemExit(1)
# R75 F5: no empty board. An export with fewer than 3 models whose
# current-rules careers all finished is refused, so the public site keeps
# the last full bundle. An older binary has no ranked_models field; its
# models list is the whole export, and its export is the current board.
models = v.get("ranked_models")
if models is None:
    models = v.get("models") or []
earlier = v.get("earlier_models") or []
if not isinstance(models, list) or not models:
    print("[publish] refusal: no model with all its careers finished under %s" % current,
          file=sys.stderr)
    raise SystemExit(1)
# R101 C2: a ranked model needs its configured three finished careers.
model_careers = v.get("model_careers")
if isinstance(model_careers, dict):
    short = [m for m in models
             if m in model_careers and int(model_careers.get(m, 0) or 0) < 3]
    if short:
        print("[publish] refusal: %d ranked model(s) with fewer than 3 finished careers: %r"
              % (len(short), short), file=sys.stderr)
        raise SystemExit(1)
if not isinstance(earlier, list):
    print("[publish] refusal: earlier_models is not a list: %r" % (earlier,),
          file=sys.stderr)
    raise SystemExit(1)
# R76 F3: with the earlier .45 section the page has the new results and
# the earlier ones, clearly separated, so one complete .46 model is
# enough. Without the section the 3-model rule stands.
if len(models) < 3 and not earlier:
    print("[publish] refusal: %d model(s) with all their careers finished under %s "
          "(need 3, or 1 with the earlier section): %r"
          % (len(models), current, models), file=sys.stderr)
    raise SystemExit(1)
if earlier and not os.path.isfile(os.path.join(export_dir, "results-45.html")):
    print("[publish] refusal: the earlier section is set but results-45.html is missing",
          file=sys.stderr)
    raise SystemExit(1)
PY
    [[ -f "$bar" ]] || { echo "[publish] refusal: flake record missing ($bar)" >&2; return 1; }
    grep -q '^RESULT: PASS' "$bar" || {
        echo "[publish] refusal: flake record has no RESULT: PASS" >&2
        return 1
    }
    # R74 F3: the run audit gates the export; a waiver line closes a
    # finding and is printed.
    local audit_out audit_rc=0
    audit_out="$(scripts/run-audit.sh --check --export "$dir" 2>&1)" || audit_rc=$?
    printf '%s\n' "$audit_out"
    if [[ "$audit_rc" -ne 0 ]]; then
        echo "[publish] refusal: the run audit has open findings" >&2
        return 1
    fi
    # R138 P2: validated results only: no failed ticket on the current rules
    # with an open harness or unclear verdict (docs/verdict-waivers.txt
    # settles one). SDB_PUBLISH_VERDICT_AUDIT is the self-test's seam.
    local verdicts current open_list
    verdicts="${SDB_PUBLISH_VERDICT_AUDIT:-scripts/verdict-audit.sh}"
    current="$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1])).get("current_rules") or "")' "$dir/grid.json")"
    open_list="$("$verdicts" --runs-dir "${SDB_AUDIT_RUNS_DIR:-$PWD/runs}" --rules "$current" --json 2>/dev/null \
        | python3 -I -c '
import json, sys
try:
    d = json.load(sys.stdin)
except Exception:
    print("ERROR")
    raise SystemExit(0)
for f in d.get("findings") or []:
    if f.get("verdict") in ("harness", "unclear") and not f.get("waived"):
        print("%s ticket %s: %s" % (f.get("campaign"), f.get("stage"), f.get("verdict")))
')"
    if [[ "$open_list" == "ERROR" ]]; then
        echo "[publish] refusal: the verdict audit did not run" >&2
        return 1
    fi
    if [[ -n "$open_list" ]]; then
        echo "[publish] refusal: $(wc -l <<<"$open_list") open verdict(s) on $current:" >&2
        printf '  %s\n' "$open_list" | head -10 >&2
        return 1
    fi
    echo "[publish] verdict audit: every failed ticket's verdict is settled"
    local scanner out
    scanner="$(secret_scan_bin)" || {
        echo "[publish] refusal: no binary for the secret scan" >&2
        return 1
    }
    out="$(mktemp)"
    if ! "$scanner" portal --secret-scan "$dir" >"$out" 2>&1; then
        echo "[publish] refusal: secret scan found a match" >&2
        sed -n '1,8p' "$out" >&2
        rm -f "$out"
        return 1
    fi
    rm -f "$out"
    return "$rc"
}

# R139 S3: what the public site has and the export does not: the canonical
# link, the icons, the link-preview tags and the JSON-LD in each <head>, the
# files they name (deploy/site/), robots.txt and sitemap.xml. They are added
# here because the exported pages stay free of external links (the R69 F4
# test) and the GUI serves those pages too. No public URL: no change.
site_extras() {
    local dir="$1" url="$2" assets="$PWD/deploy/site" f
    [[ -n "$url" ]] || return 0
    for f in og-preview.png favicon.ico favicon.png; do
        [[ -s "$assets/$f" ]] || {
            echo "[publish] refusal: the site file $f is missing" >&2; return 1; }
    done
    python3 -I - "$dir" "$url" "$(date -u +%F)" <<'PY' || return 1
import html, json, os, re, sys

out, url, day = sys.argv[1:4]
if not re.fullmatch(r"https?://[A-Za-z0-9.-]+(:[0-9]+)?(/[A-Za-z0-9._~/-]*)?", url):
    print("[publish] refusal: SDB_PUBLISH_URL is not a plain http(s) URL", file=sys.stderr)
    raise SystemExit(1)
url = url.rstrip("/") + "/"
repo = "https://github.com/lubod/subdollarbench"
image = url + "og-preview.png"
pages = {
    "index.html": {
        "url": url,
        "title": "SubDollarBench \u2014 Autonomous Under-$1 LLM Benchmark",
        "description": "Budget LLMs build a SQL database, ticket by ticket, for at most "
                       "$0.99 per phase. Graded against SQLite.",
        "data": {
            "@context": "https://schema.org",
            "@type": "WebSite",
            "name": "SubDollarBench",
            "url": url,
            "description": "Autonomous under-$1 systems benchmark evaluating budget LLMs "
                           "building a SQL database from raw TCP sockets, graded against "
                           "SQLite.",
            "publisher": {"@type": "Organization", "name": "SubDollarBench", "url": repo},
        },
    },
    "results.html": {
        "url": url + "results.html",
        "title": "SubDollarBench Results & Rankings \u2014 Budget LLM Performance Graded "
                 "Against SQLite",
        "description": "How AI models did at building a SQL database on a budget: points "
                       "against dollars, every ticket by model, and what it cost.",
        "data": {
            "@context": "https://schema.org",
            "@type": "Dataset",
            "name": "SubDollarBench sdb-sql Results",
            "description": "Comprehensive benchmark evaluation results for budget LLMs "
                           "building an SQLite-compatible database server under strict "
                           "budget caps.",
            "url": url + "results.html",
            "license": repo + "/blob/master/LICENSE",
            "distribution": {
                "@type": "DataDownload",
                "encodingFormat": "application/json",
                "contentUrl": url + "grid.json",
            },
        },
    },
}
root = re.sub(r"^https?://[^/]+", "", url)
q = lambda s: html.escape(s, quote=True)
done = {}
for name, page in pages.items():
    path = os.path.join(out, name)
    with open(path, encoding="utf-8", newline="") as f:
        text = f.read()
    if text.count("</head>") != 1:
        print("[publish] refusal: %s has no single </head>" % name, file=sys.stderr)
        raise SystemExit(1)
    if 'rel="canonical"' in text:
        print("[publish] refusal: %s already has the site's tags" % name, file=sys.stderr)
        raise SystemExit(1)
    tags = ['<link rel="canonical" href="%s">' % q(page["url"]),
            '<link rel="icon" href="%sfavicon.ico" sizes="any">' % q(root),
            '<link rel="icon" href="%sfavicon.png" type="image/png">' % q(root)]
    tags += ['<meta property="%s" content="%s">' % (k, q(v)) for k, v in (
        ("og:type", "website"), ("og:url", page["url"]),
        ("og:site_name", "SubDollarBench"), ("og:image", image),
        ("og:image:width", "1200"), ("og:image:height", "630"))]
    tags += ['<meta name="%s" content="%s">' % (k, q(v)) for k, v in (
        ("twitter:card", "summary_large_image"), ("twitter:title", page["title"]),
        ("twitter:description", page["description"]), ("twitter:image", image))]
    data = json.dumps(page["data"], indent=2, ensure_ascii=False).replace("</", "<\\/")
    tags += ['<script type="application/ld+json">', data, "</script>"]
    done[path] = text.replace("</head>", "\n".join(tags) + "\n</head>")
# Both pages are checked before either is written.
for path, text in done.items():
    with open(path, "w", encoding="utf-8", newline="") as f:
        f.write(text)
with open(os.path.join(out, "robots.txt"), "w") as f:
    f.write("User-agent: *\nAllow: /\n\nSitemap: %ssitemap.xml\n" % url)
with open(os.path.join(out, "sitemap.xml"), "w") as f:
    f.write('<?xml version="1.0" encoding="UTF-8"?>\n'
            '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n')
    for name, priority in (("index.html", "1.0"), ("results.html", "0.8")):
        f.write("  <url>\n    <loc>%s</loc>\n    <lastmod>%s</lastmod>\n"
                "    <changefreq>daily</changefreq>\n    <priority>%s</priority>\n"
                "  </url>\n" % (pages[name]["url"], day, priority))
    f.write("</urlset>\n")
PY
    for f in og-preview.png favicon.ico favicon.png; do
        cp "$assets/$f" "$dir/$f" || return 1
    done
    echo "[publish] site tags and files added for the public URL"
}

# R44-9: a mistyped target must never be wiped by --delete. The target
# carries a marker the export writes too, so a normal --delete keeps it.
target_marker() {
    local target="$1"
    if [[ "$target" == *:* && "$target" != /* ]]; then
        local host="${target%%:*}" path="${target#*:}"
        ssh -o BatchMode=yes "$host" "test -f $(printf '%q' "$path")/.sdb-publish" 2>/dev/null
    else
        [[ -f "$target/.sdb-publish" ]]
    fi
}

deploy() {
    local dir="$1" target="$2" how="$3"
    # R138 P3: the export is built in a mktemp -d (mode 700), and rsync -a
    # copies that mode onto the target folder; a web server must read it.
    find "$dir" -type d -exec chmod 755 {} +
    find "$dir" -type f -exec chmod 644 {} +
    if [[ "$how" == "push" ]]; then
        if ! target_marker "$target"; then
            echo "[publish] refusal: the target has no .sdb-publish marker; refusing to rsync --delete there" >&2
            echo "[publish] create it first: ssh <host> 'touch <path>/.sdb-publish' (local: touch <dir>/.sdb-publish)" >&2
            return 1
        fi
        rsync -a --delete "$dir/" "$target"
    else
        local listing
        listing="$(rsync -an --delete --itemize-changes "$dir/" "$target")"
        printf '[publish] dry run (rsync -n):\n%s\n' "$listing"
        # A file in the export's own set is never deleted; any *deleting
        # line is therefore outside it and means the target is not ours.
        if grep -q '^\*deleting[[:space:]]' <<<"$listing"; then
            echo "[publish] refusal: the target holds files this export would delete:" >&2
            grep '^\*deleting[[:space:]]' <<<"$listing" >&2
            return 1
        fi
    fi
}

if [[ "$key_only" -eq 1 ]]; then
    flake_key
    exit 0
fi
if [[ "$bar_only" -eq 1 ]]; then
    bar_record
    exit 0
fi

if [[ -n "$check_dir" ]]; then
    validate_export "$check_dir" "$check_bar"
    exit $?
fi

if [[ "$self_test" -eq 1 ]]; then
    root="$(mktemp -d /tmp/sdb-publish-self-test.XXXXXX)"
    trap 'rm -rf "$root"' EXIT
    good="$root/good"
    target="$root/target"
    mkdir -p "$good" "$target"
    # Three careers, as grid.json below says; the run audit reads them here.
    printf '<html>board%s</html>\n' \
        "$(printf '<b title="campaign_fixture_%s">career</b>' one two three)" \
        > "$good/index.html"
    printf '<html>results</html>\n' > "$good/results.html"
    printf '{"careers":3,"ranked":3,"current_rules":"2026-10-19.42","ranked_rules":["2026-10-19.42"],"ranked_models":["m-one","m-two","m-three"],"fingerprint":"fp-binary","ranked_fingerprints":["fp-one"],"fingerprint_careers":{"fp-one":3},"model_careers":{"m-one":3,"m-two":3,"m-three":3}}\n' > "$good/grid.json"
    bar="$root/flake.txt"
    printf 'RESULT: PASS\n' > "$bar"
    # R138 P2: the verdict audit is a stub here: none open, or one open.
    printf '#!/bin/sh\necho %s\n' "'{\"findings\": [{\"verdict\": \"model\", \"waived\": false}]}'" > "$root/verdicts-none.sh"
    printf '#!/bin/sh\necho %s\n' "'{\"findings\": [{\"campaign\": \"campaign_x_p1\", \"stage\": \"7\", \"verdict\": \"unclear\", \"waived\": false}]}'" > "$root/verdicts-open.sh"
    chmod +x "$root/verdicts-none.sh" "$root/verdicts-open.sh"
    export SDB_PUBLISH_VERDICT_AUDIT="$root/verdicts-none.sh"

    validate_export "$good" "$bar" || { echo '[self-test] good export rejected' >&2; exit 1; }
    echo '[self-test] good export accepted'
    rc=0
    out="$(SDB_PUBLISH_VERDICT_AUDIT="$root/verdicts-open.sh" validate_export "$good" "$bar" 2>&1)" || rc=$?
    [[ "$rc" -ne 0 ]] || { echo '[self-test] an open verdict was published' >&2; exit 1; }
    grep -q 'campaign_x_p1 ticket 7: unclear' <<<"$out" || {
        echo "[self-test] the verdict refusal did not name the ticket: $out" >&2; exit 1; }
    echo '[self-test] R138 P2: an open verdict is refused, by name'

    # R101 C2: a ranked model with 2 finished careers is refused by name.
    short="$root/short-careers"
    cp -a "$good" "$short"
    python3 - "$short/grid.json" <<'PY'
import json,sys
p=sys.argv[1]; v=json.load(open(p))
v["model_careers"]["m-one"]=2
json.dump(v,open(p,"w"))
PY
    rc=0
    out="$(validate_export "$short" "$bar" 2>&1)" || rc=$?
    [[ "$rc" -ne 0 ]] || { echo '[self-test] a 2-career model was accepted' >&2; exit 1; }
    grep -q 'fewer than 3 finished careers' <<<"$out" || {
        echo "[self-test] the short-career refusal did not say why: $out" >&2; exit 1; }
    echo '[self-test] a 2-career model is refused'

    # R71 F1 / R130 S1: a page over the cap is refused, naming the page
    # and its size; a 200 KB page passes the size check.
    big="$root/big"
    cp -a "$good" "$big"
    python3 - "$big/index.html" <<'PY'
import sys
open(sys.argv[1], "w").write("x" * (513 * 1024))
PY
    rc=0
    out="$(validate_export "$big" "$bar" 2>&1)" || rc=$?
    [[ "$rc" -ne 0 ]] || { echo '[self-test] 513 KB index.html accepted' >&2; exit 1; }
    grep -q 'index.html' <<<"$out" && grep -q '525312' <<<"$out" || {
        echo "[self-test] the size refusal did not name the page and size: $out" >&2
        exit 1
    }
    echo '[self-test] 513 KB index.html refused'
    mid="$root/mid"
    cp -a "$good" "$mid"
    python3 - "$mid/index.html" <<'PY'
import sys
open(sys.argv[1], "w").write("x" * (400 * 1024))
PY
    rc=0
    out="$(validate_export "$mid" "$bar" 2>&1)" || rc=$?
    if grep -q 'over the' <<<"$out"; then
        echo "[self-test] a 400 KB page was refused for its size: $out" >&2; exit 1
    fi
    grep -q 'index.html: 409600 bytes (gzip' <<<"$out" || {
        echo "[self-test] the size line did not print raw and gzip: $out" >&2; exit 1; }
    echo '[self-test] 400 KB index.html passes the size check, with its gzip size'

    mixed="$root/mixed"
    cp -a "$good" "$mixed"
    python3 - "$mixed/grid.json" <<'PY'
import json,sys
p=sys.argv[1]; v=json.load(open(p))
v["ranked_fingerprints"]=["fp-one","fp-two"]
json.dump(v,open(p,"w"))
PY
    validate_export "$mixed" "$bar" || {
        echo '[self-test] two fingerprints under one rules version were refused' >&2; exit 1; }
    echo '[self-test] two fingerprints accepted'

    rules="$root/rules"
    cp -a "$good" "$rules"
    python3 - "$rules/grid.json" <<'PY'
import json,sys
p=sys.argv[1]; v=json.load(open(p))
v["ranked_rules"]=["2026-10-19.42","2026-10-19.43"]
json.dump(v,open(p,"w"))
PY
    if validate_export "$rules" "$bar" >/dev/null 2>&1; then
        echo '[self-test] mixed rules versions were accepted' >&2; exit 1
    fi
    echo '[self-test] mixed rules versions refused'

    # R75 F5: 2 complete models refuse, 3 pass (the good export).
    two="$root/two-models"
    cp -a "$good" "$two"
    python3 - "$two/grid.json" <<'PY'
import json,sys
p=sys.argv[1]; v=json.load(open(p))
v["ranked_models"]=["m-one","m-two"]
json.dump(v,open(p,"w"))
PY
    rc=0
    out="$(validate_export "$two" "$bar" 2>&1)" || rc=$?
    [[ "$rc" -ne 0 ]] || { echo '[self-test] 2 complete models were accepted' >&2; exit 1; }
    grep -q '2 model(s) with all their careers finished' <<<"$out" || {
        echo "[self-test] the 2-model refusal did not name the count: $out" >&2
        exit 1
    }
    echo '[self-test] 2 complete models refused, 3 pass'

    # R76 F3: 0 complete .46 models refuse; 1 with the earlier section
    # passes; 1 alone refuses; the section needs its archived page.
    zero="$root/zero-models"
    cp -a "$good" "$zero"
    python3 - "$zero/grid.json" <<'PY'
import json,sys
p=sys.argv[1]; v=json.load(open(p))
v["ranked_models"]=[]
json.dump(v,open(p,"w"))
PY
    if validate_export "$zero" "$bar" >/dev/null 2>&1; then
        echo '[self-test] 0 complete models were accepted' >&2; exit 1
    fi
    echo '[self-test] 0 complete models refused'

    one="$root/one-model"
    cp -a "$good" "$one"
    python3 - "$one/grid.json" <<'PY'
import json,sys
p=sys.argv[1]; v=json.load(open(p))
v["ranked_models"]=["m-one"]
v["earlier_models"]=["old-one"]
json.dump(v,open(p,"w"))
PY
    printf '<html>old results</html>\n' > "$one/results-45.html"
    validate_export "$one" "$bar" || {
        echo '[self-test] 1 complete model with the earlier section was refused' >&2
        exit 1
    }
    echo '[self-test] 1 complete model with the earlier section accepted'

    one_alone="$root/one-alone"
    cp -a "$good" "$one_alone"
    python3 - "$one_alone/grid.json" <<'PY'
import json,sys
p=sys.argv[1]; v=json.load(open(p))
v["ranked_models"]=["m-one"]
json.dump(v,open(p,"w"))
PY
    if validate_export "$one_alone" "$bar" >/dev/null 2>&1; then
        echo '[self-test] 1 complete model without the earlier section was accepted' >&2
        exit 1
    fi
    echo '[self-test] 1 complete model without the earlier section refused'

    missing_45="$root/missing-45"
    cp -a "$one" "$missing_45"
    rm -f "$missing_45/results-45.html"
    if validate_export "$missing_45" "$bar" >/dev/null 2>&1; then
        echo '[self-test] an earlier section without results-45.html was accepted' >&2
        exit 1
    fi
    echo '[self-test] earlier section without results-45.html refused'

    wide="$root/wide"
    cp -a "$good" "$wide"
    python3 - "$wide/grid.json" <<'PY'
import json,sys
p=sys.argv[1]; v=json.load(open(p))
v["ranked_models"]=["new-%d" % i for i in range(10)]
v["earlier_models"]=["old-%d" % i for i in range(6)]
json.dump(v,open(p,"w"))
PY
    printf '<html>old results</html>\n' > "$wide/results-45.html"
    validate_export "$wide" "$bar" || {
        echo '[self-test] the 10+6 export was refused' >&2; exit 1; }
    echo '[self-test] 10 complete models with 6 earlier models accepted'

    rehearsal="$root/rehearsal"
    cp -a "$good" "$rehearsal"
    python3 - "$rehearsal/grid.json" <<'PY'
import json,sys
p=sys.argv[1]; v=json.load(open(p))
v["ranked_rehearsal"]=1
json.dump(v,open(p,"w"))
PY
    if validate_export "$rehearsal" "$bar" >/dev/null 2>&1; then
        echo '[self-test] ranked rehearsal was accepted' >&2; exit 1
    fi
    echo '[self-test] ranked rehearsal refused'

    if validate_export "$good" "$root/no-such-bar" >/dev/null 2>&1; then
        echo '[self-test] missing bar was accepted' >&2; exit 1
    fi
    echo '[self-test] missing bar refused'

    # R74 F3: an open audit finding refuses; a waiver closes it and the
    # waiver line is printed.
    audit_runs="$root/audit-runs"
    audit_career="campaign_audit_bad_20261109_000000_w1"
    mkdir -p "$audit_runs/$audit_career"
    python3 - "$audit_runs/$audit_career/campaign.json" "$audit_career" <<'PY'
import json, sys
path, cid = sys.argv[1:3]
json.dump({
    "campaign_id": cid, "model": "audit", "phase": 1, "points": 8.0,
    "total_cost_usd": 1.0, "billed_usd": 1.0,
    "health": {"turns": 73, "tool_errors": 25, "ref_queries": 0,
               "ref_refused": 0, "empty_responses": 0, "billed_ratio": 1.0},
    "career": {"cells": [cid], "points": 8.0},
}, open(path, "w"))
PY
    audit_export="$root/audit-export"
    cp -a "$good" "$audit_export"
    printf '<html><b title="%s">x</b>%s</html>\n' "$audit_career" \
        "$(printf '<b title="campaign_fixture_%s">career</b>' two three)" \
        > "$audit_export/index.html"
    if ( export SDB_AUDIT_RUNS_DIR="$audit_runs" SDB_AUDIT_WAIVERS="$root/no-waiver"; \
        validate_export "$audit_export" "$bar" >/dev/null 2>&1 ); then
        echo '[self-test] an open audit finding was accepted' >&2; exit 1
    fi
    echo '[self-test] open audit finding refused'
    printf 'audit | tool-errors | operator | test\n' > "$root/audit-waivers.txt"
    out="$(export SDB_AUDIT_RUNS_DIR="$audit_runs" SDB_AUDIT_WAIVERS="$root/audit-waivers.txt"; \
        validate_export "$audit_export" "$bar" 2>&1)" || {
        echo '[self-test] a waived audit finding was refused' >&2
        printf '%s\n' "$out" >&2
        exit 1
    }
    grep -q '\[audit\] waiver:' <<<"$out" || {
        echo '[self-test] the audit waiver line was not printed' >&2
        printf '%s\n' "$out" >&2
        exit 1
    }
    echo '[self-test] waived audit finding passes and prints the waiver'

    while IFS='|' read -r planted value; do
        secret="$root/secret"
        rm -rf "$secret"
        cp -a "$good" "$secret"
        printf '%s\n' "$planted" > "$secret/note.txt"
        rc=0
        out="$(validate_export "$secret" "$bar" 2>&1)" || rc=$?
        [[ "$rc" -ne 0 ]] || {
            echo "[self-test] planted secret was accepted: $planted" >&2; exit 1
        }
        case "$out" in
            *"$value"*) echo '[self-test] the scan printed the secret value' >&2; exit 1 ;;
        esac
    done <<'EOF'
sk-or-v1-abcdefghijklmnop|abcdefghijklmnop
authorization: bearer bearerabc123XYZ|bearerabc123XYZ
OPENROUTER_API_KEY=sk-live-value|sk-live-value
EOF
    echo '[self-test] planted secrets refused without values'

    # R139 S3: the public site's tags and files.
    site="$root/site"
    mkdir -p "$site"
    for f in index results; do
        printf '<!DOCTYPE html><html><head><title>%s</title></head><body>x</body></html>\n' "$f" \
            > "$site/$f.html"
    done
    cp "$good/grid.json" "$site/grid.json"
    cp -a "$site" "$root/site-plain"
    cp -a "$site" "$root/site-slash"
    site_extras "$root/site-plain" ""
    diff -r "$site" "$root/site-plain" >/dev/null || {
        echo '[self-test] an export without a public URL was changed' >&2; exit 1; }
    echo '[self-test] R139 S3: no public URL, no change'
    site_extras "$site" "https://bench.example/sub" >/dev/null
    site_extras "$root/site-slash" "https://bench.example/sub/" >/dev/null
    diff -r "$site" "$root/site-slash" >/dev/null || {
        echo '[self-test] a trailing slash in the public URL changed the site' >&2; exit 1; }
    python3 -I - "$site" <<'PY' || exit 1
import json, os, re, sys

site, base = sys.argv[1], "https://bench.example/sub/"

def fail(why):
    print("[self-test] the public site: " + why, file=sys.stderr)
    raise SystemExit(1)

for name in ("og-preview.png", "favicon.ico", "favicon.png", "robots.txt", "sitemap.xml"):
    path = os.path.join(site, name)
    if not os.path.isfile(path) or not os.path.getsize(path):
        fail(name + " is missing")
own = {"index.html": base, "results.html": base + "results.html"}
every = ""
for name, page_url in own.items():
    text = open(os.path.join(site, name), encoding="utf-8").read()
    every += text
    head = text[:text.index("</head>")]
    for tag in ('rel="canonical"', 'href="/sub/favicon.ico"', 'href="/sub/favicon.png"',
                '"og:type"', '"og:url"', '"og:site_name"', '"og:image"', '"og:image:width"',
                '"og:image:height"', '"twitter:card"', '"twitter:title"',
                '"twitter:description"', '"twitter:image"', "application/ld+json"):
        if head.count(tag) != 1 or text.count(tag) != 1:
            fail("%s has %d of %s" % (name, text.count(tag), tag))
    if '<link rel="canonical" href="%s">' % page_url not in head:
        fail(name + " has the wrong canonical link")
    if re.search(r"&(?!amp;|quot;|#x27;|lt;|gt;)", re.sub(r"<script.*?</script>", "", head, flags=re.S)):
        fail(name + " has an unescaped &")
    data = json.loads(re.search(r'ld\+json">(.*?)</script>', head, re.S).group(1))
    if data["url"] != page_url:
        fail(name + " has the wrong JSON-LD url")
for name in ("robots.txt", "sitemap.xml"):
    every += open(os.path.join(site, name), encoding="utf-8").read()
for link in re.findall(r'https?://[^\s"<]+', every):
    if not link.startswith((base, "https://schema.org", "http://www.sitemaps.org/schemas/",
                            "https://github.com/lubod/subdollarbench")):
        fail("a link leaves the public URL: " + link)
PY
    echo '[self-test] R139 S3: each page has the site tags once, and the files are there'
    for bad in again nohead badurl; do
        rm -rf "$root/site-bad" "$root/site-before"
        cp -a "$root/site-plain" "$root/site-bad"
        bad_url="https://bench.example/"
        case "$bad" in
            again) cp "$site/results.html" "$root/site-bad/results.html"
                want="results.html already has" ;;
            nohead) printf '<html>x</html>\n' > "$root/site-bad/results.html"
                want="results.html has no single </head>" ;;
            badurl) bad_url='https://bench.example/"><b>'
                want="not a plain http(s) URL" ;;
        esac
        cp -a "$root/site-bad" "$root/site-before"
        rc=0
        out="$(site_extras "$root/site-bad" "$bad_url" 2>&1)" || rc=$?
        if [[ "$rc" -eq 0 ]] || ! grep -qF "$want" <<<"$out"; then
            echo "[self-test] the site tags ($bad) were not refused: $out" >&2; exit 1
        fi
        diff -r "$root/site-bad" "$root/site-before" >/dev/null || {
            echo "[self-test] a refused export ($bad) was changed" >&2; exit 1; }
    done
    echo '[self-test] R139 S3: a tagged page, a page without a head and a bad URL are refused'

    # R44-9: the export writes the marker; an unmarked target refuses a
    # push and is left untouched.
    printf 'sdb-publish\n' > "$good/.sdb-publish"
    if deploy "$good" "$target" push >/dev/null 2>&1; then
        echo '[self-test] an unmarked target was pushed' >&2; exit 1
    fi
    [[ -z "$(find "$target" -mindepth 1 -print -quit)" ]] || {
        echo '[self-test] a refused push wrote to the target' >&2; exit 1
    }
    echo '[self-test] unmarked target refused'
    printf 'sdb-publish\n' > "$target/.sdb-publish"
    # R138 P3: an export folder made by mktemp -d is 700; the target is not.
    chmod 700 "$good"
    chmod 600 "$good/index.html"
    deploy "$good" "$target" push
    [[ -f "$target/index.html" && -f "$target/results.html" && -f "$target/.sdb-publish" ]] || {
        echo '[self-test] --yes did not copy (or removed the marker)' >&2; exit 1
    }
    echo '[self-test] marked target pushed'
    [[ "$(stat -c %a "$target")" == "755" && "$(stat -c %a "$target/index.html")" == "644" ]] || {
        echo "[self-test] the pushed site is not world-readable: $(stat -c '%a %n' "$target" "$target/index.html" | tr '\n' ' ')" >&2; exit 1; }
    echo '[self-test] R138 P3: the pushed site is 755/644'
    printf 'stray\n' > "$target/stray.txt"
    rc=0
    if out="$(deploy "$good" "$target" dry 2>&1)"; then
        rc=0
    else
        rc=$?
    fi
    [[ "$rc" -ne 0 ]] || { echo '[self-test] stray target file was accepted' >&2; exit 1; }
    grep -q '\*deleting[[:space:]][[:space:]]*stray.txt' <<<"$out" || {
        echo '[self-test] dry run did not list the stray deletion' >&2; exit 1
    }
    [[ -f "$target/stray.txt" ]] || { echo '[self-test] dry run deleted' >&2; exit 1; }
    echo '[self-test] stray target file listed and refused'

    # R65 F4/R68 F1: a fixture repo. publish --key is the full key; the
    # default bar record is the grader key's. A plumbing edit moves the
    # full key and leaves the bar record where it is; a grader edit moves
    # the bar record too.
    fixture="$root/repo"
    mkdir -p "$fixture/src/cost" "$fixture/src/verifier" \
        "$fixture/src/sandbox" "$fixture/scripts"
    cp scripts/publish.sh scripts/flake-bar.sh scripts/graded-paths.txt \
        scripts/graded-filter.sh scripts/bar-proofs.sh scripts/bar-targets.sh \
        scripts/proof-map.sh scripts/bar-scheduler.sh scripts/long-test-lock.sh \
        scripts/run-audit.sh "$fixture/scripts/"
    git -C "$fixture" init -q
    git -C "$fixture" config user.email publish@example.com
    git -C "$fixture" config user.name publish
    echo one > "$fixture/src/x.rs"
    echo "pub const P: u32 = 1;" > "$fixture/src/cost/x.rs"
    echo "pub fn v() {}" > "$fixture/src/verifier/x.rs"
    echo one > "$fixture/src/sandbox/tests.rs"
    echo lock > "$fixture/Cargo.lock"
    git -C "$fixture" add -A
    git -C "$fixture" commit -qm one
    echo two > "$fixture/src/sandbox/tests.rs"
    git -C "$fixture" add -A
    git -C "$fixture" commit -qm "edit tests.rs"
    pubkey="$(cd "$fixture" && scripts/publish.sh --key)"
    flakekey="$(cd "$fixture" && scripts/flake-bar.sh --key)"
    [[ "$pubkey" == "$flakekey" ]] || {
        echo "[self-test] publish key $pubkey != flake key $flakekey" >&2; exit 1; }
    graderkey="$(cd "$fixture" && scripts/flake-bar.sh --grader-key)"
    fixture_gates="$(cd "$fixture" && git rev-parse --path-format=absolute --git-common-dir)/sdb-gates"
    fixture_record="$fixture_gates/flake-$graderkey.txt"
    mkdir -p "$fixture_gates"
    printf 'RESULT: PASS\n' > "$fixture_record"
    fixture_bar="$(cd "$fixture" && scripts/publish.sh --bar)"
    [[ "$fixture_bar" == "$fixture_record" ]] || {
        echo "[self-test] default bar record $fixture_bar != $fixture_record" >&2; exit 1; }
    echo '[self-test] publish key matches the bar and its record validates'

    # A plumbing edit: the full key moves, the grader key and its bar
    # record stay.
    echo "pub const P: u32 = 2;" > "$fixture/src/cost/x.rs"
    git -C "$fixture" add -A
    git -C "$fixture" commit -qm plumbing
    plumbing_key="$(cd "$fixture" && scripts/publish.sh --key)"
    [[ "$plumbing_key" != "$pubkey" ]] || {
        echo '[self-test] a plumbing edit kept the full key' >&2; exit 1; }
    [[ "$(cd "$fixture" && scripts/flake-bar.sh --grader-key)" == "$graderkey" ]] || {
        echo '[self-test] a plumbing edit moved the grader key' >&2; exit 1; }
    [[ "$(cd "$fixture" && scripts/publish.sh --bar)" == "$fixture_record" ]] || {
        echo '[self-test] a plumbing edit moved the bar record' >&2; exit 1; }
    echo '[self-test] a plumbing edit keeps the bar record'

    # A grader edit: the grader key and the bar record move.
    echo "pub fn v() { let _ = 1; }" > "$fixture/src/verifier/x.rs"
    git -C "$fixture" add -A
    git -C "$fixture" commit -qm grader
    graderkey2="$(cd "$fixture" && scripts/flake-bar.sh --grader-key)"
    [[ "$graderkey2" != "$graderkey" ]] || {
        echo '[self-test] a grader edit kept the grader key' >&2; exit 1; }
    fixture_bar="$(cd "$fixture" && scripts/publish.sh --bar)"
    [[ "$fixture_bar" == "$fixture_gates/flake-$graderkey2.txt" ]] || {
        echo "[self-test] a grader edit did not move the bar record ($fixture_bar)" >&2
        exit 1; }
    printf 'RESULT: PASS\n' > "$fixture_bar"
    scan_bin="$(secret_scan_bin)"
    ( cd "$fixture" && SDB_BIN="$scan_bin" SDB_BAR_RECORD= \
        scripts/publish.sh --check "$good" "$fixture_bar" ) || {
        echo '[self-test] the keyed bar record was refused without SDB_BAR_RECORD' >&2; exit 1; }
    echo '[self-test] a grader edit moves the bar record and validates'
    # The pre-push hook lists every file for the secret scan; it never
    # reads graded-paths.txt, so it is not a key reader.
    needle="git ls-""tree"
    if grep -rn "$needle" scripts/ \
        | grep -vE '^scripts/(flake-bar|graded-filter)\.sh:|^scripts/hooks/'; then
        echo '[self-test] a private graded-path key computation remains' >&2; exit 1
    fi
    echo '[self-test] no private key computation remains'

    echo '[self-test] PASS'
    exit 0
fi

target="$(env_value SDB_PUBLISH_TARGET)"
url="$(env_value SDB_PUBLISH_URL)"
[[ -n "$target" ]] || { echo '[publish] refusal: SDB_PUBLISH_TARGET is not set' >&2; exit 1; }

bin="${SDB_BIN:-$PWD/target/release/subdollarbench}"
[[ -x "$bin" ]] || { echo "[publish] refusal: binary not found: $bin" >&2; exit 1; }
export="$(mktemp -d /tmp/sdb-publish.XXXXXX)"
trap 'rm -rf "$export"' EXIT
runs="${SDB_RUNS_DIR:-$PWD/runs}"
"$bin" portal --runs-dir "$runs" --out "$export" >/dev/null
printf 'sdb-publish\n' > "$export/.sdb-publish"
site_extras "$export" "$url" || exit 1
bar="$(bar_record)"
validate_export "$export" "$bar" || exit 1
echo "[publish] export checks passed"
du -sh "$export" | awk '{print "[publish] size: " $1}'
deploy "$export" "$target" "$mode"
if [[ -n "$url" ]]; then
    echo "[publish] $url"
else
    echo "[publish] SDB_PUBLISH_URL is unset"
fi
