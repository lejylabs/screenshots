#!/usr/bin/env bash
# Waits until a workflow has passed on main for the content of HEAD. That is the newest run whose
# commit has the same relevant files, because a commit that changes none of them starts no run.
#   require-run.sh <workflow file> code|dependencies [<regular expression for the jobs that count>]
set -euo pipefail
workflow=$1 scope=$2 jobs=${3:-.}
scripts=$(dirname "$0")

find_run() {
  local id sha changed
  while read -r id sha; do
    git merge-base --is-ancestor "$sha" HEAD 2>/dev/null || continue
    changed=$("$scripts/changes.sh" "$scope" "$sha" HEAD) || continue
    if [ -z "$changed" ]; then echo "$id"; return; fi
  done < <(gh run list --workflow "$workflow" --branch main --limit 100 --json databaseId,headSha,event \
    --jq '.[] | select(.event != "pull_request") | "\(.databaseId) \(.headSha)"' | tr -d '\r')
}

missing=0
while true; do
  run=$(find_run)
  if [ -z "$run" ]; then
    # A tag can arrive a moment before the run on main is registered.
    missing=$((missing + 1))
    if [ "$missing" -ge "${ATTEMPTS:-10}" ]; then
      echo "::error::$workflow has not run on main for this content. Start it with: gh workflow run $workflow --ref main. Then re-run this job."
      exit 1
    fi
  else
    state=$(gh run view "$run" --json jobs | jq -r --arg jobs "$jobs" '[.jobs[] | select(.name | test($jobs))]
      | if any(.status == "completed" and .conclusion != "success") then "failed"
        elif length > 0 and all(.conclusion == "success") then "passed" else "waiting" end' | tr -d '\r')
    case $state in
      passed) echo "$workflow has passed: run $run"; exit 0 ;;
      failed) echo "::error::$workflow did not pass: run $run. Re-run this job once it has."; exit 1 ;;
    esac
  fi
  sleep 20
done
