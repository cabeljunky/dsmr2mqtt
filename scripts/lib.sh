# shellcheck shell=bash
# Helpers for the scripts of this repository. Use: . "$(dirname "$0")/lib.sh"   (from scripts/, tests/ or docs/tooling/)
#
# Goes to the root of the repository and reads the settings: .env, versions.env, then the defaults of .env.example; a
# variable that is already set wins. Gives:
#   log, info, ok, warn, err, die     messages; err does not stop, die does
#   usage [code]                      print the comment at the top of the script, and stop
#   require <tool>...                 go on when the tools are here; otherwise run the script again in the devcontainer
#   files [pattern...]                the files of the repository (Git's view when it is a Git checkout)
#   mirror_of, image_from             the registries of .env
#   TARGETS and its functions         the binaries of task build
# shellcheck disable=SC2034  # variables are used by the scripts that source this file
set -euo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
# the script that sources this, from the root, and its arguments: require may start it again in the devcontainer
SCRIPT=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")
SCRIPT=${SCRIPT#"$ROOT"/}
SCRIPT_ARGS=("$@")
cd "$ROOT"

if [ -t 1 ] && [ -z "${NO_COLOR:-}" ]; then
  C_RED=$'\033[31m' C_YEL=$'\033[33m' C_GRN=$'\033[32m' C_DIM=$'\033[2m' C_OFF=$'\033[0m'
else
  C_RED='' C_YEL='' C_GRN='' C_DIM='' C_OFF=''
fi

log()  { printf '%s\n' "$*"; }
info() { printf '%s%s%s\n' "$C_DIM" "$*" "$C_OFF"; }
ok()   { printf '%sOK%s    %s\n' "$C_GRN" "$C_OFF" "$*"; }
warn() { printf '%sWARN%s  %s\n' "$C_YEL" "$C_OFF" "$*" >&2; }
err()  { printf '%sERROR%s %s\n' "$C_RED" "$C_OFF" "$*" >&2; }
die()  { err "$*"; exit 1; }

# usage [exit code]: the comment block at the top of the calling script
usage() { awk 'NR > 1 && !/^#/ { exit } NR > 1 && !/^# shellcheck/ { sub(/^# ?/, ""); print }' "$0"; exit "${1:-2}"; }

# in_list <item> <list...>
in_list() { local x=$1 i; shift; for i in "$@"; do [ "$i" = "$x" ] && return 0; done; return 1; }

sha256() { if command -v sha256sum >/dev/null; then sha256sum "$@"; else shasum -a 256 "$@"; fi; }

in_devcontainer() { [ "${DSMR2MQTT_DEVCONTAINER:-}" = 1 ]; }

# require <tool>...: when a tool is missing here, run the whole script again in the devcontainer, which has every tool
# (ADR-27). Inside the devcontainer, or with NO_DEVCONTAINER=1, a missing tool stops the script.
require() {
  local t missing=()
  for t in "$@"; do command -v "$t" >/dev/null 2>&1 || missing+=("$t"); done
  [ ${#missing[@]} -gt 0 ] || return 0
  if ! in_devcontainer && [ -z "${NO_DEVCONTAINER:-}" ] && command -v "${CONTAINER_ENGINE:-docker}" >/dev/null 2>&1; then
    info "not installed here: ${missing[*]}; $SCRIPT runs in the devcontainer"
    exec "$ROOT/scripts/devcontainer.sh" "$SCRIPT" ${SCRIPT_ARGS[@]+"${SCRIPT_ARGS[@]}"}
  fi
  die "missing tool(s): ${missing[*]} (task tools:check; or run it in the devcontainer: task shell)"
}

# load_env <file>: export its KEY=value lines; variables that are already set win. The file is read, not run, so a value
# can hold any character.
load_env() {
  local line key value
  [ -f "$1" ] || return 0
  while IFS= read -r line || [ -n "$line" ]; do
    line=${line%$'\r'}
    [[ $line =~ ^[[:space:]]*(#|$) ]] && continue
    [[ $line =~ ^([A-Za-z_][A-Za-z0-9_]*)=(.*)$ ]] || die "$1: not a KEY=value line: ${line%%=*}"
    key=${BASH_REMATCH[1]} value=${BASH_REMATCH[2]}
    if [[ $value =~ ^\"(.*)\"$ || $value =~ ^\'(.*)\'$ ]]; then value=${BASH_REMATCH[1]}; fi
    [ -n "${!key+x}" ] || export "$key=$value"
  done < "$1"
}
load_env .env
load_env versions.env
load_env .env.example   # the defaults
# In GitHub Actions a release publishes to the GitHub Container Registry of the repository, unless ENV_FILE names another
if [ -z "${IMAGE_REPOSITORY:-}" ] && [ "${GITHUB_ACTIONS:-}" = true ] && [ -n "${GITHUB_REPOSITORY:-}" ]; then
  IMAGE_REPOSITORY=ghcr.io/$(printf '%s' "$GITHUB_REPOSITORY" | tr '[:upper:]' '[:lower:]')
  export IMAGE_REPOSITORY
fi
# pip and rustup read these themselves, and to them an empty one is no index: unset means the public one
for _mirror in PIP_INDEX_URL RUSTUP_DIST_SERVER; do [ -n "${!_mirror:-}" ] || unset "$_mirror"; done
unset _mirror
ENGINE=${CONTAINER_ENGINE:-docker}

# mirror_of <registry>: the registry, or its mirror of .env (REGISTRY_DOCKER_IO for docker.io)
mirror_of() {
  local var
  var="REGISTRY_$(printf '%s' "$1" | tr '[:lower:]' '[:upper:]' | tr -c 'A-Z0-9' '_')"
  printf '%s' "${!var:-$1}"
}
# image_from <registry> <image>: that image through the mirror of .env, such as docker.io library/debian:13-slim
image_from() { printf '%s/%s\n' "$(mirror_of "$1")" "$2"; }

# files [pattern...]: the files that are in Git or would be added; every file when this is not a Git checkout. A pattern
# with a / matches the path, as in Git ("dir/*" also matches deeper).
files() {
  if git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    git ls-files --cached --others --exclude-standard -- "$@"
    return
  fi
  local p args=()
  for p in "${@:-*}"; do case $p in */*) args+=(-o -path "./$p") ;; *) args+=(-o -name "$p") ;; esac; done
  find . \( -path ./.git -o -path ./target -o -path ./build -o -path ./.task -o -path ./.idea -o -path ./docs/tooling/.work \) -prune \
    -o -type f \( "${args[@]:1}" \) -print | sed 's#^\./##' | sort
}

# --- builds ------------------------------------------------------------------------------------------

# The binaries of task build: <name> <Rust target> [CPU]. The name is the suffix of build/dsmr2mqtt-<name>. Each is static
# (musl), so it runs on every Linux of its architecture, whatever its glibc. The linux-* ones run on every machine of their
# architecture; the rpi<n>-* ones are made for the CPU of that board (rustc -C
# target-cpu) and may not run on an older one: rpi5 uses instructions of ARMv8.2 that a Pi 3 or 4 does not have. The Pi 2
# v1.1 has a Cortex-A7 and only a 32-bit OS; a Pi 2 v1.2 has the Cortex-A53 of the Pi 3. tests/binaries.sh starts each one
# on a QEMU model of its CPU.
TARGETS=(
  "linux-arm64 aarch64-unknown-linux-musl"                # Raspberry Pi OS 64-bit: Pi 3, 4, 5, Zero 2
  "linux-armv7 armv7-unknown-linux-musleabihf"            # Raspberry Pi OS 32-bit: Pi 2 and newer
  "linux-amd64 x86_64-unknown-linux-musl"                 # PCs and servers
  "rpi2-armv7 armv7-unknown-linux-musleabihf cortex-a7"   # Pi 2, 32-bit
  "rpi3-arm64 aarch64-unknown-linux-musl cortex-a53"      # Pi 3 and Zero 2, 64-bit
  "rpi3-armv7 armv7-unknown-linux-musleabihf cortex-a53"  # Pi 3 and Zero 2, 32-bit
  "rpi4-arm64 aarch64-unknown-linux-musl cortex-a72"      # Pi 4, 400 and CM4, 64-bit
  "rpi4-armv7 armv7-unknown-linux-musleabihf cortex-a72"  # Pi 4, 400 and CM4, 32-bit
  "rpi5-arm64 aarch64-unknown-linux-musl cortex-a76"      # Pi 5, 500 and CM5, 64-bit
  "rpi5-armv7 armv7-unknown-linux-musleabihf cortex-a76"  # Pi 5, 500 and CM5, 32-bit
)
target_names() { local t; for t in "${TARGETS[@]}"; do echo "${t%% *}"; done; }
# target_of <name>: "<Rust target> [CPU]" of a binary
target_of() {
  local t
  for t in "${TARGETS[@]}"; do [ "${t%% *}" != "$1" ] || { echo "${t#* }"; return; }; done
  die "no target '$1' (have: $(target_names | paste -sd ' ' -), amd64, arm64, armv7, host, pi, all)"
}
rust_target() { local t; t=$(target_of "$1"); echo "${t%% *}"; }
# platform_of <Rust target>: the platform of the Containerfile for it, which picks where its build stage runs (ADR-28)
platform_of() {
  case $1 in
    x86_64-*) echo linux/amd64 ;; aarch64-*) echo linux/arm64 ;; armv7-*) echo linux/arm/v7 ;;
    *) die "no platform for the Rust target '$1'" ;;
  esac
}
target_cpu() { local t; t=$(target_of "$1"); [ "${t#* }" = "$t" ] || echo "${t#* }"; }
# host_target: the name of the binary for the machine that runs this
host_target() {
  case $(uname -m) in
    x86_64|amd64) echo linux-amd64 ;;
    aarch64|arm64) echo linux-arm64 ;;
    armv7l) echo linux-armv7 ;;
    *) die "no target for a $(uname -m) machine" ;;
  esac
}

# image_args: the build arguments and secret of the Containerfile, one per line: the pinned base images through the
# mirror of .env, the package mirrors, the version, and the token of the crates mirror as a secret (in no layer)
image_args() {
  printf '%s\n' --build-arg "REGISTRY_DOCKER_IO=$(mirror_of docker.io)" \
    --build-arg "BASE_RUST=$BASE_RUST" --build-arg "BASE_ALPINE=$BASE_ALPINE" \
    --build-arg "ALPINE_MIRROR=${ALPINE_MIRROR:-}" --build-arg "CARGO_REGISTRY_MIRROR=${CARGO_REGISTRY_MIRROR:-}" \
    --build-arg "VERSION=${VERSION:-dev}"
  [ -z "${CARGO_REGISTRY_MIRROR_TOKEN:-}" ] || printf '%s\n' --secret "id=cargo_mirror_token,env=CARGO_REGISTRY_MIRROR_TOKEN"
}

# toolchain: the Rust version of rust-toolchain.toml
toolchain() { sed -nE 's/^channel = "([^"]+)"$/\1/p' rust-toolchain.toml; }
# arg_default <file> <ARG>: the default of an ARG in a Containerfile
arg_default() { sed -nE "s/^ARG $2=(.*)$/\1/p" "$1" | head -n 1; }
