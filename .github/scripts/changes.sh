#!/usr/bin/env bash
# Lists the files that differ between two commits and can change a build, a test or a check.
#   changes.sh <from> <to>
set -euo pipefail
git diff --name-only --no-renames "$1" "$2" -- . ':!*.md' ':!docs' ':!book' ':!website' ':!LICENSE' ':!.gitignore' ':!.github'
# In vendor/ documentation counts too: the check fingerprints whole folders.
git diff --name-only --no-renames "$1" "$2" -- vendor .github/workflows/ci.yml .github/actions .github/scripts/changes.sh
