#!/usr/bin/env bash
# The container image of dsmr2mqtt (Containerfile), with the pinned base images of versions.env through the mirrors of .env.
#
#   scripts/image.sh build [tag]       build it for PLATFORM (.env; default: this machine); default tag: dsmr2mqtt:dev
#   scripts/image.sh push <version>    tag dsmr2mqtt:dev as IMAGE_REPOSITORY:<version>-<arch>, and push it
#   scripts/image.sh index <version>   IMAGE_REPOSITORY:<version> and :latest for amd64, arm64 and armv7 (after a push of each)
#
# VERSION (environment): the release, yyyymm.index, that the program in the image reports; without it, "dev".
# PLATFORM: linux/amd64, linux/arm64 or linux/arm/v7 (a Raspberry Pi with a 32-bit OS). Another architecture than the
# computer's is cross-compiled: the build needs no QEMU. Its test does: Docker Desktop has it, and Linux gets it with
# docker run --privileged --rm tonistiigi/binfmt --install arm.
# CARGO_REGISTRY_MIRROR_TOKEN (environment): the token of CARGO_REGISTRY_MIRROR, given to the build as a secret.
# shellcheck source=lib.sh
. "$(dirname "$0")/lib.sh"

LOCAL=dsmr2mqtt:dev
ARCHES=(amd64 arm64 armv7)

# arch: the architecture of the image, as in its tag
arch() {
  case ${PLATFORM:-} in
    linux/amd64) echo amd64 ;; linux/arm64) echo arm64 ;; linux/arm/v7) echo armv7 ;;
    '') case $(uname -m) in x86_64|amd64) echo amd64 ;; aarch64|arm64) echo arm64 ;; *) die "no image for a $(uname -m) machine" ;; esac ;;
    *) die "PLATFORM '$PLATFORM': use linux/amd64, linux/arm64 or linux/arm/v7" ;;
  esac
}
repository() { [ -n "${IMAGE_REPOSITORY:-}" ] || die "IMAGE_REPOSITORY is empty: set it in .env"; echo "$IMAGE_REPOSITORY"; }
version() { scripts/version.sh check "${1:-}" >&2 || exit 1; echo "$1"; }

cmd_build() {
  local tag=${1:-$LOCAL} arg args=()
  arch >/dev/null
  NO_DEVCONTAINER=1 require "$ENGINE"
  [ -z "${VERSION:-}" ] || version "$VERSION" >/dev/null
  while IFS= read -r arg; do args+=("$arg"); done < <(image_args)
  "$ENGINE" build --file Containerfile --tag "$tag" ${PLATFORM:+--platform "$PLATFORM"} "${args[@]}" .
  ok "image $tag, version ${VERSION:-dev}, $(arch)"
}

cmd_push() {
  local repo v a
  # one at a time: a die in $(...) only ends the subshell
  repo=$(repository); v=$(version "${1:-}"); a=$(arch)
  NO_DEVCONTAINER=1 require "$ENGINE"
  "$ENGINE" tag "$LOCAL" "$repo:$v-$a"
  "$ENGINE" push "$repo:$v-$a"
  ok "pushed $repo:$v-$a"
}

cmd_index() {
  local repo v a sources=()
  repo=$(repository); v=$(version "${1:-}")
  NO_DEVCONTAINER=1 require docker
  for a in "${ARCHES[@]}"; do sources+=("$repo:$v-$a"); done
  docker buildx imagetools create --tag "$repo:$v" --tag "$repo:latest" "${sources[@]}"
  ok "pushed $repo:$v and :latest (${ARCHES[*]})"
}

case ${1:-} in
  build) shift; cmd_build "$@" ;;
  push) cmd_push "${2:-}" ;;
  index) cmd_index "${2:-}" ;;
  *) usage ;;
esac
