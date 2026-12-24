# Decisions

Why dsmr2mqtt is built the way it is (architecture decision records): what was chosen, what else was possible, and what
follows from it. The requirements are in [use cases](use-cases.md).

A change keeps to these decisions. When something needs another choice, add an ADR at the end and set the old one to
"Replaced by ADR-n"; never rewrite an old one, so that the reasoning stays readable.

## ADR-1: A Rust rewrite of the C version, as one static binary

Status: accepted

- **Why:** the C version needs libmosquitto, and was hard to change and test.
- **Choice:** Rust, with crates for MQTT (rumqttc), the serial port and the settings. One binary, without OpenSSL or libudev. The
  option letters and `DSMR_*` variables of the C version still work.
- **Other options:** keep the C version; Python, as dsmr-reader (needs a runtime, and more memory on a small computer).
- **Result:** the image is small, and a Raspberry Pi runs it without anything else.

## ADR-2: Only whole telegrams with a correct CRC

Status: accepted

- **Why:** a value from a damaged telegram looks real, and ends up in the energy statistics.
- **Choice:** a telegram counts from `/` to `!`. DSMR 4 and newer have a CRC: a telegram with a wrong one is skipped. A line that
  cannot be read keeps the value of the telegram before.
- **Result:** a bad cable gives gaps, not wrong values. The count of rejected telegrams is in the metrics.

## ADR-3: The topics of dsmr-reader, in two formats

Status: accepted

- **Why:** most users already have sensors for dsmr-reader, or for the C version.
- **Choice:** the topics of dsmr-reader. `--format dsmr-reader` (default) writes the values as dsmr-reader does: kW, ISO times,
  everything retained. `--format legacy` as the C version: W, Unix times. Only values that changed are sent; everything is sent again
  when the connection comes back or Home Assistant starts.
- **Other options:** MQTT discovery of Home Assistant (only for Home Assistant); one format.
- **Result:** values that only some meters send (Belgium, Sweden) get extra topics that are not in dsmr-reader.

## ADR-4: Settings in three places, and the file applies while running

Status: accepted

- **Why:** a container is set up with environment variables; a config file is easier for many settings, and a restart loses the
  day's totals.
- **Choice:** the command line wins over the environment, which wins over the config file, which wins over the default. The file is
  read every 2 seconds. Only the parts whose settings changed start again. A file with a mistake is not applied.
- **Other options:** a restart for every change; a signal (SIGHUP) to read it again (does not work with a ConfigMap by itself).
- **Result:** a value set in the environment cannot be changed in the file. The log says what was applied.

## ADR-5: An Alpine image with one static binary, as an unprivileged user

Status: replaced by ADR-21

- **Why:** the program needs nothing but the serial device and the network.
- **Choice:** two stages on Alpine: the first builds a static musl binary, the second is Alpine with only that binary, the root
  certificates, and a user in group `dialout` (gid 20). container-structure-test checks the image.
- **Other options:** distroless (no shell to look around, and a different C library than the devcontainer); scratch (no
  certificates, and no `wget` for a quick look).
- **Result:** about 25 MB. A device in another group needs `--group-add`.

## ADR-6: rustls, and TLS with the system's certificates

Status: accepted

- **Why:** brokers on the internet have a public certificate; brokers at home often have their own CA.
- **Choice:** rustls, also for the OpenTelemetry export. `tls = true` trusts the system's root certificates, `ca` your own.
  The password can come from a file, for Docker and Kubernetes secrets, and is never logged.
- **Result:** no OpenSSL. aws-lc is compiled into the binary, which makes the build slower.

## ADR-7: Health checks over HTTP in the program, with three meanings

Status: accepted

- **Why:** a container platform has to know whether to wait, restart, or warn.
- **Choice:** a small HTTP server on port 8080, without a framework. `/startupz`: started. `/livez`: the main loop is not stuck; a
  broker or meter that is away is no reason to restart. `/readyz`: MQTT connected and a telegram within `telegram_timeout`. `dsmr2mqtt
  probe` asks it, for a `HEALTHCHECK` without `wget` or `curl`.
- **Other options:** a file that the program touches (only works with exec probes); only a TCP check (says nothing about MQTT or the
  meter).
- **Result:** port 8080 is open by default; `health.listen = "off"` closes it. If the port is taken, the program runs without it.

## ADR-8: Metrics for Prometheus and OpenTelemetry from one list

Status: accepted

- **Why:** some users have Prometheus, others an OpenTelemetry collector or a service that takes OTLP.
- **Choice:** one list of measurements (`src/metrics.rs`), written as Prometheus text on `/metrics`, and sent with the
  OpenTelemetry SDK over OTLP/HTTP with protobuf. The usual `OTEL_*` variables work. The log can be sent too, only the program's own
  records.
- **Other options:** OTLP over gRPC (needs an async runtime); only Prometheus.
- **Result:** both have the same names for the same values. The export adds about 3 MB to the binary.

## ADR-9: Tested with telegrams of real meters, and on the image

Status: accepted

- **Why:** every make of meter writes telegrams a little differently.
- **Choice:** unit tests in each module; tests on the telegrams of dsmr-reader's test suite, which compare our values to what
  dsmr-reader reads; container-structure-test on the built image.
- **Result:** those telegrams are CC BY-NC 4.0, not Apache-2.0 ([tests/data/dsmr-reader](../tests/data/dsmr-reader/README.md)).

## ADR-10: The devcontainer runs on Alpine, as the image

Status: replaced by ADR-23

- **Why:** the program should be built and tested on the same C library as the image.
- **Choice:** the Rust image on Alpine, with the Mosquitto clients and a broker next to it.
- **Other options:** Debian (works with every IDE backend).
- **Result:** VS Code works. JetBrains does not say that its remote backend works on Alpine; `gcompat` is installed to help.

## ADR-11: The architecture is a CALM model, and the pages are made from it

Status: accepted

- **Why:** diagrams drawn by hand drift away from the code, and nothing notices.
- **Choice:** one [FINOS CALM](https://calm.finos.org) model in `docs/calm`, validated against the CALM schemas. `docs/tooling`
  makes a page and a diagram for every part, connection and flow, and the pages are kept in Git, so they can be read on GitHub.
  A check ties the model to the use cases, the decisions and the overview.
- **Other options:** Mermaid diagrams in Markdown only (nothing checks them against each other).
- **Result:** a new part, connection or flow is also a change of the model. Making the pages needs Docker.

## ADR-12: Tasks start scripts, and the scripts run in the devcontainer

Status: replaced by ADR-27

- **Why:** a build should give the same result on a Mac, on Linux and in GitHub Actions, with as little as possible installed.
- **Choice:** `Taskfile.yml` only names the commands; the work is in `scripts/`. A script that needs Rust or a linter starts
  itself again in the devcontainer (`scripts/devcontainer.sh`, through Docker Compose) when it does not run there already. The
  devcontainer is Alpine with the same Rust image as the build stage of the image.
- **Other options:** install Rust and the linters on every computer; only build in containers with `docker build`.
- **Result:** Docker is the only requirement, also for Task: every script can be started directly. The first run builds the
  devcontainer, which takes a few minutes.

## ADR-13: Every version is pinned, and Dependabot proposes updates

Status: replaced by ADR-25

- **Why:** a build must not change by itself, but old versions collect security problems.
- **Choice:** images are pinned by digest where they are used (`Containerfile`, `.devcontainer/Containerfile`, `compose.yaml`),
  GitHub Actions by commit, crates by `Cargo.lock`, the CALM CLI in `versions.env`. Dependabot opens pull requests for the
  crates, images and actions every week. `task validate -- versions` fails on anything that is not pinned.
- **Result:** someone has to review those pull requests. Alpine packages follow the pinned Alpine release, not a version each.

## ADR-14: GitHub Actions checks every pull request, and publishes main and tags

Status: replaced: what is published, and the version, by ADR-15; the rest by ADR-24

- **Why:** what is on `main` should always work, and a user should be able to pull a released version.
- **Choice:** pull requests run validate, lint, the tests and the image test, with the same scripts as on a computer, and check
  the branch name and the title (Conventional Commits). `main` is protected: only through a pull request with passing checks.
  A push to `main` publishes `ghcr.io/<repository>:main`; a tag `v1.2.3` publishes `1.2.3`, `1.2` and `latest`, as one image
  for three platforms: amd64 and arm64, each built on a runner of its own architecture, and arm/v7 for a Raspberry Pi with a
  32-bit OS. There is no arm/v7 runner and no Rust image for it on Alpine, so it is cross-compiled on amd64 with zig as the C
  compiler (`cargo zigbuild`); only its small runtime stage and the image test run under QEMU.
- **Other options:** building everything under QEMU (a Rust build takes many times longer); arm/v6 for the Raspberry Pi Zero
  and 1 (nobody asked, and it would be one more slow emulated test); publishing every pull request.
- **Result:** a release is a tag. The version in `Cargo.toml` has to match it, which the workflow checks. The arm/v7 binary
  is built differently from the other two, so its image test matters.

## ADR-15: Every merge to main is a release, with the version yyyymm.index

Status: replaced by ADR-31

- **Why:** a version number that someone has to raise by hand is forgotten, and for a program without an API, a number that says
  when it was released tells a user more than semver does.
- **Choice:** the version is the month of the release (UTC) and an index that starts at 0 in every month: `202612.0`,
  `202612.1`, then `202701.0`. Every merge to `main` is a release: `scripts/version.sh next` takes one more than the highest tag
  of the month, the image is pushed as `<version>` and `latest`, and the commit gets the tag `<version>` and a GitHub release.
  Releases on `main` wait for each other, so two never get the same index. The version goes into the binary at build time
  (`DSMR2MQTT_VERSION`); any other build says `dev`. A ruleset lets only GitHub Actions make those tags.
- **Other options:** semver from `Cargo.toml` with a tag by hand (ADR-14 before); `yyyymm-index` (a `-` makes it a pre-release
  in semver-aware tools, and sorts badly).
- **Result:** `Cargo.toml` has `0.0.0`, which is not used. A change that breaks something is not visible in the number; the
  release notes and a `!` in the pull request title (CONTRIBUTING.md) say it.

## ADR-16: An artifact registry replaces the public sources without changing the Containerfile

Status: replaced by ADR-22

- **Why:** in many networks a build may only use the company artifact registry, and the image belongs in that registry too.
- **Choice:** every source is a setting, empty by default: `BASE_IMAGE_MIRROR` (Docker Hub), `APK_MIRROR`, `CARGO_MIRROR`
  with `CARGO_MIRROR_TOKEN`, and `IMAGE_REPOSITORY` for the push. The base images are swapped with BuildKit's
  `--build-context`, keeping their digest; Cargo gets the mirror with `--config` (source replacement); the token is a build
  secret. GitHub Actions takes them from variables and secrets of the repository, and logs in with `docker login`.
- **Other options:** `ARG` for the registry in `FROM` (Dependabot can no longer update the images, and the digest check moves
  out of the `Containerfile`); a registry mirror in the Docker daemon (only for Docker Hub, and a setting of the machine, not
  of the repository); a `.cargo/config.toml` in the repository (it would apply to every build, also without a mirror).
- **Result:** a mirror has to serve the very same base image; one that does not fails the build, which is what the pins are
  for. The devcontainer and the docs tooling still pull from the public registries.

## ADR-17: A Helm chart in the repository, released with the image

Status: accepted; its chart version `<yyyymm>.<index>.0` is replaced by ADR-31

- **Why:** on Kubernetes, settings, a Secret and the probes are values to set, not a manifest to copy and change.
- **Choice:** `charts/dsmr2mqtt`, published as OCI artifact with every release: version `<yyyymm>.<index>.0` (a chart version
  has to be semver), `appVersion` the release, which is the image it runs. It writes the config file into a ConfigMap from typed
  values: Helm keeps numbers as floats, and the program wants integers, so no `toToml` of a free map. `values.schema.json`
  refuses unknown values. The program applies a change of the ConfigMap itself (ADR-4), so the chart puts no checksum of it on
  the pod. The serial device is a `hostPath`, or a device plugin's resource; `privileged` only when asked.
- **Other options:** keeping only the manifest of `examples/kubernetes` (no values, no versions); a chart repository on GitHub
  Pages (one more place; OCI uses the registry of the image); a free `config` map with `toToml` (floats).
- **Result:** a new setting of the program needs a value in the chart too, or it can only be set with `extraEnv`;
  `tests/chart_config.rs` checks that the program accepts what the chart writes. Helm is in the devcontainer.

## ADR-18: DSMR 2.2 and 3.0 at 9600 baud 7E1, with the parity bit dropped

Status: accepted

- **Why:** DSMR 2.2 and 3.0 meters send at 9600 baud 7E1. Read as 8N1, the parity bit is the 8th bit of every byte, about half
  of them are not ASCII, and no telegram is ever found: these meters did not work on a real port.
- **Choice:** the two line modes of DSMR are tried in turn, without a setting: 115200 baud 8N1, then 9600 baud 7E1. In the 7-bit
  mode the 8th bit of every byte read is cleared, also when the port says it does 7E1: some USB cables (and a pseudo-terminal)
  stay at 8 data bits without an error. Telegrams are ASCII, so nothing else changes.
- **Other options:** a setting for the mode (one more thing to get wrong; the switch finds it within 15 seconds); 7E1 without
  clearing the bit (fails on cables that cannot do 7 bits); checking the parity of each byte ourselves (a bad byte would only drop
  a telegram without a CRC, which is all a DSMR 2 or 3 meter sends).
- **Result:** a corrupted byte of a DSMR 2 or 3 meter is not noticed: they have no CRC, and parity is not checked.

## ADR-19: Secrets from OpenBao through the External Secrets Operator

Status: accepted

- **Why:** where passwords and certificates are kept in OpenBao (or Vault), they should not have to be copied into Kubernetes
  by hand.
- **Choice:** with `openbao.enabled`, the chart makes `ExternalSecret`s (and, unless one is named, a `SecretStore` with
  OpenBao's Kubernetes auth and a ServiceAccount of its own). The External Secrets Operator, with its Vault provider, keeps the
  password and the certificates in Secrets; the pod mounts them as any other Secret. The program does not change.
- **Other options:** the agent injector of OpenBao (a sidecar in a pod that is meant to be small and read only, and annotations
  that differ between OpenBao and Vault); the Secrets Store CSI driver (a provider per secret manager, and a Secret only as a
  side effect); the program reading OpenBao itself (a token in the pod, and code for one secret manager).
- **Result:** ESO has to be in the cluster. A changed secret reaches the program at its next start: `openbao.reloader` with
  Stakater Reloader, or a restart by hand. Certificates of OpenBao's PKI engine go through cert-manager and `mqtt.tls.secret`.

## ADR-20: A NetworkPolicy by default

Status: accepted

- **Why:** the program reads a meter and talks to a broker; a pod that can reach everything is more than it needs.
- **Choice:** the chart makes a NetworkPolicy by default: in, only the health port; out, only DNS, the broker's port and the
  collector's port, each to anywhere unless narrowed (`mqttTo`, `otelTo`), and `extraEgress`.
- **Other options:** off by default (most installs would never turn it on); narrowing the broker to a namespace by default
  (the broker is often outside the cluster, on the home network).
- **Result:** a CNI that does not enforce NetworkPolicies ignores it. A broker on another port than `mqtt.port` (a proxy, a
  bridge) needs `extraEgress`.

## ADR-21: A distroless, non-root image from scratch, built in Alpine

Status: accepted; where arm64 is built: replaced by ADR-28; how it is published: replaced by ADR-29

- **Why:** asked for by the maintainer: the same requirements as the sibling repository somfy2mqtt (a distroless image), but on
  Alpine, non-root like the Docker Hardened Images, and for every Raspberry Pi 2, 3, 4 and 5.
- **Choice:** the build stage is the Rust image on Alpine and makes one static musl binary; another architecture than the build
  machine's is cross-compiled with zig as the C compiler (`cargo zigbuild`). A second Alpine stage only collects the CA
  certificates, the time zones and a user database; the image itself is `scratch` with those and the binary: no shell, package
  manager or library. It runs as `nonroot` (uid 65532, as in the Docker Hardened Images) in group `dialout` (gid 20), for the
  serial device. Platforms: linux/amd64, linux/arm64 (Pi 3, 4, 5 with a 64-bit OS) and linux/arm/v7 (Pi 2 and newer with a
  32-bit OS). Every stage but the last runs on the build machine, so the build needs no QEMU; only the test of arm/v7 does.
- **Other options:** Debian with glibc, copied with `ldd` into scratch, as somfy2mqtt (a binary that needs the glibc of the build,
  which an older Raspberry Pi OS does not have); a Docker Hardened Image as base (needs a login, and gives nothing that a
  static binary needs); Alpine as runtime, as ADR-5 (a shell and a package manager that nobody uses).
- **Result:** about 10 MB. No `docker exec sh` for a look around: use `dsmr2mqtt probe`, `/status` and the logs.
  `tests/container.sh` uses a helper container for the serial port and the metrics. A device in another group still needs
  `--group-add` or `supplementalGroups`.

## ADR-22: Every download can come from your own registry, with the settings of the sibling repositories

Status: accepted

- **Why:** some networks have their own registry or no internet; one `.env` should work in somfy2mqtt and here.
- **Choice:** the settings of somfy2mqtt, empty or public by default: one per registry (`REGISTRY_DOCKER_IO`, `REGISTRY_DHI_IO`),
  `GITHUB_MIRROR`, `ALPINE_MIRROR` (here in place of its `DEBIAN_MIRROR`, which the devcontainer still uses),
  `CARGO_REGISTRY_MIRROR` with the secret `CARGO_REGISTRY_MIRROR_TOKEN`, `RUSTUP_DIST_SERVER`, `PIP_INDEX_URL`, `HELM_MIRROR`,
  `IMAGE_REPOSITORY` and `CHART_REPOSITORY`, and own CAs in `certs/ca`. The base images are `ARG`s of the `Containerfile`, from
  `versions.env` by digest, behind `REGISTRY_DOCKER_IO`. GitHub Actions takes them from the variable `ENV_FILE`.
- **Other options:** keep `BASE_IMAGE_MIRROR` and `--build-context` (ADR-16: other names than the sibling repositories).
- **Result:** Dependabot no longer sees the base images; the versions workflow updates them (ADR-25).

## ADR-23: The devcontainer uses a Docker Hardened Image, with the tools of tools.txt

Status: accepted

- **Why:** everybody needs the same tools, on a base with few vulnerabilities, as in somfy2mqtt.
- **Choice:** the hardened Debian devcontainer image of dhi.io, pinned by digest, with the tools of `scripts/tools.txt` (pinned
  and checked by checksum), the Rust of `rust-toolchain.toml`, QEMU, and Claude Code. Its builds are in `target/linux`, apart
  from those of the computer. It uses the Docker of the computer. The binaries are not built in it but in the Alpine stage of the
  `Containerfile` (ADR-21), so that they are the same as in the image.
- **Other options:** Alpine, as ADR-10 (other than the sibling repository; IDE backends need glibc).
- **Result:** you need a login for `dhi.io`, or a mirror; GitHub Actions too (`DHI_USERNAME`, `DHI_TOKEN`). Claude Code is not
  pinned: it updates itself.

## ADR-24: Rulesets in Git protect main, and one job "checks" waits for the build

Status: accepted

- **Why:** every merge to `main` is a release (ADR-15). It has to be reviewed and tested, as in somfy2mqtt.
- **Choice:** the rulesets of somfy2mqtt in `.github/rulesets`: `main` takes a pull request with one review by someone else than
  who pushed last, all checks on an up-to-date branch, squash merges, a linear history and signed commits; admins may skip the
  review. Only GitHub Actions makes the tags of a release. The workflows: `validate` (every pull request), `names`, `build`
  (binaries, images, release) with one job `checks` that waits for all others, and `versions`. A pull request that only changes
  the documentation skips the builds.
- **Other options:** require every build job (ADR-14: a skipped required check blocks the merge).
- **Result:** the rulesets have to be put on GitHub after a change: `task github:rulesets`, with the `gh` login of an admin. A new job of the build has to be in the `needs` of
  `checks`; `tests/unit.sh` fails until it is.

## ADR-25: Pin every version in a file, and a weekly pull request with updates

Status: accepted

- **Why:** a build must not change by itself, but old versions are a risk.
- **Choice:** `rust-toolchain.toml`, `versions.env` (the base images and the devcontainer by digest, the CALM CLI),
  `scripts/tools.txt` with checksums, `Cargo.lock`, and the actions by commit. The `Containerfile` and `compose.yaml` have the same
  values as defaults, and `task validate -- versions` checks that they agree. Every Monday the `versions` workflow opens a pull
  request (`scripts/versions.sh`); Dependabot does the crates, the actions and the broker of the devcontainer.
- **Result:** someone has to look at the pull requests. Alpine and Debian packages follow their pinned base image.

## ADR-26: Static binaries for every Raspberry Pi in each release

Status: accepted

- **Why:** a Raspberry Pi without Docker should run a release too, as with somfy2mqtt.
- **Choice:** every release has `dsmr2mqtt-linux-arm64`, `-linux-armv7` and `-linux-amd64` for every machine of the architecture,
  and `-rpi2-armv7`, `-rpi3-*`, `-rpi4-*` and `-rpi5-*` for the CPU of that board (`-C target-cpu`), with `SHA256SUMS`. They
  come from the stage `binary` of the `Containerfile` (ADR-21): static, so they run on every Raspberry Pi OS. Each one is started
  on a QEMU model of its CPU (`tests/binaries.sh`).
- **Result:** the rpi5 ones need ARMv8.2, which a Pi 3 or 4 does not have; the linux-* ones run everywhere.

## ADR-27: Scripts run where they are started, and in the devcontainer when a tool is missing

Status: accepted

- **Why:** GitHub Actions installs the tools and runs the scripts directly, as in somfy2mqtt; a computer with only Docker should
  still work.
- **Choice:** `Taskfile.yml` only names the commands; the work is in `scripts/`. `require` in `scripts/lib.sh` runs the script
  again in the devcontainer (`scripts/devcontainer.sh`) when a tool is missing here. `task tools:install` installs the tools on a
  computer (Homebrew on a Mac).
- **Other options:** always the devcontainer (ADR-12: slower in GitHub Actions); never (Rust and every linter on every computer).
- **Result:** Docker is still the only requirement. A script may run on a Mac with the tools of the Mac: their versions can
  differ from the pinned ones.

## ADR-28: arm64 is built on arm64, not cross-compiled with zig

Status: accepted

- **Why:** since Rust 1.100, rustc links every aarch64 Linux binary with `--fix-cortex-a53-843419`: the fix of an erratum of
  the Cortex-A53, the CPU of the Pi 3 and Zero 2, by which some loads read a wrong address. zig cannot link with it (its `cc`
  refuses the flag, and its linker never applies the fix by itself), so the arm64 build on an amd64 machine failed. Leaving the
  flag out would make binaries that can go wrong on exactly the Pi 3.
- **Choice:** the Containerfile picks the build stage by the architecture of the platform: `rust-amd64` and `rust-arm` run on
  the build machine and cross-compile with zig, as in ADR-21; `rust-arm64` runs on arm64 and links with Alpine's gcc and
  binutils, which apply the fix. `scripts/build.sh` gives each binary the platform of its Rust target. GitHub Actions builds
  the arm64 binaries on an arm64 runner, the others on amd64, and one job tests them together and makes `SHA256SUMS`.
- **Other options:** a wrapper around zig that drops the flag (the smallest change, without the fix for the Pi 3); clang and
  lld of Alpine with an aarch64 sysroot from `apk --arch aarch64` (keeps the fix and the cross-compile, but a second toolchain
  next to zig).
- **Result:** on an amd64 computer the arm64 build stage runs in QEMU, which is slow: Docker Desktop has QEMU, Linux needs
  `docker run --privileged --rm tonistiigi/binfmt --install arm64`. On an arm64 computer, such as a Mac, nothing changes. The
  build workflow has one job more, `binaries-build`, in the `needs` of `checks` (ADR-24).

## ADR-29: One multi-arch image of the tested images, with SBOM, provenance and a signed VEX

Status: accepted

- **Why:** asked for by the maintainer: one multi-arch image as the result, and an SBOM and a VEX with it when it is
  published, as the Docker Hardened Images have, so that a scanner sees what is in it and which findings do not apply. And
  what is published is what was tested: the images are promoted, not built again.
- **Choice:** each architecture is built once on its own runner (ADR-28), with BuildKit's SBOM and provenance
  (`--sbom=true --provenance=mode=max`), by a BuildKit in a container (`BUILDKIT_IMAGE` of `versions.env`, which the docker
  driver is not), as an OCI layout in `build/`. That layout is loaded into Docker for the test (with the `manifest.json` of
  `docker save`, for Docker without the containerd image store), and the script checks that Docker has exactly that image.
  After the test, crane pushes the bytes of the layout by digest, and checks that the registry has the tested digest. The
  release job makes one index of the three digests, `<version>` and `latest`, which keeps the attestations of each: a tag,
  no build. The binary is built with `cargo auditable`, so the SBOM lists the crates
  that are in it (zig gets `-Wl,--undefined=` as `-Wl,-u,`, which it accepts). The VEX is an OpenVEX file in the repository,
  `vex/dsmr2mqtt.openvex.json`, written by hand; cosign attaches it to the index and to each platform as a signed attestation,
  and signs them, without a key: with the OIDC token of the workflow, logged in Sigstore's public transparency log.
- **Other options:** a second build for the push (from BuildKit's cache the same layers, but another creation time, so
  another digest than the tested one); one build that writes the layout and loads into Docker at the same time (BuildKit
  0.35 then wrote an `index.json` that named another index than the one in the layout); the push before the test, and the
  test of the pulled image (an untagged image in the registry for every failed test, and pull requests cannot push); one
  `docker buildx build` for the three platforms on one runner (arm64 in QEMU, ADR-28); the tags
  `<version>-<arch>` as before (three tags that nobody needs); an SBOM of the build stage (the Rust toolchain and Alpine, not
  what is in the image); the VEX unsigned, with oras (a scanner cannot tell who wrote it); Docker Scout (a login, and not open).
- **Result:** no `<version>-<arch>` tags any more. A release needs `id-token: write` for cosign. The VEX is only as good as
  the review behind it: a statement says why a finding does not apply, and is changed when that is no longer true.
  `task validate -- vex` checks its form, not its truth. `cosign verify` with the identity of the workflow shows where an image
  comes from.

## ADR-30: Every topic of dsmr-reader that Home Assistant's DSMR Reader reads

Status: accepted

- **Why:** a check against Home Assistant's DSMR Reader integration: its gas sensor that is on by default, its day totals and
  its quarter-hour peak read topics that dsmr2mqtt did not send, so they stayed empty; asked for by the maintainer to fix.
- **Choice:** keep the topics of ADR-3, and also send, from the same readings, dsmr-reader's `consumption/gas/*`,
  `day-consumption/electricity*` and `gas`, `consumption/quarter-hour-peak-electricity/*` and `meter-stats/rejected_telegrams`,
  computed as dsmr-reader does (read in its source, v6). Computed values go out when they change. With it, the fixes the
  check found: no `electricity_tariff` from a meter that sends none (Home Assistant showed it as "high"); no water or other
  meter as gas, only a gas meter or one that does not say what it is; the gas flow also with a reading without gas used (it
  kept its old value); and a warning in the log for `format legacy` or another `topic_prefix`, which Home Assistant cannot read.
- **Other options:** MQTT discovery of Home Assistant (a new set of topics, only for Home Assistant: ADR-3); a quarter-hour peak
  only from Belgian meters, from their `1-0:1.4.0` (dsmr-reader computes it for every meter, from the energy); QoS 1 instead
  of 0 (Home Assistant subscribes with 1, but a new telegram follows within seconds; the retained values stay right).
- **Result:** more messages on the broker, some per telegram (the day totals while energy is used), some per quarter or per
  gas reading. The costs and the month and year totals of dsmr-reader are not sent: they need its database and prices.

## ADR-31: Every merge to main is a release, with the version yyyy.m.index

Status: accepted

- **Why:** asked for by the maintainer: Cargo needs semver, and `yyyymm.index` is not, so the package stayed `0.0.0`, which
  the SBOM of the image and `cargo auditable` named instead of the release; and the chart needed a version of its own,
  `<yyyymm>.<index>.0`. One form that every tool takes: Cargo, Helm, OCI tags, GitHub releases, Renovate.
- **Choice:** as ADR-15, with the version `yyyy.m.index`: the year, the month and an index that starts at 0 in every month,
  `2026.12.0`, `2026.12.1`, then `2027.1.0`. The month has no leading 0: semver does not allow one, so `2027.01.0` is refused.
  The build of a release sets the version of the package in its copy of `Cargo.toml` and `Cargo.lock` (the line after
  `name = "dsmr2mqtt"`), and the program reports that version (`CARGO_PKG_VERSION`; `0.0.0` is `dev`): one number, no
  `DSMR2MQTT_VERSION` beside it. The chart has the release as its version and `appVersion`. `scripts/version.sh next` only counts
  the tags of the new form. The ruleset protects the tags of the new form and of the old one.
- **Other options:** `yyyy.mm.index` with a leading 0 (not semver: Cargo and Helm refuse `2027.01.0`); keeping
  `yyyymm.index` and a version of its own for Cargo and the chart (two numbers for one release); `yyyymm.index.0` (semver, but a
  third number that says nothing).
- **Result:** the releases `202612.0` to `202612.2` and their charts sort higher in semver than every new release: a tool that
  takes the highest version takes them, until they are deleted. The order of the months stays right in semver (`2027.9.0` before
  `2027.10.0`), but not as text.
