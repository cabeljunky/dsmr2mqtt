# syntax=docker/dockerfile:1
#
# The container image of dsmr2mqtt, and the release binaries (ADR-21). Built in Alpine as one static musl binary, which
# runs on every Linux of its architecture: also every Raspberry Pi OS of a Pi 2, 3, 4 or 5, whatever its glibc. The image
# is distroless and non-root, like the Docker Hardened Images: from scratch, with only the binary, CA certificates, time
# zones and a user database; no shell, package manager or libraries. It runs as nonroot (uid 65532) in group dialout
# (gid 20), for the serial device. The health check and the entrypoint are the binary itself.
#
# Every base image comes from docker.io (REGISTRY_DOCKER_IO, a mirror in .env), pinned by digest: the ARG defaults below
# are the values of versions.env (task versions:update writes both; task validate -- versions checks them).
# Everything the build downloads can come from your own artifact registry (.env, ADR-22):
#   REGISTRY_DOCKER_IO     the base images
#   ALPINE_MIRROR          the Alpine packages: replaces https://dl-cdn.alpinelinux.org/alpine
#   CARGO_REGISTRY_MIRROR  the crates: replaces crates.io, such as sparse+https://artifact.example.com/cargo/index/; a
#                          token for it comes as the build secret cargo_mirror_token, so it is in no layer
# The CA certificates of certs/ca are trusted for those downloads, and by the image (a broker or collector with a private CA).
#
#   task image:build                # scripts/image.sh: the image for PLATFORM, with the settings of .env
#   task build                      # scripts/build.sh: the release binaries, from the stage "binary"
#   task test:container             # tests/container.sh: structure test, probes, metrics, graceful stop
#
# Platforms (ADR-21): linux/amd64, linux/arm64 (Raspberry Pi 3, 4, 5 with a 64-bit OS) and linux/arm/v7 (Raspberry Pi 2 and
# newer with a 32-bit OS). The stages run on the machine that builds, and amd64 and arm/v7 are cross-compiled with zig as the
# C compiler and linker (aws-lc has C code). arm64 is not (ADR-28): its build stage runs on arm64, natively or in QEMU, and
# links with Alpine's gcc, which applies the fix of erratum 843419 of the Cortex-A53 (Pi 3, Zero 2); zig cannot.

ARG REGISTRY_DOCKER_IO=docker.io
ARG BASE_RUST=library/rust:1.100.1-alpine3.23@sha256:3157e5819a3f58357087727fe303b55d8a135258d965fc99ad6060f33dd870c3
ARG BASE_ALPINE=library/alpine:3.25@sha256:deacde40308b959536d03736c06b3d40e090189155a25fe244ec5c606cf9dc2e

# ── 1. Build the program ────────────────────────────────────────────────────
# Where it is built, by the architecture of the platform (scripts/build.sh gives each binary its platform): amd64 and arm/v7
# on the build machine, arm64 on arm64 (ADR-28)
FROM --platform=$BUILDPLATFORM ${REGISTRY_DOCKER_IO}/${BASE_RUST} AS rust-amd64
FROM --platform=$BUILDPLATFORM ${REGISTRY_DOCKER_IO}/${BASE_RUST} AS rust-arm
FROM ${REGISTRY_DOCKER_IO}/${BASE_RUST} AS rust-arm64
FROM rust-${TARGETARCH} AS build
ARG TARGETARCH
ARG TARGETVARIANT
# The Rust target; default: the one of the platform. TARGET_CPU: a CPU to build for, such as cortex-a72 (scripts/build.sh).
ARG RUST_TARGET=""
ARG TARGET_CPU=""
ARG ALPINE_MIRROR=""
ARG CARGO_REGISTRY_MIRROR=""
SHELL ["/bin/ash", "-euo", "pipefail", "-c"]
# cargo auditable puts the list of crates into the binary, for the SBOM (ADR-29); zig through the wrapper made below
ENV CARGO_ZIGBUILD_ZIG_PATH=/usr/local/bin/zig-auditable
# own CAs, for a registry with a private certificate
COPY certs/ca/ /usr/local/share/ca-certificates/
# hadolint ignore=SC2016  # the lines of the zig wrapper are written as they are, not expanded
RUN rm -f /usr/local/share/ca-certificates/README.md \
 && if [ -n "$ALPINE_MIRROR" ]; then \
      sed -i "s#https://dl-cdn.alpinelinux.org/alpine#${ALPINE_MIRROR%/}#" /etc/apk/repositories; \
    fi \
 && apk add --no-cache ca-certificates musl-dev cargo-auditable && update-ca-certificates \
 && target=$RUST_TARGET \
 && if [ -z "$target" ]; then \
      case "${TARGETARCH}${TARGETVARIANT}" in \
        amd64) target=x86_64-unknown-linux-musl ;; \
        arm64) target=aarch64-unknown-linux-musl ;; \
        armv7) target=armv7-unknown-linux-musleabihf ;; \
        *) echo "no Rust target for ${TARGETARCH}${TARGETVARIANT}" >&2; exit 1 ;; \
      esac; \
    fi \
 && echo "$target" > /target \
 && if [ "$target" = "$(rustc -vV | sed -n 's/^host: //p')" ]; then \
      echo build > /cargo; \
    else \
      apk add --no-cache zig cargo-zigbuild && rustup target add "$target" && echo zigbuild > /cargo \
      && printf '%s\n' '#!/bin/sh' \
           '# zig for cargo-zigbuild: -Wl,--undefined=<symbol> of cargo-auditable as -Wl,-u,<symbol>, which zig cc accepts' \
           'for a; do shift; case $a in -Wl,--undefined=*) set -- "$@" "-Wl,-u,${a#-Wl,--undefined=}" ;; *) set -- "$@" "$a" ;; esac; done' \
           'exec /usr/bin/zig "$@"' > /usr/local/bin/zig-auditable \
      && chmod 0755 /usr/local/bin/zig-auditable; \
    fi \
 && if [ -n "$CARGO_REGISTRY_MIRROR" ]; then \
      printf '[registries.mirror]\nindex = "%s"\n\n[source.crates-io]\nreplace-with = "mirror"\n' "$CARGO_REGISTRY_MIRROR" \
        >> "$CARGO_HOME/config.toml"; \
    fi
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
# The release, yyyy.m.index (scripts/version.sh); dev for any other build. A release becomes the version of the package, in
# Cargo.toml and Cargo.lock: the program reports it (src/lib.rs), and the SBOM of the image and cargo auditable name it (ADR-31)
ARG VERSION=dev
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target,id=dsmr2mqtt-target-${RUST_TARGET}-${TARGETARCH}${TARGETVARIANT}-${TARGET_CPU} \
    --mount=type=secret,id=cargo_mirror_token,required=false \
    if [ -s /run/secrets/cargo_mirror_token ]; then \
      CARGO_REGISTRIES_MIRROR_TOKEN=$(cat /run/secrets/cargo_mirror_token); export CARGO_REGISTRIES_MIRROR_TOKEN; \
    fi \
 && if [ "$VERSION" != dev ]; then \
      sed -i "/^name = \"dsmr2mqtt\"\$/{n;s/^version = \"0\.0\.0\"\$/version = \"$VERSION\"/;}" Cargo.toml Cargo.lock \
   && grep -qx "version = \"$VERSION\"" Cargo.toml && [ "$(grep -cx "version = \"$VERSION\"" Cargo.lock)" -ge 1 ]; \
    fi \
 && target=$(cat /target) \
 && RUSTFLAGS="${TARGET_CPU:+-C target-cpu=$TARGET_CPU}" \
    cargo auditable "$(cat /cargo)" --release --locked --target "$target" \
 && cp "target/$target/release/dsmr2mqtt" /dsmr2mqtt

# The binary alone, for scripts/build.sh: docker build --target binary --output type=local,dest=<folder>
FROM scratch AS binary
COPY --from=build /dsmr2mqtt /dsmr2mqtt

# ── 2. Root filesystem of the distroless runtime ────────────────────────────
# Only files that do not depend on the architecture, besides the static binary: so this stage runs on the build machine.
FROM --platform=$BUILDPLATFORM ${REGISTRY_DOCKER_IO}/${BASE_ALPINE} AS rootfs
ARG ALPINE_MIRROR=""
SHELL ["/bin/ash", "-euo", "pipefail", "-c"]
COPY certs/ca/ /usr/local/share/ca-certificates/
RUN rm -f /usr/local/share/ca-certificates/README.md \
 && if [ -n "$ALPINE_MIRROR" ]; then \
      sed -i "s#https://dl-cdn.alpinelinux.org/alpine#${ALPINE_MIRROR%/}#" /etc/apk/repositories; \
    fi \
 && apk add --no-cache ca-certificates tzdata && update-ca-certificates \
 && mkdir -p /rootfs/etc/ssl/certs /rootfs/usr/share /rootfs/usr/local/bin /rootfs/tmp \
 && chmod 1777 /rootfs/tmp \
 && cp /etc/ssl/certs/ca-certificates.crt /rootfs/etc/ssl/certs/ \
 && cp -a /usr/share/zoneinfo /rootfs/usr/share/ \
 && printf '%s\n' 'root:x:0:0:root:/root:/sbin/nologin' 'nonroot:x:65532:65532:nonroot:/home/nonroot:/sbin/nologin' \
      > /rootfs/etc/passwd \
 && printf '%s\n' 'root:x:0:' 'dialout:x:20:nonroot' 'nonroot:x:65532:' > /rootfs/etc/group \
 && install -d -o 65532 -g 65532 -m 0750 /rootfs/home/nonroot
COPY --from=build /dsmr2mqtt /rootfs/usr/local/bin/dsmr2mqtt

# ── 3. Runtime: distroless ───────────────────────────────────────────────────
FROM scratch
COPY --from=rootfs /rootfs/ /
ENV PATH=/usr/local/bin \
    SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt
ARG VERSION=dev
LABEL org.opencontainers.image.title=dsmr2mqtt \
      org.opencontainers.image.version=${VERSION} \
      org.opencontainers.image.licenses=Apache-2.0
# nonroot, in group dialout for the serial device; by number, so that Kubernetes can check runAsNonRoot
USER 65532:20
WORKDIR /home/nonroot
# Health checks and Prometheus metrics (health.listen)
EXPOSE 8080
STOPSIGNAL SIGTERM
# "ready": connected to MQTT and telegrams arriving. Docker only reports it; Kubernetes uses its own probes (the chart).
HEALTHCHECK --interval=30s --timeout=5s --start-period=30s --retries=3 \
    CMD ["/usr/local/bin/dsmr2mqtt", "probe", "ready"]
# Every option can be set with a DSMR_* environment variable: dsmr2mqtt --help
ENTRYPOINT ["/usr/local/bin/dsmr2mqtt"]
