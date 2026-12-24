#!/usr/bin/env bash
# Run a command in the devcontainer: the service devcontainer of .devcontainer/compose.yaml, after compose.yaml (whose folder,
# the root, is that of the project: its .env and the paths), as VS Code and RustRover start it. Inside
# the devcontainer the command just runs. The image is built on first use, and again when its Containerfile changes.
#
#   scripts/devcontainer.sh <command> [argument...]
#   scripts/devcontainer.sh                            a shell
#
# Examples: scripts/devcontainer.sh scripts/build.sh pi        scripts/devcontainer.sh cargo test
# The settings of .env.example (but CONTAINER_ENGINE: the devcontainer has Docker), VERSION and the token of the crates
# mirror go along when they are set, so that one from the environment, such as PLATFORM=linux/arm/v7, is not lost.
# DEVCONTAINER_ENV names more variables to pass on. Only names: their values do not show in the command line.
# shellcheck source=lib.sh
. "$(dirname "$0")/lib.sh"

case ${1:-} in -h|--help) usage 0 ;; esac
[ $# -gt 0 ] || set -- bash -l
if in_devcontainer; then exec "$@"; fi

NO_DEVCONTAINER=1 require "$ENGINE"
passed=()
args=(compose --file compose.yaml --file .devcontainer/compose.yaml run --rm --build --quiet-build --quiet-pull)
# a terminal only when there is one, so that it also works in GitHub Actions
[ -t 0 ] && [ -t 1 ] || args+=(--no-TTY --interactive=false)
for name in $(sed -nE 's/^#? ?([A-Z][A-Z0-9_]*)=.*/\1/p' .env.example | grep -vx CONTAINER_ENGINE) \
  VERSION CARGO_REGISTRY_MIRROR_TOKEN ${DEVCONTAINER_ENV:-}; do
  [[ $name =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]] || die "DEVCONTAINER_ENV: not a variable name: $name"
  if [ -n "${!name:-}" ] && ! in_list "$name" ${passed[@]+"${passed[@]}"}; then
    passed+=("$name") args+=(--env "$name")
  fi
done
# The base of the devcontainer, from versions.env and .env: .devcontainer/compose.yaml reads it from the environment
export DEVCONTAINER_BASE REGISTRY_DHI_IO
# On Linux the files in the workspace keep the owner of the caller, and the group of the Docker socket gives access to
# Docker. Docker Desktop (Mac) keeps the owner by itself; there the socket gets the group docker, as devcontainer.json does.
if [ "$(uname -s)" = Linux ]; then
  args+=(--user "$(id -u):$(id -g)" --env HOME=/tmp)
  DOCKER_GID=$(stat -c %g /var/run/docker.sock 2>/dev/null || echo docker)
  export DOCKER_GID
  exec "$ENGINE" "${args[@]}" devcontainer "$@"
fi
# shellcheck disable=SC2016  # expanded in the devcontainer
exec "$ENGINE" "${args[@]}" devcontainer bash -c 'sudo chgrp docker /var/run/docker.sock 2>/dev/null || true; exec "$@"' devcontainer "$@"
