#!/bin/sh
# Checks tools/bump-scoop.sh with DRY_RUN: no network, nothing changed. The
# manifest it writes must name the release's zip, checksum and folder, and a
# manifest with a field missing must be refused.
set -eu
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fails=0
check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; fails=1; fi; }

url=https://github.com/ekinertac/infiniterm/releases/download/v9.8.7/infiniterm-9.8.7-1234-x86_64.zip
printf '\357\273\277{"version":"9.8.7","build":1234,"url":"%s","sha256":"abc123"}' "$url" > "$tmp/m.json"
DRY_RUN=1 tools/bump-scoop.sh "$tmp/m.json" > "$tmp/out.json"
field() { python3 -I -c 'import json,sys; v=json.load(open(sys.argv[1]))
for k in sys.argv[2].split("."): v=v[int(k)] if k.isdigit() else v[k]
print(v)' "$tmp/out.json" "$1"; }

check "version" '[ "$(field version)" = 9.8.7 ]'
check "url" '[ "$(field architecture.64bit.url)" = "$url" ]'
check "hash" '[ "$(field architecture.64bit.hash)" = abc123 ]'
check "extract_dir is the zip without .zip" '[ "$(field architecture.64bit.extract_dir)" = infiniterm-9.8.7-1234-x86_64 ]'
check "ift is on PATH" '[ "$(field bin)" = ift.exe ]'
check "autoupdate keeps the build number" 'field autoupdate.architecture.64bit.url | grep -q "infiniterm-\$version-\$matchBuild-x86_64.zip"'

printf '{"version":"9.8.7","build":1234,"url":"%s"}' "$url" > "$tmp/nohash.json"
check "a manifest with no sha256 is refused" '! DRY_RUN=1 tools/bump-scoop.sh "$tmp/nohash.json" >/dev/null 2>&1'

exit $fails
