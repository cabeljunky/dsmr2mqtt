#!/usr/bin/env bash
# Release versions: yyyymm.index, the month of the release (UTC) and a number that starts at 0 in every month:
# 202612.0, 202612.1, ..., 202701.0. Every merge to main is a release (ADR-15); the Git tags are the record.
#
#   scripts/version.sh next [yyyymm]    the next version, from the tags of that month (default: this month)
#   scripts/version.sh check <version>  exit 0 when it is a valid version
set -euo pipefail

# next_version <yyyymm> [tag...]: one more than the highest index of that month among the tags, or index 0
next_version() {
  local month=$1 tag highest=-1
  shift
  for tag in "$@"; do
    if [[ ${tag} =~ ^${month}\.(0|[1-9][0-9]*)$ ]] && [ "${BASH_REMATCH[1]}" -gt "${highest}" ]; then
      highest=${BASH_REMATCH[1]}
    fi
  done
  echo "${month}.$((highest + 1))"
}

valid_version() { [[ $1 =~ ^[0-9]{4}(0[1-9]|1[0-2])\.(0|[1-9][0-9]*)$ ]]; }

main() {
  case ${1:-} in
    next)
      local month=${2:-$(date -u +%Y%m)} tags=()
      valid_version "${month}.0" || { echo "not a month yyyymm: ${month}" >&2; exit 1; }
      git rev-parse --git-dir >/dev/null 2>&1 || { echo "not a Git repository: the tags are the record of the versions" >&2; exit 1; }
      while IFS= read -r tag; do tags+=("${tag}"); done < <(git tag --list "${month}.*")
      next_version "${month}" ${tags[@]+"${tags[@]}"} ;;
    check)
      valid_version "${2:-}" || { echo "not a version yyyymm.index: '${2:-}'" >&2; exit 1; } ;;
    *) sed -n '2,/^set /p' "$0" | sed '$d; s/^# \{0,1\}//'; exit 2 ;;
  esac
}

# Sourced by tests/scripts.sh for the functions; run, it does its work
if [ "${BASH_SOURCE[0]}" = "$0" ]; then main "$@"; fi
