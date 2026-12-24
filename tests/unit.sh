#!/usr/bin/env bash
# Tests of the scripts and the rules of the repository. They take seconds and need no Docker, Rust or network: cargo, the
# linkers, curl, crane, docker and uname are fakes, in a copy of the repository without your .env. Bash 3.2 or newer.
# The Rust code has its own tests: task test:rust.
#
#   tests/unit.sh
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
# jq and yq read the rulesets and workflows; without them, in the devcontainer
if ! command -v jq >/dev/null || ! command -v yq >/dev/null; then
  [ "${DSMR2MQTT_DEVCONTAINER:-}" != 1 ] || { echo "ERROR missing tool: jq or yq" >&2; exit 1; }
  exec scripts/devcontainer.sh tests/unit.sh
fi

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
failed=0 count=0
pass() { count=$((count + 1)); }
fail() { failed=$((failed + 1)) count=$((count + 1)); printf 'FAIL  %s\n' "$1" >&2; [ -z "${2:-}" ] || printf '%s\n' "$2" >&2; }
equal() { if [ "$2" = "$3" ]; then pass; else fail "$1" "      expected: $2
      got:      $3"; fi; }

# A copy without the .env of the developer, so the result is the same for everybody
mkdir "$TMP/repo" "$TMP/bin"
cp -R scripts validation versions.env .env.example rust-toolchain.toml Containerfile compose.yaml vex "$TMP/repo/"
mkdir -p "$TMP/repo/.devcontainer" && cp .devcontainer/compose.yaml "$TMP/repo/.devcontainer/"
mkdir -p "$TMP/repo/.github" && cp -R .github/workflows .github/actions .github/rulesets "$TMP/repo/.github/"
cp Cargo.lock "$TMP/repo/"
SHA=$(printf 'b%.0s' {1..64})
REAL_UNAME=$(command -v uname)

# --- fakes: they write down how they are called ------------------------------------------------------
cat > "$TMP/bin/curl" <<'EOF'
#!/bin/bash
echo "curl $*" >> "$HOME/calls"
for url; do :; done
case $url in
  *missing*|*/tags/0.0.0) exit 22 ;;
  *) echo '{}' ;;
esac
EOF
# crane push --index <layout> <repository>: <repository>@ the digest of its index.json, or FAKE_PUSHED
cat > "$TMP/bin/crane" <<'EOF'
#!/bin/bash
echo "crane $*" >> "$HOME/calls"
[ "$1" != digest ] || echo "sha256:$FAKE_SHA"
if [ "$1 $2" = "push --index" ]; then
  d=$(if command -v sha256sum >/dev/null; then sha256sum "$3/index.json"; else shasum -a 256 "$3/index.json"; fi | cut -d' ' -f1)
  echo "$4@${FAKE_PUSHED:-sha256:$d}"
fi
EOF
# docker build --output: a "binary" that says how it was built. A push gets a digest of its platform, the index one of a's.
cat > "$TMP/bin/docker" <<'EOF'
#!/bin/bash
echo "docker $*" >> "$HOME/calls"
[ "$1 $2" != "buildx inspect" ] || exit 1
if [ "$1 $2 $3" = "buildx imagetools inspect" ]; then
  # --raw: the index of the three platforms, each with its attestation manifest; else the digest of the index
  if [ "${*: -1}" = --raw ]; then
    printf '{"manifests": ['
    for c in 4 5 6; do
      printf '{"digest": "sha256:%s", "platform": {"os": "linux"}}, ' "$(printf '%064d' 0 | tr 0 "$c")"
      printf '{"digest": "sha256:%s", "platform": {"os": "unknown"}}%s' "$(printf '%064d' 0 | tr 0 "$((c + 3))")" "$([ "$c" = 6 ] || echo ,)"
    done
    printf ']}\n'
  else printf 'sha256:%064d\n' 0 | tr 0 a; fi
  exit
fi
# load: nothing; image inspect: the id of the last image, or FAKE_LOADED (another image than the one of the layout)
if [ "$1" = load ]; then exit; fi
if [ "$1 $2" = "image inspect" ]; then echo "${FAKE_LOADED:-$(cat "$HOME/image-id")}"; exit; fi
sha() { if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1; }
# put <layout> <file>: the file as a blob of the layout; prints its digest
put() { local d; d=$(sha "$2"); mv "$2" "$1/blobs/sha256/$d"; echo "sha256:$d"; }
dest='' oci='' target='' cpu='' platform='' version=dev
while [ $# -gt 0 ]; do
  case $1 in
    --output) case $2 in type=local,dest=*) dest=${2#type=local,dest=} ;; type=oci,dest=*) oci=${2#type=oci,dest=}; oci=${oci%%,*} ;; esac ;;
    --platform) platform=$2 ;;
    --build-arg) case $2 in RUST_TARGET=*) target=${2#*=} ;; TARGET_CPU=*) cpu=${2#*=} ;; VERSION=*) version=${2#*=} ;; esac ;;
  esac
  shift
done
if [ -n "$dest" ]; then mkdir -p "$dest"; echo "binary for $target${cpu:+ on $cpu}" > "$dest/dsmr2mqtt"; fi
# an OCI layout as BuildKit writes it: index.json around an index of the image and its attestation manifest
if [ -n "$oci" ]; then
  mkdir -p "$oci/blobs/sha256"; echo '{"imageLayoutVersion": "1.0.0"}' > "$oci/oci-layout"
  printf 'layer of %s' "$platform" > "$oci/l"; layer=$(put "$oci" "$oci/l")
  printf '{"config": {"Labels": {"org.opencontainers.image.version": "%s"}}}' "$version" > "$oci/c"; config=$(put "$oci" "$oci/c")
  printf '{"mediaType": "application/vnd.oci.image.manifest.v1+json", "config": {"digest": "%s"}, "layers": [{"digest": "%s"}]}' \
    "$config" "$layer" > "$oci/m"; manifest=$(put "$oci" "$oci/m")
  printf '{"mediaType": "application/vnd.oci.image.index.v1+json", "manifests": [{"digest": "%s", "platform": {"os": "linux"}}, %s]}' \
    "$manifest" '{"digest": "sha256:0", "platform": {"os": "unknown"}}' > "$oci/i"; index=$(put "$oci" "$oci/i")
  printf '{"manifests": [{"digest": "%s"}]}' "$index" > "$oci/index.json"
  echo "$config" > "$HOME/image-id"
fi
EOF
cat > "$TMP/bin/cosign" <<'EOF'
#!/bin/bash
echo "cosign $*" >> "$HOME/calls"
EOF
# gh: the repository of the checkout, and on GitHub only the ruleset protect-main (id 7)
cat > "$TMP/bin/gh" <<'EOF'
#!/bin/bash
echo "gh $*" >> "$HOME/calls"
case "$*" in
  "repo view"*) echo owner/dsmr2mqtt ;;
  "api repos/"*"/rulesets --paginate"*) echo "7 protect-main" ;;
esac
EOF
# jq: written down, and then the real one, for the scripts that read JSON with it
REAL_JQ=$(command -v jq)
# shellcheck disable=SC2016  # expanded by the fake
printf '#!/bin/bash\necho "jq $*" >> "$HOME/calls"\nexec %q "$@"\n' "$REAL_JQ" > "$TMP/bin/jq"
for tool in shellcheck hadolint yamllint; do
  # shellcheck disable=SC2016  # expanded by the fake
  printf '#!/bin/bash\necho "%s $*" >> "$HOME/calls"\n' "$tool" > "$TMP/bin/$tool"
done
cat > "$TMP/bin/uname" <<EOF
#!/bin/bash
case \$1 in
  -s) [ -z "\${FAKE_OS:-}" ] || { echo "\$FAKE_OS"; exit; } ;;
  -m) [ -z "\${FAKE_CPU:-}" ] || { echo "\$FAKE_CPU"; exit; } ;;
esac
exec $REAL_UNAME "\$@"
EOF
chmod +x "$TMP"/bin/*

# run <VAR=value...> -- <command>: in the copy, with only these settings
run() {
  local vars=()
  while [ "$1" != -- ]; do vars+=("$1"); shift; done
  shift
  rm -f "$TMP/calls"; touch "$TMP/calls"
  (cd "$TMP/repo" && env -i PATH="$TMP/bin:$PATH" HOME="$TMP" FAKE_SHA="$SHA" ${vars[@]+"${vars[@]}"} "$@" 2>&1)
}
# rejects <what> <part of the message> <VAR=value...> -- <command>
rejects() {
  local what=$1 message=$2 out; shift 2
  if out=$(run "$@"); then fail "accepted: $what" "$out"
  elif [[ $out == *"$message"* ]]; then pass
  else fail "$what: wrong message" "$out"; fi
}
called() { if grep -qF -- "$2" "$TMP/calls"; then pass; else fail "$1" "$(cat "$TMP/calls")"; fi; }
not_called() { if grep -qF -- "$2" "$TMP/calls"; then fail "$1" "$(cat "$TMP/calls")"; else pass; fi; }
pin() { sed -n "s/^$1=//p" "$TMP/repo/versions.env"; }

# --- the binaries (task build) -------------------------------------------------------------------------
out=$(run -- scripts/build.sh) || fail "build of the Raspberry Pi binaries" "$out"
called "the binaries come from the Alpine stage binary of the Containerfile" "docker build --file Containerfile --target binary"
called "the binaries are built with the pins of the image" "--build-arg BASE_RUST=$(pin BASE_RUST)"
equal "task build makes static binaries of both Raspberry Pi OS variants" \
  "binary for aarch64-unknown-linux-musl|binary for armv7-unknown-linux-musleabihf" \
  "$(cat "$TMP/repo/build/dsmr2mqtt-linux-arm64")|$(cat "$TMP/repo/build/dsmr2mqtt-linux-armv7")"
equal "task build makes binaries for the CPU of a Raspberry Pi 2, 3, 4 and 5, for the OS variants they have" \
  "rpi2-armv7 rpi3-arm64 rpi3-armv7 rpi4-arm64 rpi4-armv7 rpi5-arm64 rpi5-armv7" \
  "$(find "$TMP/repo/build" -name 'dsmr2mqtt-rpi*' -exec basename {} \; | sed 's/dsmr2mqtt-//' | sort | xargs)"
equal "the binary of a Raspberry Pi 5 is built for its Cortex-A76" "binary for aarch64-unknown-linux-musl on cortex-a76" \
  "$(cat "$TMP/repo/build/dsmr2mqtt-rpi5-arm64")"
equal "the binary of a Raspberry Pi 2 is built for its Cortex-A7, 32-bit" \
  "binary for armv7-unknown-linux-musleabihf on cortex-a7" "$(cat "$TMP/repo/build/dsmr2mqtt-rpi2-armv7")"
called "the arm64 binaries are built on arm64, where the linker has the fix of the Cortex-A53" \
  "--platform linux/arm64 --build-arg RUST_TARGET=aarch64-unknown-linux-musl --build-arg TARGET_CPU=cortex-a53"
called "the armv7 binaries are built for arm/v7, cross-compiled on the build machine" \
  "--platform linux/arm/v7 --build-arg RUST_TARGET=armv7-unknown-linux-musleabihf"
equal "the build stage of arm64 runs on arm64, that of amd64 and arm/v7 on the build machine" \
  "FROM --platform=\$BUILDPLATFORM \${REGISTRY_DOCKER_IO}/\${BASE_RUST} AS rust-amd64|FROM --platform=\$BUILDPLATFORM \${REGISTRY_DOCKER_IO}/\${BASE_RUST} AS rust-arm|FROM \${REGISTRY_DOCKER_IO}/\${BASE_RUST} AS rust-arm64|FROM rust-\${TARGETARCH} AS build" \
  "$(grep -E '^FROM .*(AS rust-|AS build$)' "$TMP/repo/Containerfile" | paste -sd '|' -)"
rm -rf "$TMP/repo/build"
run -- scripts/build.sh arm64 >/dev/null || fail "build of the arm64 binaries"
equal "task build -- arm64 makes only the arm64 binaries, for a runner of that architecture" \
  "linux-arm64 rpi3-arm64 rpi4-arm64 rpi5-arm64" \
  "$(find "$TMP/repo/build" -name 'dsmr2mqtt-*' -exec basename {} \; | sed 's/dsmr2mqtt-//' | sort | xargs)"
rm -rf "$TMP/repo/build"
run -- scripts/build.sh amd64 armv7 >/dev/null || fail "build of the amd64 and armv7 binaries"
equal "task build -- amd64 armv7 makes the others" \
  "linux-amd64 linux-armv7 rpi2-armv7 rpi3-armv7 rpi4-armv7 rpi5-armv7" \
  "$(find "$TMP/repo/build" -name 'dsmr2mqtt-*' -exec basename {} \; | sed 's/dsmr2mqtt-//' | sort | xargs)"
rm -rf "$TMP/repo/build"
run FAKE_CPU=x86_64 VERSION=2026.12.3 -- scripts/build.sh host >/dev/null || fail "build for the host"
equal "a binary for the machine itself" "binary for x86_64-unknown-linux-musl" "$(cat "$TMP/repo/build/dsmr2mqtt-linux-amd64")"
called "the binaries report the version of the release" "--build-arg VERSION=2026.12.3"
rejects "a target that does not exist" "no target 'riscv64'" -- scripts/build.sh riscv64
rejects "a version that is not a release" "not a version yyyy.m.index" VERSION=1.2.3 -- scripts/build.sh host

# --- the devcontainer --------------------------------------------------------------------------------
equal "in the devcontainer a command just runs" "hello" "$(run DSMR2MQTT_DEVCONTAINER=1 -- scripts/devcontainer.sh echo hello)"
not_called "in the devcontainer, no Docker" "docker"
run FAKE_OS=Linux -- scripts/devcontainer.sh scripts/build.sh pi >/dev/null || fail "devcontainer on Linux"
called "task build runs in the devcontainer service of .devcontainer/compose.yaml, after compose.yaml for its .env" \
  "docker compose --file compose.yaml --file .devcontainer/compose.yaml run --rm --build --quiet-build --quiet-pull --no-TTY --interactive=false"
called "on Linux the files keep the owner of the caller" "--user $(id -u):$(id -g) --env HOME=/tmp devcontainer scripts/build.sh pi"
run FAKE_OS=Darwin PLATFORM=linux/arm/v7 VERSION=2026.12.0 SOME_TOKEN=x DEVCONTAINER_ENV="SOME_TOKEN VERSION" \
  -- scripts/devcontainer.sh cargo test >/dev/null || fail "devcontainer on a Mac"
not_called "on a Mac Docker Desktop keeps the owner" "--user"
called "on a Mac the command runs after the socket gets the group docker" "devcontainer bash -c sudo chgrp docker /var/run/docker.sock"
called "a setting from the environment goes along into the devcontainer" "--env PLATFORM"
called "the version of a release goes along" "--env VERSION"
called "DEVCONTAINER_ENV passes variables by name" "--env SOME_TOKEN"
not_called "the devcontainer has Docker, whatever CONTAINER_ENGINE says" "--env CONTAINER_ENGINE"
# shellcheck disable=SC2016  # the text of the script
printf '#!/usr/bin/env bash\n. "$(dirname "$0")/lib.sh"\nrequire no-such-tool\necho ran\n' > "$TMP/repo/scripts/needs-a-tool.sh"
chmod +x "$TMP/repo/scripts/needs-a-tool.sh"
run FAKE_OS=Darwin -- scripts/needs-a-tool.sh one two >/dev/null || fail "a script without its tools"
called "a script without its tools runs again in the devcontainer" "devcontainer scripts/needs-a-tool.sh one two"
rejects "in the devcontainer a missing tool stops the script" "missing tool(s): no-such-tool" \
  DSMR2MQTT_DEVCONTAINER=1 -- scripts/needs-a-tool.sh
rm "$TMP/repo/scripts/needs-a-tool.sh"
# shellcheck disable=SC2016  # the text of the file
if grep -qF '${REGISTRY_DHI_IO:-dhi.io}/${DEVCONTAINER_BASE' .devcontainer/compose.yaml; then pass; else fail "the devcontainer uses the registry of .env"; fi
if grep -qF 'CARGO_TARGET_DIR: /workspaces/dsmr2mqtt/target/linux' .devcontainer/compose.yaml; then pass
else fail "the devcontainer builds in target/linux, apart from the builds of the computer"; fi

# --- the container image -----------------------------------------------------------------------------
run REGISTRY_DOCKER_IO=m.test/docker -- scripts/image.sh build >/dev/null || fail "image build"
called "the image is built from the pinned base images" "--build-arg BASE_RUST=$(pin BASE_RUST) --build-arg BASE_ALPINE=$(pin BASE_ALPINE)"
called "the base images come from the mirror of .env" "--build-arg REGISTRY_DOCKER_IO=m.test/docker"
called "a build without a release is dev" "--build-arg VERSION=dev"
run ALPINE_MIRROR=https://m.test/alpine CARGO_REGISTRY_MIRROR=sparse+https://m.test/cargo/ CARGO_REGISTRY_MIRROR_TOKEN=s3cret \
  PLATFORM=linux/arm/v7 VERSION=2026.12.0 -- scripts/image.sh build >/dev/null || fail "image build with mirrors"
called "the packages in the image build come from the mirrors of .env" \
  "--build-arg ALPINE_MIRROR=https://m.test/alpine --build-arg CARGO_REGISTRY_MIRROR=sparse+https://m.test/cargo/"
called "the token of the crates mirror is a build secret" "--secret id=cargo_mirror_token,env=CARGO_REGISTRY_MIRROR_TOKEN"
not_called "the token is not a build argument" "s3cret"
called "an image for a Raspberry Pi with a 32-bit OS" "--platform linux/arm/v7"
called "the image of a release reports its version" "--build-arg VERSION=2026.12.0"
# shellcheck disable=SC2016  # the text of the file
if grep -qF 'image: ${IMAGE_REPOSITORY:-dsmr2mqtt}:${IMAGE_TAG:-dev}' compose.yaml; then pass
else fail "compose.yaml runs the image of your registry"; fi
rejects "a push without a repository" "IMAGE_REPOSITORY is empty" -- scripts/image.sh push 2026.12.0
rejects "a push without a release version" "not a version yyyy.m.index" IMAGE_REPOSITORY=r.test/dsmr -- scripts/image.sh push latest
rejects "the old form yyyymm.index" "not a version yyyy.m.index" IMAGE_REPOSITORY=r.test/dsmr -- scripts/image.sh push 202612.1
rejects "a platform without an image" "PLATFORM 'linux/riscv64'" PLATFORM=linux/riscv64 -- scripts/image.sh build
rejects "a multi-arch image without the push of each architecture" "push the image of each architecture first" \
  IMAGE_REPOSITORY=r.test/dsmr -- scripts/image.sh index 2026.12.0
run REGISTRY_DOCKER_IO=m.test/docker PLATFORM=linux/arm64 VERSION=2026.12.0 -- scripts/image.sh stage >/dev/null ||
  fail "image stage" "$(cat "$TMP/calls")"
called "the image is built in BuildKit of the pinned image, which can attach SBOM and provenance" \
  "docker buildx create --name dsmr2mqtt-publish --driver docker-container --driver-opt image=m.test/docker/$(pin BUILDKIT_IMAGE)"
called "the image of each architecture is built once, with its SBOM and provenance" "--sbom=true --provenance=mode=max"
called "it is built as an OCI layout in build/, from which the test and the push take it" \
  "--output type=oci,dest=build/image-arm64,tar=false,name=dsmr2mqtt:dev"
called "the test gets that image in Docker" "docker load --input build/image-arm64.tar"
staged=$(cat "$TMP/repo/build/image-arm64.digest")
equal "the index of the image is what crane pushes, so the published digest is that of the tested image" \
  "$staged" "sha256:$(if command -v sha256sum >/dev/null; then sha256sum "$TMP/repo/build/image-arm64/index.json"
                       else shasum -a 256 "$TMP/repo/build/image-arm64/index.json"; fi | cut -d' ' -f1)"
rejects "Docker with another image than the one that was built" "not the image of build/image-arm64" \
  PLATFORM=linux/arm64 FAKE_LOADED=sha256:other -- scripts/image.sh stage
run REGISTRY_DOCKER_IO=m.test/docker PLATFORM=linux/arm64 VERSION=2026.12.0 -- scripts/image.sh stage >/dev/null || fail "image stage again"
staged=$(cat "$TMP/repo/build/image-arm64.digest")
run IMAGE_REPOSITORY=r.test/dsmr PLATFORM=linux/arm64 -- scripts/image.sh push 2026.12.0 >/dev/null || fail "image push" "$(cat "$TMP/calls")"
called "the tested image is pushed as it is, by digest, without a tag of its own" "crane push --index build/image-arm64 r.test/dsmr"
not_called "a push builds nothing: what was tested is what is published" "docker buildx build"
not_called "no tag per architecture any more" "r.test/dsmr:2026.12.0-arm64"
rejects "a push of another image than the tested one" "not the tested r.test/dsmr@$staged" \
  IMAGE_REPOSITORY=r.test/dsmr PLATFORM=linux/arm64 FAKE_PUSHED=sha256:other -- scripts/image.sh push 2026.12.0
rejects "a push of a staged image of another version" "the staged image is version '2026.12.0', not 2026.12.1" \
  IMAGE_REPOSITORY=r.test/dsmr PLATFORM=linux/arm64 -- scripts/image.sh push 2026.12.1
for p in linux/amd64 linux/arm/v7; do
  run PLATFORM=$p VERSION=2026.12.0 -- scripts/image.sh stage >/dev/null || fail "image stage $p"
  run IMAGE_REPOSITORY=r.test/dsmr PLATFORM=$p -- scripts/image.sh push 2026.12.0 >/dev/null || fail "image push $p"
done
d1=$(cat "$TMP/repo/build/image-amd64.digest") d2=$staged d3=$(cat "$TMP/repo/build/image-armv7.digest")
run IMAGE_REPOSITORY=r.test/dsmr -- scripts/image.sh index 2026.12.0 >/dev/null || fail "image index"
da=sha256:$(printf '%064d' 0 | tr 0 a)
called "one multi-arch image of the three digests, as the version and latest" \
  "imagetools create --tag r.test/dsmr:2026.12.0 --tag r.test/dsmr:latest r.test/dsmr@$d1 r.test/dsmr@$d2 r.test/dsmr@$d3"
run IMAGE_REPOSITORY=r.test/dsmr -- scripts/image.sh sign 2026.12.0 >/dev/null || fail "image sign" "$(cat "$TMP/calls")"
called "the multi-arch image is signed" "cosign sign --yes r.test/dsmr@$da"
called "the VEX is attached to the multi-arch image as a signed OpenVEX attestation" \
  "cosign attest --yes --type openvex --predicate vex/dsmr2mqtt.openvex.json r.test/dsmr@$da"
called "and to each platform, where a scanner of one platform looks" \
  "cosign attest --yes --type openvex --predicate vex/dsmr2mqtt.openvex.json r.test/dsmr@sha256:$(printf '%064d' 0 | tr 0 6)"
not_called "not to the attestation manifests beside the platforms" "r.test/dsmr@sha256:$(printf '%064d' 0 | tr 0 9)"
run IMAGE_REPOSITORY=r.test/dsmr COSIGN_KEY=k8s://ns/key -- scripts/image.sh sign 2026.12.0 >/dev/null || fail "image sign with a key"
called "outside GitHub Actions cosign can sign with a key of COSIGN_KEY" "cosign sign --yes --key k8s://ns/key r.test/dsmr@$da"

# --- versions ----------------------------------------------------------------------------------------
out=$(run -- scripts/validate.sh versions) || fail "the pins of the repository agree" "$out"
run -- scripts/versions.sh update rust 9.8.7 >/dev/null || fail "versions.sh update rust"
equal "versions.sh update rust writes rust-toolchain.toml" 'channel = "9.8.7"' "$(grep '^channel' "$TMP/repo/rust-toolchain.toml")"
equal "and the image of that Rust, by digest" "library/rust:9.8.7-alpine3.23@sha256:$SHA" "$(pin BASE_RUST)"
equal "and the same in the Containerfile" "ARG BASE_RUST=library/rust:9.8.7-alpine3.23@sha256:$SHA" \
  "$(grep '^ARG BASE_RUST=' "$TMP/repo/Containerfile")"
run -- scripts/versions.sh update alpine 3.24 >/dev/null || fail "versions.sh update alpine"
equal "versions.sh update alpine pins the image by digest" "library/alpine:3.24@sha256:$SHA" "$(pin BASE_ALPINE)"
run -- scripts/versions.sh update devcontainer devcontainers-base:3-debian13-dev >/dev/null || fail "versions.sh update devcontainer"
equal "versions.sh update devcontainer pins the base by digest, also in .devcontainer/compose.yaml" \
  "devcontainers-base:3-debian13-dev@sha256:$SHA|1" \
  "$(pin DEVCONTAINER_BASE)|$(grep -cF "DEVCONTAINER_BASE:-devcontainers-base:3-debian13-dev@sha256:$SHA}" "$TMP/repo/.devcontainer/compose.yaml")"
out=$(run -- scripts/validate.sh versions) || fail "the pins agree after an update" "$out"
rejects "a version that does not exist" "GitHub API request failed" -- scripts/versions.sh update rust 0.0.0
rejects "latest as a Rust version" "is not a version such as" -- scripts/versions.sh update rust latest
sed -i.bak 's/^ARG BASE_ALPINE=.*/ARG BASE_ALPINE=library\/alpine:3.20/' "$TMP/repo/Containerfile"
rejects "a Containerfile with other versions" "ARG BASE_ALPINE is not the one of versions.env" -- scripts/validate.sh versions
mv "$TMP/repo/Containerfile.bak" "$TMP/repo/Containerfile"
sed -i.bak 's/^channel = .*/channel = "1.0.0"/' "$TMP/repo/rust-toolchain.toml"
rejects "an image with another Rust than rust-toolchain.toml" "BASE_RUST is not Rust 1.0.0" -- scripts/validate.sh versions
mv "$TMP/repo/rust-toolchain.toml.bak" "$TMP/repo/rust-toolchain.toml"
sed -i.bak 's/^\(BASE_ALPINE=[^@]*\)@.*/\1/' "$TMP/repo/versions.env"
rejects "a base image without a digest" "BASE_ALPINE is not pinned by digest" -- scripts/validate.sh versions
mv "$TMP/repo/versions.env.bak" "$TMP/repo/versions.env"
sed -i.bak 's/^\(yq [^ ]* [^ ]* [^ ]* [^ ]*\) [0-9a-f]* /\1 - /' "$TMP/repo/scripts/tools.txt"
rejects "a tool without a checksum" "checksum missing" -- scripts/validate.sh versions
mv "$TMP/repo/scripts/tools.txt.bak" "$TMP/repo/scripts/tools.txt"
sed -i.bak 's/actions\/checkout@[0-9a-f]*/actions\/checkout@v7/' "$TMP/repo/.github/workflows/names.yml"
rejects "an action by tag" "action not pinned by commit" -- scripts/validate.sh versions
mv "$TMP/repo/.github/workflows/names.yml.bak" "$TMP/repo/.github/workflows/names.yml"

# --- the settings of the checks (validation/) -------------------------------------------------------
mkdir -p "$TMP/repo/tests" && printf '#!/bin/bash\n' > "$TMP/repo/tests/x.sh" && printf 'a: 1\n' > "$TMP/repo/x.yaml"
out=$(run -- scripts/validate.sh scripts docker yaml) || fail "validate with the settings of validation/" "$out"
called "shellcheck reads validation/shellcheckrc" "shellcheck --rcfile validation/shellcheckrc"
called "hadolint reads validation/hadolint.yaml" "hadolint --config validation/hadolint.yaml"
called "yamllint reads validation/yamllint.yaml" "yamllint --strict -c validation/yamllint.yaml"
rm "$TMP/repo/x.yaml"
if [ -z "$(find . -maxdepth 1 \( -name .hadolint.yaml -o -name .yamllint.yaml -o -name .yamllint -o -name .shellcheckrc \))" ]; then pass
else fail "the settings of the checks are only in validation/"; fi
printf '{"a": 1}\n' > "$TMP/repo/validation/no-schema.json"
rejects "a file without a schema" "validation/no-schema.json: no schema" -- scripts/validate.sh schemas
rm "$TMP/repo/validation/no-schema.json"

# --- no secrets --------------------------------------------------------------------------------------
echo "A=1" > "$TMP/repo/.env"
rejects "local settings are never committed" ".env must not be in Git" -- scripts/validate.sh secrets
rm "$TMP/repo/.env"
printf -- '-----BEGIN %s KEY-----\n' "PRIVATE" > "$TMP/repo/validation/client.key"
rejects "a private key is never committed" "validation/client.key: a key or token" -- scripts/validate.sh secrets
rm "$TMP/repo/validation/client.key"
if grep -qx '!src' .dockerignore && grep -qx '\*' .dockerignore; then pass; else fail "the build context is an allowlist"; fi

# --- .env files --------------------------------------------------------------------------------------
# shellcheck disable=SC2016  # these are the literal contents of the file
printf '%s\n' '# comment' 'A=1' 'B="two words"' "C='x=y # z'" 'D=$(touch pwned)' 'E=file' > "$TMP/repo/test.env"
# shellcheck disable=SC2016
equal "load_env reads values and does not run them" '1|two words|x=y # z|$(touch pwned)|environment' \
  "$(run E=environment -- bash -c '. scripts/lib.sh; load_env test.env; echo "$A|$B|$C|$D|$E"')"
[ ! -e "$TMP/repo/pwned" ] || fail "load_env ran a command"
# shellcheck disable=SC2016
equal "the settings of the app are no DSMR_ variables, which the program and its tests would read" "" \
  "$(run -- bash -c '. scripts/lib.sh; env | grep "^DSMR_" || true')"

# --- rules of main (ADR-24) -----------------------------------------------------------------------
# a check that the ruleset requires but no workflow runs blocks every merge; a job that "checks" does not wait for is not required
required=$(jq -r '.rules[] | select(.type == "required_status_checks") | .parameters.required_status_checks[].context' \
  .github/rulesets/protect-main.json | sort | xargs)
always=$( { yq -r '.jobs | keys | .[]' .github/workflows/validate.yml; echo checks; echo names; } | sort | xargs)
equal "the ruleset of main requires the checks of every pull request" "$always" "$required"
jobs=$(yq -r '.jobs | keys | .[] | select(. != "checks")' .github/workflows/build.yml | sort | xargs)
equal "the job checks waits for every other job of the build" "$jobs" "$(yq -r '.jobs.checks.needs[]' .github/workflows/build.yml | sort | xargs)"
while IFS='|' read -r want branch title; do
  if tests/names.sh "$branch" "$title" >/dev/null 2>&1; then got=ok; else got=no; fi
  equal "names: $want for $branch, $title" "$want" "$got"
done <<'NAMES'
ok|feat/rpi-images|feat(image): arm/v7 for the Raspberry Pi
ok|fix/topics|fix(publisher)!: power in kW
ok|chore/versions-update|chore: update versions
ok|dependabot/cargo/serde-1.0.230|build(deps): bump serde from 1.0.229 to 1.0.230
no|rpi-images|feat: arm/v7
no|feat/x|Add arm/v7
no|feat/x|feat: arm/v7.
no|Feat/X|feat: arm/v7
no|feat/x|feat:arm/v7
no|feat/x|feat: arm/v7 for every Raspberry Pi 2, 3, 4 and 5, with a 32-bit or a 64-bit OS
NAMES

# the rulesets on GitHub: an update of the one that is there, and the other one made
run -- scripts/rulesets.sh apply >/dev/null || fail "rulesets apply" "$(cat "$TMP/calls")"
called "task github:rulesets updates a ruleset of the same name" \
  "gh api --method PUT repos/owner/dsmr2mqtt/rulesets/7 --input .github/rulesets/protect-main.json"
called "task github:rulesets creates a ruleset that is not there yet" \
  "gh api --method POST repos/owner/dsmr2mqtt/rulesets --input .github/rulesets/protect-release-tags.json"
run -- scripts/rulesets.sh apply other/fork >/dev/null || fail "rulesets apply other/fork"
called "task github:rulesets -- owner/repo sets those of another repository" "gh api --method POST repos/other/fork/rulesets"
rejects "a repository that is not owner/repo" "give the repository as owner/repo" -- scripts/rulesets.sh apply 'a b'

# --- the VEX (ADR-29): the check, with the real jq ---------------------------------------------------
vex_check() { (cd "$TMP/repo" && env -i PATH="$PATH" HOME="$TMP" VALIDATE_ONE=1 scripts/validate.sh vex 2>&1); }
if out=$(vex_check); then pass; else fail "the VEX of the repository is valid OpenVEX" "$out"; fi
cp "$TMP/repo/vex/dsmr2mqtt.openvex.json" "$TMP/vex.json"
jq '.statements[0] |= del(.justification, .impact_statement)' "$TMP/vex.json" > "$TMP/repo/vex/dsmr2mqtt.openvex.json"
if out=$(vex_check); then fail "accepted: a not_affected without a reason"
elif [[ $out == *"not_affected needs a justification or an impact_statement"* ]]; then pass
else fail "a not_affected without a reason: wrong message" "$out"; fi
jq '.statements[1].status = "maybe"' "$TMP/vex.json" > "$TMP/repo/vex/dsmr2mqtt.openvex.json"
if out=$(vex_check); then fail "accepted: a status that OpenVEX does not have"
elif [[ $out == *"status maybe"* ]]; then pass
else fail "a status that OpenVEX does not have: wrong message" "$out"; fi
cp "$TMP/vex.json" "$TMP/repo/vex/dsmr2mqtt.openvex.json"

# --- publishing on a release (ADR-31) ---------------------------------------------------------------
# shellcheck disable=SC2016  # expanded by the inner bash
lib_repo='. scripts/lib.sh; echo "${IMAGE_REPOSITORY:-}"'
equal "in GitHub Actions a release publishes to ghcr.io of the repository" "ghcr.io/owner/dsmr2mqtt" \
  "$(run GITHUB_ACTIONS=true GITHUB_REPOSITORY=Owner/DSMR2MQTT -- bash -c "$lib_repo")"
equal "a repository of ENV_FILE wins over ghcr.io" "registry.example.com/dsmr2mqtt" \
  "$(run GITHUB_ACTIONS=true GITHUB_REPOSITORY=owner/dsmr2mqtt IMAGE_REPOSITORY=registry.example.com/dsmr2mqtt -- bash -c "$lib_repo")"
equal "outside GitHub Actions nothing is published without IMAGE_REPOSITORY" "" \
  "$(run GITHUB_REPOSITORY=owner/dsmr2mqtt -- bash -c "$lib_repo")"

# --- release versions ------------------------------------------------------------------------------
# shellcheck source=../scripts/version.sh
. scripts/version.sh
equal "the index starts at 0" 2026.12.0 "$(next_version 2026.12)"
equal "one more than the highest of the month" 2026.12.3 "$(next_version 2026.12 2026.12.0 2026.12.2 2026.12.1)"
equal "numbers, not text: 10 after 9" 2026.12.11 "$(next_version 2026.12 2026.12.9 2026.12.10)"
equal "other months do not count" 2027.1.0 "$(next_version 2027.1 2026.12.5 2026.11.0 2027.10.0 2027.11.2)"
equal "other tags do not count, also the old form yyyymm.index" 2026.12.1 \
  "$(next_version 2026.12 2026.12.0 v1.0.0 2026.12.x 2026.12.01 2026.12.0-rc 202612.5 2026x12.7)"
for v in 2026.12.0 2026.1.15 2027.9.0; do if valid_version "$v"; then pass; else fail "$v is a version"; fi; done
for v in 202612.0 2026.01.0 2026.13.0 2026.0.0 2026.12.01 2026.12 1.2.3 2026-12-0; do
  if valid_version "$v"; then fail "$v is not a version"; else pass; fi
done
if [[ $(this_month) =~ ^[0-9]{4}\.[1-9][0-9]?$ ]]; then pass; else fail "this month without a leading 0, as semver wants: $(this_month)"; fi
# version.sh reads the tags, so it gets a repository of its own
git -C "$TMP/repo" init -q
git -C "$TMP/repo" -c user.name=test -c user.email=test@localhost -c commit.gpgsign=false commit -q --allow-empty -m test
for tag in 2026.12.0 2026.12.9 2026.12.10 v1.0.0 202612.12 2027.1.x 2027.10.4 2027.2.0; do
  git -C "$TMP/repo" -c tag.gpgsign=false tag "$tag"
done
equal "the next release from the tags of the repository" "2026.12.11|2027.1.0|2027.2.1" \
  "$(run -- scripts/version.sh next 2026.12)|$(run -- scripts/version.sh next 2027.1)|$(run -- scripts/version.sh next 2027.2)"
rejects "a month with a leading 0" "not a month yyyy.m" -- scripts/version.sh next 2027.01

[ "$failed" = 0 ] || { echo "$failed of $count unit tests failed" >&2; exit 1; }
echo "OK    $count unit tests"
