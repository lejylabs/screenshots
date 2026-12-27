#!/usr/bin/env bash
# Lists what changed between two commits, as far as a workflow cares about it.
# Keep "code" in line with the paths in rust.yml and "dependencies" with those in dependencies.yml.
set -euo pipefail
case $1 in
  code) paths=(. ':!*.md' ':!docs' ':!book' ':!LICENSE' ':!.gitignore' ':!.github') ;;
  dependencies) paths=(':(glob)**/Cargo.toml' Cargo.lock rust-toolchain.toml .cargo deny.toml
    config/vendored-upstream-advisories.json vendor xtask apps/installer .github/workflows/dependencies.yml) ;;
  *) echo "usage: changes.sh code|dependencies <from> <to>" >&2; exit 2 ;;
esac
git diff --name-only --no-renames "$2" "$3" -- "${paths[@]}"
