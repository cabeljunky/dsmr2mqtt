#!/usr/bin/env bash
# Build the release binaries of dsmr2mqtt, as build/dsmr2mqtt-<target>: static musl binaries, from the stage "binary" of the
# Containerfile (Alpine, cross-compiled with zig; ADR-21), with the pins and mirrors of the image. Needs only Docker.
#
#   scripts/build.sh [target...]    default: pi
#
#   linux-arm64    Raspberry Pi OS 64-bit (Pi 3, 4, 5, Zero 2), and other arm64 machines
#   linux-armv7    Raspberry Pi OS 32-bit (Pi 2 and newer)
#   linux-amd64    PCs and servers
#   rpi2-armv7     for the Cortex-A7 of the Raspberry Pi 2, 32-bit OS
#   rpi3-arm64, rpi3-armv7, rpi4-arm64, rpi4-armv7, rpi5-arm64, rpi5-armv7
#                  for the CPU of that Raspberry Pi (Cortex-A53, A72, A76), 64-bit or 32-bit OS; not for an older Pi
#   amd64, arm64, armv7
#                  every binary of that architecture
#   pi             linux-arm64, linux-armv7 and the rpi* ones
#   host           the architecture of the machine that runs this
#   all            all of them
#
# Each is built for the platform of its architecture. arm64 builds on arm64 (ADR-28): on another machine its build stage
# runs in QEMU, which Docker Desktop has and Linux gets with docker run --privileged --rm tonistiigi/binfmt --install arm64.
# VERSION: the release, yyyymm.index, that the binaries report; without it they say "dev".
# CARGO_REGISTRY_MIRROR_TOKEN (environment): the token of CARGO_REGISTRY_MIRROR, given to the build as a secret.
# shellcheck source=lib.sh
. "$(dirname "$0")/lib.sh"

[ $# -gt 0 ] || set -- pi
names=()
for arg in "$@"; do
  case $arg in
    -h|--help) usage 0 ;;
    pi) while IFS= read -r name; do [[ $name == linux-amd64 ]] || names+=("$name"); done < <(target_names) ;;
    host) names+=("$(host_target)") ;;
    all) while IFS= read -r name; do names+=("$name"); done < <(target_names) ;;
    amd64|arm64|armv7) while IFS= read -r name; do [[ $name != *-"$arg" ]] || names+=("$name"); done < <(target_names) ;;
    *) rust_target "$arg" >/dev/null; names+=("$arg") ;;
  esac
done
[ -z "${VERSION:-}" ] || scripts/version.sh check "$VERSION"
NO_DEVCONTAINER=1 require "$ENGINE"

args=()
while IFS= read -r arg; do args+=("$arg"); done < <(image_args)
mkdir -p build
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
for name in "${names[@]}"; do
  target=$(rust_target "$name")
  cpu=$(target_cpu "$name")
  platform=$(platform_of "$target")
  info "$target${cpu:+ for the $cpu}"
  "$ENGINE" build --file Containerfile --target binary --output "type=local,dest=$out/$name" \
    --platform "$platform" --build-arg "RUST_TARGET=$target" --build-arg "TARGET_CPU=$cpu" "${args[@]}" .
  cp "$out/$name/dsmr2mqtt" "build/dsmr2mqtt-$name"
  ok "build/dsmr2mqtt-$name"
done
