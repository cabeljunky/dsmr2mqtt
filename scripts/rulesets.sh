#!/usr/bin/env bash
# The rulesets of .github/rulesets on GitHub (ADR-24): each file creates a ruleset, or updates the one with its name.
#
#   scripts/rulesets.sh apply [owner/repo]    default: the repository of this checkout (gh repo view)
#   scripts/rulesets.sh list [owner/repo]     the rulesets on GitHub, and which file each one comes from
#
# Needs gh, logged in as an admin of the repository: gh auth login. Run it again after a change of a file.
# shellcheck source=lib.sh
. "$(dirname "$0")/lib.sh"

DIR=.github/rulesets

repo() {
  if [ -n "${1:-}" ]; then
    [[ $1 =~ ^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]] || die "'$1': give the repository as owner/repo"
    echo "$1"
  else
    gh repo view --json nameWithOwner --jq .nameWithOwner
  fi
}
# name_of <file>: the name of the ruleset in a file
name_of() { sed -nE 's/^  "name": "([^"]+)",?$/\1/p' "$1" | head -n 1; }
# on_github <repo>: "<id> <name>" of each ruleset of the repository
on_github() { gh api "repos/$1/rulesets" --paginate --jq '.[] | "\(.id) \(.name)"'; }

cmd_apply() {
  local r file name id existing
  NO_DEVCONTAINER=1 require gh
  r=$(repo "${1:-}")
  existing=$(on_github "$r")
  for file in "$DIR"/*.json; do
    name=$(name_of "$file")
    [ -n "$name" ] || die "$file: no name"
    id=$(awk -v n="$name" '$2 == n { print $1; exit }' <<< "$existing")
    if [ -n "$id" ]; then
      gh api --method PUT "repos/$r/rulesets/$id" --input "$file" >/dev/null
      ok "updated ruleset $name of $r"
    else
      gh api --method POST "repos/$r/rulesets" --input "$file" >/dev/null
      ok "created ruleset $name of $r"
    fi
  done
}

cmd_list() {
  local r file name id names=()
  NO_DEVCONTAINER=1 require gh
  r=$(repo "${1:-}")
  for file in "$DIR"/*.json; do names+=("$(name_of "$file")"); done
  while read -r id name; do
    [ -n "$id" ] || continue
    if in_list "$name" "${names[@]}"; then log "$name ($id): from $DIR"; else log "$name ($id): not in $DIR"; fi
  done <<< "$(on_github "$r")"
}

case ${1:-} in
  apply) cmd_apply "${2:-}" ;;
  list) cmd_list "${2:-}" ;;
  *) usage ;;
esac
