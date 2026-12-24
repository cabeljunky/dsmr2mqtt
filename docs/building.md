# Building

## The binaries

You need Docker. The binaries are built in the Alpine stage of the `Containerfile`, the same as in the image: static musl
binaries, which run on every Linux of their architecture, also on every Raspberry Pi OS (ADR-21, ADR-26).

```sh
task build                        # the Raspberry Pi binaries: linux-arm64, linux-armv7, rpi2-armv7, rpi3-*, rpi4-*, rpi5-*
task build -- rpi4-arm64          # one: for the Cortex-A72 of a Pi 4, on Raspberry Pi OS 64-bit
task build -- host                # for the machine that runs Docker
task build -- all                 # all of them, and linux-amd64
task build -- arm64               # every binary of one architecture: amd64, arm64 or armv7
task test:binaries                # start each one on a QEMU model of the CPU of its Pi
```

They go to `build/dsmr2mqtt-<name>`:

| Name | For | CPU |
| --- | --- | --- |
| `linux-arm64` | Raspberry Pi OS 64-bit: Pi 3, 4, 5, Zero 2, and other arm64 machines | any ARMv8 |
| `linux-armv7` | Raspberry Pi OS 32-bit: Pi 2 and newer | any ARMv7 |
| `rpi2-armv7` | Pi 2, 32-bit OS | Cortex-A7 |
| `rpi3-arm64`, `rpi3-armv7` | Pi 3, Zero 2 and Pi 2 v1.2, 64-bit or 32-bit OS | Cortex-A53 |
| `rpi4-arm64`, `rpi4-armv7` | Pi 4, 400, CM4, 64-bit or 32-bit OS | Cortex-A72 |
| `rpi5-arm64`, `rpi5-armv7` | Pi 5, 500, CM5, 64-bit or 32-bit OS | Cortex-A76 |
| `linux-amd64` | PCs and servers | any x86-64 |

The `rpi*` ones are made for the CPU of that board and may not run on an older one: the `rpi5` ones need ARMv8.2, which a Pi 3
or 4 does not have. `uname -m` on the Pi says which OS you have: `aarch64` (64-bit) or `armv7l` (32-bit).

`VERSION=2026.12.0 task build` puts a release version in them; otherwise they say `dev`.

## With Rust on your computer

```sh
cargo build --release
./target/release/dsmr2mqtt -d /dev/ttyUSB0 -m broker.lan
```

`rust-toolchain.toml` has the Rust version; `rustup` installs it by itself. The TLS code (aws-lc) needs a C compiler.

## Container image

```sh
task image:build                  # dsmr2mqtt:dev, for this machine
task test:container               # structure test, probes, metrics, graceful stop: see Tests
PLATFORM=linux/arm/v7 task image:build test:container    # for a Raspberry Pi with a 32-bit OS
```

Distroless and non-root, like a Docker Hardened Image (ADR-21): `scratch` with only the static binary, the CA certificates,
the time zones and a user database; no shell, package manager or library. It runs as `nonroot` (uid 65532) in group `dialout`
(gid 20). Port 8080 (health checks and metrics), a `HEALTHCHECK` with `dsmr2mqtt probe ready`, about 10 MB. The build context is
an allowlist (`.dockerignore`): `Cargo.toml`, `Cargo.lock`, `src/` and `certs/ca`.

| Platform | For |
| --- | --- |
| `linux/amd64` | PCs and servers |
| `linux/arm64` | Raspberry Pi 3, 4 and 5 with a 64-bit OS |
| `linux/arm/v7` | Raspberry Pi 2, 3, 4 and 5 with a 32-bit OS |

amd64 and arm/v7 are cross-compiled on the build machine, with zig as the C compiler and linker. arm64 is built on arm64
(ADR-28): zig cannot link with the fix of the Cortex-A53 erratum (Pi 3, Zero 2) that Rust asks for, Alpine's gcc can. On an
arm64 computer that is native; on an amd64 one its build stage runs in QEMU, which takes a while. The test of another
architecture also needs QEMU: Docker Desktop has it; on Linux `docker run --privileged --rm tonistiigi/binfmt --install arm,arm64`.

## SBOM and VEX

A release publishes one multi-arch image of the images that were tested (ADR-29): each platform is built once, tested, and
pushed as it is. Each platform is pushed by digest with an SBOM (SPDX, made by BuildKit) and
its provenance (SLSA); the release joins the three into `<version>` and `latest`, signs the image and each platform with
cosign, and attaches the VEX of [`vex/dsmr2mqtt.openvex.json`](../vex/dsmr2mqtt.openvex.json) to each.

```sh
task image:stage                  # PLATFORM, once, with SBOM and provenance: build/image-<arch>/, and dsmr2mqtt:dev
task test:container               # the test of that image
task image:push -- <version>      # that image as it is, by digest: no new build (VERSION=<version> at the stage)
task image:index -- <version>     # the three digests as <version> and latest
task image:sign -- <version>      # cosign: sign, and attach the VEX (COSIGN_KEY outside GitHub Actions)
```

Outside GitHub Actions, sign with a key of your own: `cosign generate-key-pair`, then `COSIGN_KEY=cosign.key`. A test that
should not be in Sigstore's public log also needs `COSIGN_ARGS="--signing-config <file>"`, with the file of
`cosign signing-config create` (no transparency log); verify it with `--key cosign.pub --insecure-ignore-tlog=true`.

To look at a published image:

```sh
docker buildx imagetools inspect ghcr.io/<owner>/dsmr2mqtt:<version> --format '{{ json .SBOM }}'
docker buildx imagetools inspect ghcr.io/<owner>/dsmr2mqtt:<version> --format '{{ json .Provenance }}'
cosign verify ghcr.io/<owner>/dsmr2mqtt:<version> \
  --certificate-identity-regexp '^https://github.com/<owner>/dsmr2mqtt/' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
cosign verify-attestation --type openvex ghcr.io/<owner>/dsmr2mqtt:<version> --certificate-identity-regexp … --certificate-oidc-issuer …
grype ghcr.io/<owner>/dsmr2mqtt:<version> --vex vex/dsmr2mqtt.openvex.json
```

The binary is built with `cargo auditable`: it carries the list of its crates, so the SBOM and a scanner of the binaries of a
release (grype, trivy) see the Rust dependencies, not an empty image.

The VEX says, for a finding of a scanner, whether it applies to dsmr2mqtt, and why not. Write a statement only after looking:
`not_affected` with a justification and an `impact_statement` that says where in the code; `affected` with an
`action_statement`; `under_investigation` while nobody knows. Raise `version` and `timestamp` with every change.
`task validate -- vex` checks the form. The statements of now: `rustls-webpki` 0.102.8, which `rumqttc` 0.25.1 only uses for
an error type; the certificates are checked by `rustls-webpki` 0.103 through rustls.

`task image:push -- <version>` pushes the image of `task image:stage` to `IMAGE_REPOSITORY` by digest; released images for all three
platforms come from [GitHub Actions](ci.md).

## Artifact registry

Everything the builds download can come from your own artifact registry, with the same settings as in somfy2mqtt (ADR-22). Set
what you have in `.env` (`task setup` makes it from `.env.example`):

| Setting | What | Example |
| --- | --- | --- |
| `REGISTRY_DOCKER_IO` | a mirror of Docker Hub: the base images, with the digests of `versions.env` | `artifact.example.com/dockerhub` |
| `REGISTRY_DHI_IO` | a mirror of dhi.io: the base of the devcontainer | `artifact.example.com/dhi` |
| `ALPINE_MIRROR` | the Alpine packages of the image and the binaries | `https://artifact.example.com/alpine` |
| `DEBIAN_MIRROR` | the Debian packages of the devcontainer | `https://artifact.example.com/debian-remote` |
| `CARGO_REGISTRY_MIRROR` | the crates: a sparse or Git index | `sparse+https://artifact.example.com/api/cargo/crates-io/index/` |
| `CARGO_REGISTRY_MIRROR_TOKEN` | its token, if it needs one: only in the environment, given to the build as a secret | |
| `GITHUB_MIRROR`, `RUSTUP_DIST_SERVER`, `PIP_INDEX_URL`, `HELM_MIRROR` | the tools and Rust of the devcontainer | |
| `IMAGE_REPOSITORY`, `CHART_REPOSITORY` | where the image and the chart are pushed | `artifact.example.com/docker/dsmr2mqtt` |

A mirror with a certificate of your own CA: put the CA in [certs/ca](../certs/ca/README.md). For GitHub Actions: the variable
`ENV_FILE`, see [GitHub Actions](ci.md#set-up-once).
