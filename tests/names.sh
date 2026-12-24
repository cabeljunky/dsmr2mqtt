#!/usr/bin/env bash
# Check the name of a branch and the title of a pull request (CONTRIBUTING.md#names):
#
#   tests/names.sh <branch> <title>
#
# Branch: <type>/<words-with-dashes>. Title: Conventional Commits, <type>[(<scope>)][!]: <what>, at most 72 characters.
# GitHub runs it on every pull request (.github/workflows/names.yml). Dependabot's branches are accepted as they are.
set -euo pipefail

TYPES='feat|fix|docs|test|ci|build|refactor|perf|chore|revert'
[ $# -eq 2 ] || { sed -n '2,/^set /p' "$0" | sed '$d; s/^# \{0,1\}//'; exit 2; }
branch=$1 title=$2 bad=0

if [[ ! ${branch} =~ ^dependabot/ ]] && [[ ! ${branch} =~ ^(${TYPES})/[a-z0-9]+(-[a-z0-9]+)*$ ]]; then
  echo "branch '${branch}': use <type>/<what>, lower case with -, type one of ${TYPES//|/ }" >&2
  bad=1
fi
if [[ ! ${title} =~ ^(${TYPES})(\([a-z0-9-]+\))?!?:\ [^[:space:]].*[^.]$ ]]; then
  echo "title '${title}': use <type>(<scope>): <what>, type one of ${TYPES//|/ }, no full stop at the end" >&2
  bad=1
elif [ "${#title}" -gt 72 ]; then
  echo "title: ${#title} characters, at most 72" >&2
  bad=1
fi
[ "${bad}" = 0 ] && echo "ok      ${branch}: ${title}"
exit "${bad}"
