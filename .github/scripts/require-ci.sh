#!/usr/bin/env bash
# Succeeds if CI has passed on main for the content of HEAD. It looks once and does not wait.
# The newest run that tested the same files counts: a commit that only touches documentation
# skips the tests, so its green run says nothing about the code.
# Clippy does not count, a hint must not hold back a release.
set -euo pipefail
scripts=$(dirname "$0")
hint="Re-run this job once CI is green on main."
running=

while read -r id sha; do
  git merge-base --is-ancestor "$sha" HEAD 2>/dev/null || continue
  changed=$("$scripts/changes.sh" "$sha" HEAD) || continue
  [ -z "$changed" ] || continue
  state=$(gh run view "$id" --json status,jobs --jq '.status as $run
    | [.jobs[] | select(.name | test("^(changes|test|licenses)"))]
    | if any(.status == "completed" and (.conclusion | IN("success", "skipped") | not)) then "failed"
      elif $run != "completed" and (length < 4 or any(.status != "completed")) then "running"
      elif any(.conclusion == "skipped") then "skipped"
      elif length >= 4 then "passed" else "failed" end' | tr -d '\r')
  case $state in
    passed) echo "CI has passed: run $id"; exit 0 ;;
    # An earlier run may have passed for the same files, for instance if only documentation followed.
    running) running=${running:-$id} ;;
    failed) echo "::error::CI did not pass: run $id. $hint"; exit 1 ;;
  esac
done < <(gh run list --workflow ci.yml --branch main --limit 100 --json databaseId,headSha,event \
  --jq '.[] | select(.event != "pull_request") | "\(.databaseId) \(.headSha)"' | tr -d '\r')

if [ -n "$running" ]; then
  echo "::error::CI is still running: run $running. $hint"
  exit 1
fi
echo "::error::CI has not run on main for this content. Start it with: gh workflow run ci.yml --ref main. $hint"
exit 1
