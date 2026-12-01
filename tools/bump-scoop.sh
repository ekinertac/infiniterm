#!/bin/sh
# Points the Scoop manifest (bucket/infiniterm.json in the public
# ekinertac/scoop-bucket) at a new Windows release, so
# `scoop install infiniterm/infiniterm` and `scoop update` get the zip that
# was just published. Called by tools/publish-windows.sh after the upload;
# Scoop is the Windows installer (2026-12-01: no paid certificate, and the
# app has no updater on Windows, so Scoop also does the updates).
#
# The whole manifest is generated here from the release's latest-windows.json:
# this script is its only source, so an edit made in the bucket by hand is
# overwritten by the next release.
#
#   tools/bump-scoop.sh <latest-windows.json>
#   DRY_RUN=1 tools/bump-scoop.sh ...   print the manifest, change nothing
#
# Writes through the GitHub contents API, one commit, no clone, as
# tools/bump-cask.sh does. tools/test-bump-scoop.sh checks the output.
set -eu
[ $# -eq 1 ] || { echo "usage: bump-scoop.sh <latest-windows.json>" >&2; exit 2; }
[ -f "$1" ] || { echo "bump-scoop: no such file: $1" >&2; exit 2; }
bucket=ekinertac/scoop-bucket
path=bucket/infiniterm.json

new=$(python3 -I - "$1" <<'PY'
import json, sys
# utf-8-sig: Windows PowerShell may write the manifest with a byte order mark.
m = json.load(open(sys.argv[1], encoding="utf-8-sig"))
for key in ("version", "build", "url", "sha256"):
    if not m.get(key):
        sys.exit(f"bump-scoop: the manifest has no {key}")
name = m["url"].rsplit("/", 1)[1]
if not name.endswith(".zip"):
    sys.exit(f"bump-scoop: the url is not a zip: {m['url']}")
repo = "https://github.com/ekinertac/infiniterm"
feed = f"{repo}/releases/latest/download/latest-windows.json"
print(json.dumps({
    "version": m["version"],
    "description": "Terminal, editor and diff cards on an infinite zoomable canvas. Experimental on Windows.",
    "homepage": "https://infiniterm.app",
    "license": {"identifier": "Proprietary", "url": f"{repo}/blob/master/LICENSE.txt"},
    "architecture": {"64bit": {
        "url": m["url"],
        "hash": m["sha256"],
        "extract_dir": name[: -len(".zip")],
    }},
    "bin": "ift.exe",
    "shortcuts": [["infiniterm.exe", "infiniterm"]],
    "checkver": {"url": feed, "regex": r"infiniterm-([\d.]+)-(?<build>\d+)-x86_64\.zip"},
    "autoupdate": {"architecture": {"64bit": {
        "url": f"{repo}/releases/download/v$version/infiniterm-$version-$matchBuild-x86_64.zip",
        "hash": {"url": feed, "jsonpath": "$.sha256"},
        "extract_dir": "infiniterm-$version-$matchBuild-x86_64",
    }}},
}, indent=4))
PY
)

if [ -n "${DRY_RUN:-}" ]; then
    printf '%s\n' "$new"
    exit 0
fi
version=$(printf '%s' "$new" | python3 -I -c 'import json,sys; print(json.load(sys.stdin)["version"])')
content=$(printf '%s\n' "$new" | base64 | tr -d '\n')
# The file's blob id, needed to replace it; absent the first time.
blob=$(gh api "repos/$bucket/contents/$path" --jq .sha 2>/dev/null) || blob=
old=$(gh api "repos/$bucket/contents/$path" --jq .content 2>/dev/null | tr -d '\n') || old=
if [ -n "$blob" ] && [ "$old" = "$content" ]; then
    echo "bump-scoop: $path already at $version"
    exit 0
fi
gh api -X PUT "repos/$bucket/contents/$path" \
    -f message="infiniterm $version" -f content="$content" ${blob:+-f sha="$blob"} --jq .commit.html_url
echo "bump-scoop: $bucket $path -> $version"
