#!/bin/bash
# Pictures taken by GitHub, all at once. Run in your worktree:
#   /home/user/wt/shots.sh <set> <list>      e.g. shots.sh light /path/light.txt
# Every line of the list is one picture: `name options of kepler-view`, e.g.
#   light_noon90 --years 5 --month 6 --hour 12 --distance 90 --quality high
# or, for a program of `crates/kepler-view/examples`: `name @program words {out}`, where {out} is the file.
# What is in the worktree counts, committed or not (new files too, ignored ones not). Pictures and logs
# come to the scratchpad as <name>.png and <name>.log. It waits; run it in the background.
set -euo pipefail
S=/tmp/claude-0/s/423989444645/scratchpad; R=repos/christianafram/project-kepler
set=$1; list=$(realpath "$2"); top=$(git rev-parse --show-toplevel); cd "$top"
[[ $set =~ ^[a-z0-9_-]+$ ]] || { echo "a set is named with a-z, 0-9, - and _"; exit 2; }
t=$(mktemp -d); trap 'rm -rf "$t"' EXIT
cp "$(git rev-parse --git-path index)" "$t/index"; export GIT_INDEX_FILE=$t/index
git add -A
put() { git update-index --add --cacheinfo "100644,$(git hash-object -w "$2"),$1"; }
grep -v '^#' "$list" | grep . > "$t/shots.txt"
grep -q ' @' "$t/shots.txt" && echo "--bins --examples" > "$t/build" || echo "--bin kepler-view" > "$t/build"
put shots.txt "$t/shots.txt"; put shots.build "$t/build"; put .github/workflows/shots.yml /home/user/wt/shots/shots.yml
c=$(git commit-tree "$(git write-tree)" -p HEAD -m "Pictures: $set (a branch to be thrown away)"); unset GIT_INDEX_FILE
git push -q -f origin "$c:refs/heads/shots/$set"
echo "pushed $c with $(wc -l < "$t/shots.txt") pictures"; run=
for _ in $(seq 240); do
  sleep 20
  run=$(gh api "$R/actions/runs?head_sha=$c&per_page=5" --jq '[.workflow_runs[]|select(.name=="shots")][0]|[.id,.status,.conclusion]|@tsv' 2>/dev/null) || continue
  read -r id status end <<< "$run"; [ "${status:-}" = completed ] && break
done
[ "${status:-}" = completed ] || { echo "not done after 80 minutes: $run"; exit 1; }
echo "run $id: $end"
if [ "$end" != success ]; then
  for j in $(gh api "$R/actions/runs/$id/jobs?per_page=50" --jq '.jobs[]|select(.conclusion=="failure")|.id'); do
    gh api "$R/actions/jobs/$j/logs" | sed 's/\x1b\[[0-9;]*m//g' | cut -c30- | grep -aE -A6 "^error|panicked" | head -40; done
fi
gh api "$R/actions/runs/$id/artifacts?per_page=50" --jq '.artifacts[]|select(.name|startswith("pictures"))|.id' | while read -r a; do
  gh api "$R/actions/artifacts/$a/zip" > "$t/$a.zip"
  python3 -I - "$t/$a.zip" "$S" <<'P'
import sys, zipfile, pathlib, re
for i in zipfile.ZipFile(sys.argv[1]).infolist():
    name = pathlib.PurePosixPath(i.filename).name
    if re.fullmatch(r'[\w.-]+\.(png|log)', name):
        pathlib.Path(sys.argv[2], name).write_bytes(zipfile.ZipFile(sys.argv[1]).read(i))
        if name.endswith('png'): print(sys.argv[2] + '/' + name)
P
done
