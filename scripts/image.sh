#!/usr/bin/env bash
# The container image of dsmr2mqtt (Containerfile), with the pinned base images of versions.env through the mirrors of .env.
#
#   scripts/image.sh build [tag]       build it for PLATFORM (.env; default: this machine); default tag: dsmr2mqtt:dev
#   scripts/image.sh stage             build it for PLATFORM once, with its SBOM and provenance, as the OCI layout
#                                      build/image-<arch>/, and load that into Docker as dsmr2mqtt:dev, for the test; checks
#                                      that Docker has exactly that image. Its digest goes to build/image-<arch>.digest
#   scripts/image.sh push <version>    push that staged image, as it is, to IMAGE_REPOSITORY by digest only, without a tag:
#                                      no new build, so what was tested is what is published (ADR-29)
#   scripts/image.sh index <version>   one multi-arch image, IMAGE_REPOSITORY:<version> and :latest, of the digests of amd64,
#                                      arm64 and armv7 in build/ (after a push of each); its digest to build/image.digest
#   scripts/image.sh sign <version>    sign that image and each of its platforms with cosign, and attach the VEX of
#                                      vex/dsmr2mqtt.openvex.json to each as a signed OpenVEX attestation: the platforms
#                                      as the multi-arch image has them, where a scanner of one platform looks
#
# stage builds with BuildKit in a container (BUILDKIT_IMAGE of versions.env, through the mirror of .env): the docker driver
# cannot attach the SBOM and the provenance (ADR-29). It trusts the CAs of certs/ca for the mirror and IMAGE_REPOSITORY.
# push copies the OCI layout with crane, which logs in with the docker login of the registry.
# cosign signs without a key in GitHub Actions (its OIDC token, logged in Sigstore's public log); elsewhere with the key of
# COSIGN_KEY (a file, or a KMS URI), or it asks for a browser login. COSIGN_ARGS: more flags of cosign sign and attest, such
# as --signing-config <file> of "cosign signing-config create" (no transparency log) for a test that should not be public.
# VERSION (environment): the release, yyyymm.index, that the program in the image reports; without it, "dev".
# PLATFORM: linux/amd64, linux/arm64 or linux/arm/v7 (a Raspberry Pi with a 32-bit OS). amd64 and arm/v7 are cross-compiled
# on any computer; arm64 builds on arm64, in QEMU on another computer (ADR-28). The test of another architecture needs QEMU:
# Docker Desktop has it, and Linux gets it with docker run --privileged --rm tonistiigi/binfmt --install arm,arm64.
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
BUILDER=dsmr2mqtt-publish
VEX=vex/dsmr2mqtt.openvex.json

# digest_of <file>: the sha256 digest in a file of build/
digest_of() {
  local d
  [ -f "$1" ] || die "no $1: push the image of each architecture first (scripts/image.sh push)"
  d=$(tr -d ' \n' < "$1")
  [[ $d =~ ^sha256:[0-9a-f]{64}$ ]] || die "$1: not a digest: '$d'"
  echo "$d"
}

# builder: the BuildKit in a container that the pushes use, with the CAs of certs/ca for the registries
builder() {
  local config="$ROOT/build/buildkitd.toml" host crt cas=()
  "$ENGINE" buildx inspect "$BUILDER" >/dev/null 2>&1 && return
  mkdir -p build
  : > "$config"
  for crt in certs/ca/*.crt; do [ -f "$crt" ] && cas+=("\"$ROOT/$crt\""); done
  if [ ${#cas[@]} -gt 0 ]; then
    for host in "$(mirror_of docker.io)" "${IMAGE_REPOSITORY:-}"; do
      host=${host%%/*}
      [ -n "$host" ] || continue
      printf '[registry."%s"]\n  ca = [%s]\n\n' "$host" "$(IFS=,; echo "${cas[*]}")" >> "$config"
    done
  fi
  "$ENGINE" buildx create --name "$BUILDER" --driver docker-container \
    --driver-opt "image=$(image_from docker.io "$BUILDKIT_IMAGE")" --buildkitd-config "$config" >/dev/null
  info "builder $BUILDER: $BUILDKIT_IMAGE"
}

cmd_build() {
  local tag=${1:-$LOCAL} arg args=()
  arch >/dev/null
  NO_DEVCONTAINER=1 require "$ENGINE"
  [ -z "${VERSION:-}" ] || version "$VERSION" >/dev/null
  while IFS= read -r arg; do args+=("$arg"); done < <(image_args)
  # --load: with a builder in a container (BUILDX_BUILDER) the image goes to Docker as well
  [ "$ENGINE" != docker ] || args+=(--load)
  "$ENGINE" build --file Containerfile --tag "$tag" ${PLATFORM:+--platform "$PLATFORM"} "${args[@]}" .
  ok "image $tag, version ${VERSION:-dev}, $(arch)"
}

# blob <layout> <digest>: the file of a blob in an OCI layout
blob() { echo "$1/blobs/sha256/${2#sha256:}"; }
# platform_manifest <layout> <index digest>: the digest of the one image in the index, beside its attestation manifest
platform_manifest() {
  jq -r '[.manifests[] | select(.platform.os != "unknown")] | if length == 1 then .[0].digest else error("not one image") end' \
    "$(blob "$1" "$2")"
}

cmd_stage() {
  local a dir arg args=() index manifest config id
  a=$(arch)
  NO_DEVCONTAINER=1 require docker jq tar
  [ -z "${VERSION:-}" ] || version "$VERSION" >/dev/null
  builder
  while IFS= read -r arg; do args+=("$arg"); done < <(image_args)
  dir=build/image-$a
  rm -rf "$dir" "$dir.tar" "$dir.digest"
  mkdir -p build
  docker buildx build --builder "$BUILDER" --file Containerfile ${PLATFORM:+--platform "$PLATFORM"} "${args[@]}" \
    --sbom=true --provenance=mode=max --output "type=oci,dest=$dir,tar=false,name=$LOCAL" .
  index=$(jq -r '.manifests[0].digest' "$dir/index.json")
  [ -f "$(blob "$dir" "$index")" ] || die "$dir: no blob of its index $index"
  manifest=$(platform_manifest "$dir" "$index") || die "$dir: not one image in $index"
  config=$(jq -r .config.digest "$(blob "$dir" "$manifest")")
  # the manifest.json of docker save next to it, so that Docker without the containerd image store loads it as well
  jq --arg c "blobs/sha256/${config#sha256:}" --arg t "$LOCAL" \
    '[{Config: $c, RepoTags: [$t], Layers: [.layers[].digest | "blobs/sha256/" + ltrimstr("sha256:")]}]' \
    "$(blob "$dir" "$manifest")" > "$dir/manifest.json"
  (cd "$dir" && tar --no-xattrs -cf "../image-$a.tar" oci-layout index.json manifest.json blobs)
  docker load --input "$dir.tar" >/dev/null
  # Docker has the image of the layout: its index (containerd image store) or its config (the classic store)
  id=$(docker image inspect "$LOCAL" --format '{{.Id}}')
  [ "$id" = "$index" ] || [ "$id" = "$config" ] || die "Docker has $LOCAL as $id, not the image of $dir ($index)"
  # for crane: the image index itself as index.json, so that it is pushed as it is, with this digest
  chmod u+w "$dir/index.json" && cp "$(blob "$dir" "$index")" "$dir/index.json"
  echo "$index" > "$dir.digest"
  ok "image $LOCAL, $index, version ${VERSION:-dev}, $a, with SBOM and provenance: test it, then push it"
}

cmd_push() {
  local repo v a dir digest manifest built pushed
  # one at a time: a die in $(...) only ends the subshell
  repo=$(repository); v=$(version "${1:-}"); a=$(arch)
  NO_DEVCONTAINER=1 require crane jq
  dir=build/image-$a
  digest=$(digest_of "$dir.digest")
  [ "$(jq -r '.mediaType' "$dir/index.json")" = application/vnd.oci.image.index.v1+json ] ||
    die "$dir: not a staged image (scripts/image.sh stage)"
  # the version that is built into it
  manifest=$(platform_manifest "$dir" "$digest")
  built=$(jq -r '.config.digest' "$(blob "$dir" "$manifest")")
  built=$(jq -r '.config.Labels["org.opencontainers.image.version"] // ""' "$(blob "$dir" "$built")")
  [ "$built" = "$v" ] || die "the staged image is version '$built', not $v: stage it with VERSION=$v"
  pushed=$(crane push --index "$dir" "$repo")
  [ "$pushed" = "$repo@$digest" ] || die "pushed $pushed, not the tested $repo@$digest"
  ok "pushed $repo@$digest ($a, version $v): the image that was tested, not built again"
}

cmd_index() {
  local repo v a sources=() digest
  repo=$(repository); v=$(version "${1:-}")
  NO_DEVCONTAINER=1 require docker
  for a in "${ARCHES[@]}"; do digest=$(digest_of "build/image-$a.digest"); sources+=("$repo@$digest"); done
  docker buildx imagetools create --tag "$repo:$v" --tag "$repo:latest" "${sources[@]}"
  digest=$(docker buildx imagetools inspect "$repo:$v" --format '{{.Manifest.Digest}}')
  echo "$digest" > build/image.digest
  ok "pushed $repo:$v and :latest, $digest (${ARCHES[*]})"
}

cmd_sign() {
  local repo v index d digests=() key=() extra=()
  repo=$(repository); v=$(version "${1:-}")
  NO_DEVCONTAINER=1 require cosign jq docker
  [ -f "$VEX" ] || die "no $VEX"
  index=$(digest_of build/image.digest)
  digests+=("$index")
  # the image of each platform in the index; not the attestation manifests (unknown/unknown) beside them
  while IFS= read -r d; do digests+=("$d"); done < <(docker buildx imagetools inspect "$repo@$index" --raw |
    jq -r '.manifests[] | select(.platform.os != "unknown") | .digest')
  [ ${#digests[@]} = $((${#ARCHES[@]} + 1)) ] || die "$repo@$index: not one image for each of ${ARCHES[*]}"
  [ -z "${COSIGN_KEY:-}" ] || key=(--key "$COSIGN_KEY")
  read -ra extra <<< "${COSIGN_ARGS:-}"
  key+=(${extra[@]+"${extra[@]}"})
  for d in "${digests[@]}"; do
    cosign sign --yes ${key[@]+"${key[@]}"} "$repo@$d"
    cosign attest --yes ${key[@]+"${key[@]}"} --type openvex --predicate "$VEX" "$repo@$d"
  done
  ok "signed $repo:$v and its ${#ARCHES[@]} platforms, with the VEX of $VEX"
}

case ${1:-} in
  build) shift; cmd_build "$@" ;;
  stage) cmd_stage ;;
  push) cmd_push "${2:-}" ;;
  index) cmd_index "${2:-}" ;;
  sign) cmd_sign "${2:-}" ;;
  *) usage ;;
esac
