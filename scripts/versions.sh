#!/usr/bin/env bash
# Versions: Rust (rust-toolchain.toml and its Alpine image), the base images (versions.env), the CALM CLI, and the tools
# (scripts/tools.txt). The Containerfile and .devcontainer/compose.yaml get the same values as their defaults.
#
#   scripts/versions.sh check                    the pinned and the latest version of everything
#   scripts/versions.sh update [name] [version]  update one, or all without a name
#                                                names: rust, alpine, devcontainer, calm, buildkit, tools
#
# GITHUB_TOKEN: optional, for a higher limit of the GitHub API. The devcontainer base is on dhi.io: crane uses your
# docker login. The crates and the GitHub Actions: Dependabot (.github/dependabot.yml).
# shellcheck source=lib.sh
. "$(dirname "$0")/lib.sh"
require curl jq crane

COMPONENTS=(rust alpine devcontainer calm buildkit)

pinned() { sed -nE "s/^$1=(.*)/\1/p" versions.env; }
# replace <file> <start of the line> <new line>
replace() {
  local tmp; tmp=$(mktemp)
  P=$2 L=$3 awk 'index($0, ENVIRON["P"]) == 1 { print ENVIRON["L"]; next } { print }' "$1" > "$tmp"
  cat "$tmp" > "$1"; rm -f "$tmp"
}
set_pin() {
  local old; old=$(pinned "$1")
  replace versions.env "$1=" "$1=$2"
  case $1 in
    BASE_RUST|BASE_ALPINE) replace Containerfile "ARG $1=" "ARG $1=$2" ;;
    DEVCONTAINER_BASE)
      O=$old N=$2 awk '{ i = index($0, ENVIRON["O"]); if (i) $0 = substr($0, 1, i - 1) ENVIRON["N"] substr($0, i + length(ENVIRON["O"])); print }' \
        .devcontainer/compose.yaml > .devcontainer/compose.yaml.new &&
        cat .devcontainer/compose.yaml.new > .devcontainer/compose.yaml && rm -f .devcontainer/compose.yaml.new ;;
  esac
}

github() {
  curl -fsSL --retry 3 ${GITHUB_TOKEN:+-H "Authorization: Bearer $GITHUB_TOKEN"} "https://api.github.com/repos/$1" ||
    die "GitHub API request failed: $1 (rate limit? set GITHUB_TOKEN)"
}

# with_digest <registry> <image>: the image with the digest it has now
with_digest() {
  local digest
  digest=$(crane digest "$(image_from "$1" "$2")") || die "$2: not found on $1"
  echo "$2@$digest"
}

# latest <component>: the newest stable version
latest() {
  local cur
  case $1 in
    rust) github rust-lang/rust/releases/latest | jq -r .tag_name ;;
    alpine) cur=$(pinned BASE_ALPINE); with_digest docker.io "${cur%@*}" ;;
    devcontainer) cur=$(pinned DEVCONTAINER_BASE); with_digest dhi.io "${cur%@*}" ;;
    calm) curl -fsSL --retry 3 https://registry.npmjs.org/@finos/calm-cli/latest | jq -r .version ;;
    buildkit) with_digest docker.io "moby/buildkit:$(github moby/buildkit/releases/latest | jq -r .tag_name)" ;;
  esac
}
# current <component>: the version as latest gives it
current() {
  case $1 in
    rust) toolchain ;;
    alpine) pinned BASE_ALPINE ;;
    devcontainer) pinned DEVCONTAINER_BASE ;;
    calm) pinned CALM_CLI_VERSION ;;
    buildkit) pinned BUILDKIT_IMAGE ;;
  esac
}

tool_lines() { grep -vE '^(#|$)' scripts/tools.txt; }
# tool_latest <repository>: the newest release of a tool. rustup has no GitHub releases.
tool_latest() {
  if [ "$1" = rust-lang/rustup ]; then
    curl -fsSL --retry 3 https://static.rust-lang.org/rustup/release-stable.toml | sed -nE "s/^version = '(.*)'$/\1/p"
  else github "$1/releases/latest" | jq -r .tag_name; fi
}

line() { # <name> <current> <latest>
  if [ "$2" = "$3" ]; then printf '%-26s %-28s %sup to date%s\n' "$1" "$2" "$C_GRN" "$C_OFF"
  else printf '%-26s %-28s %s-> %s%s\n' "$1" "$2" "$C_YEL" "$3" "$C_OFF"; fi
}

# short: an image reference without its repository and most of its digest
short() { sed -E 's/^.*:([^:@]+)@sha256:(.{12}).*/\1@\2/'; }

cmd_check() {
  local c tmp name version repo
  tmp=$(mktemp -d)
  # ask for everything at the same time
  for c in "${COMPONENTS[@]}"; do (latest "$c" > "$tmp/$c") & done
  while read -r name version _ repo _; do (tool_latest "$repo" > "$tmp/tool-$name") & done < <(tool_lines)
  wait
  for c in "${COMPONENTS[@]}"; do
    [ -s "$tmp/$c" ] || { warn "$c: no answer"; continue; }
    line "$c" "$(current "$c" | short)" "$(short < "$tmp/$c")"
  done
  while read -r name version _; do [ ! -s "$tmp/tool-$name" ] || line "$name" "$version" "$(cat "$tmp/tool-$name")"; done < <(tool_lines)
  rm -rf "$tmp"
}

update_one() {
  local c=$1 new=${2:-} cur tag node
  in_list "$c" "${COMPONENTS[@]}" || die "unknown component '$c' (${COMPONENTS[*]}, tools)"
  cur=$(current "$c")
  [ -n "$new" ] || new=$(latest "$c")
  [ -n "$new" ] || die "$c: no version found"
  [ "$new" != "$cur" ] || { info "$c: $cur is up to date"; return; }
  case $c in
    rust)
      [[ $new =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "rust: '$new' is not a version such as 1.100.1"
      github "rust-lang/rust/releases/tags/$new" >/dev/null || die "rust: there is no release $new"
      # the same kind of image, for the new version: library/rust:<version>-alpine3.23
      tag=$(pinned BASE_RUST | sed -E 's/@.*//; s/^[^:]*:[0-9.]+//')
      set_pin BASE_RUST "$(with_digest docker.io "library/rust:$new$tag")"
      replace rust-toolchain.toml 'channel = ' "channel = \"$new\"" ;;
    alpine)
      [[ $new == */* ]] || new=${cur%%:*}:$new
      [[ $new == *@sha256:* ]] || new=$(with_digest docker.io "$new")
      set_pin BASE_ALPINE "$new" ;;
    devcontainer)
      [[ $new == */* || $new == *:* ]] || new=${cur%%:*}:$new
      [[ $new == *@sha256:* ]] || new=$(with_digest dhi.io "$new")
      set_pin DEVCONTAINER_BASE "$new" ;;
    calm)
      [[ $new =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "calm: '$new' is not a version such as 1.77.0"
      replace versions.env CALM_CLI_VERSION= "CALM_CLI_VERSION=$new"
      # and the newest build of its Node image, with the same tag
      node=$(pinned CALM_NODE_IMAGE)
      set_pin CALM_NODE_IMAGE "$(with_digest docker.io "${node%@*}")" ;;
    buildkit)
      [[ $new == */* ]] || new=moby/buildkit:$new
      [[ $new == *@sha256:* ]] || new=$(with_digest docker.io "$new")
      set_pin BUILDKIT_IMAGE "$new" ;;
  esac
  ok "$c: $cur -> $new"
}

update_tools() {
  local name version repo new changed=0 tmp
  while read -r name version _ repo _; do
    new=$(tool_latest "$repo")
    [ -n "$new" ] && [ "$new" != "$version" ] || continue
    tmp=$(mktemp)
    N=$name V=$new awk '$1 == ENVIRON["N"] { $2 = ENVIRON["V"] } { print }' scripts/tools.txt > "$tmp"
    cat "$tmp" > scripts/tools.txt; rm -f "$tmp"
    ok "$name: $version -> $new"; changed=1
  done < <(tool_lines)
  if [ "$changed" = 1 ]; then scripts/tools.sh checksums; else info "tools: up to date"; fi
}

cmd_update() {
  local c
  case ${1:-all} in
    all) for c in "${COMPONENTS[@]}"; do update_one "$c"; done; update_tools ;;
    tools) update_tools ;;
    *) update_one "$1" "${2:-}" ;;
  esac
}

case ${1:-} in
  check) cmd_check ;;
  update) cmd_update "${2:-}" "${3:-}" ;;
  *) usage ;;
esac
