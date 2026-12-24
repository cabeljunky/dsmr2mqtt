# Use cases

The requirements of dsmr2mqtt: for each one, what a user needs, where it is explained, the decisions behind it, and the tests
that prove it. A new feature starts here, as a new use case with its tests; the reasons for the design are in
[decisions](decisions.md).

Each test is written as `` - `file`: "text" ``, where the text is in that file, usually the name of a test function.
`task validate -- docs` fails when a use case has no test, or names a file or text that is not there.

## UC-1: Read my smart meter, whatever its make or DSMR version

I connect a P1 cable to my meter, and dsmr2mqtt reads it: DSMR 2.2 to 5.0.2, and the P1 variants of Belgium and Sweden,
without a setting for the version. Which meters, where: [meters](meters.md).

How: [Configuration](configuration.md#serial-device), [meters](meters.md). Design: ADR-1, ADR-9, ADR-18.

- `tests/dsmr_reader.rs`: "fn every_telegram_parses_completely"
- `tests/telegrams.rs`: "fn dsmr3_value_on_next_line"
- `src/parser.rs`: "fn dsmr2_gas"
- `src/reader.rs`: "fn accepts_lf_only_end"
- `tests/telegrams.rs`: "fn dsmr2_2"
- `src/source.rs`: "fn switches_between_8n1_and_7e1"
- `src/source.rs`: "fn dsmr3_telegram_with_parity_bits_is_read"
- `src/source.rs`: "fn at_115200_the_8th_bit_stays"

Not tested: a real serial port; the switch to 9600 baud 7E1 is tested on a pseudo-terminal. Luxembourg's Smarty meters encrypt
their telegrams, which dsmr2mqtt cannot decrypt: only a decrypted telegram is tested. No recorded telegram of a Belgian e-MUCS
2.1 or a DSMR 6 meter.

## UC-2: The values in Home Assistant, as dsmr-reader publishes them

Sensors made for dsmr-reader, or for the C version of dsmr2mqtt, work without a change.

How: [Topics](topics.md). Design: ADR-3.

- `tests/telegrams.rs`: "fn dsmr_reader_format"
- `tests/telegrams.rs`: "fn legacy_format"
- `tests/dsmr_reader.rs`: "fn values_match_dsmr_reader"
- `src/publisher.rs`: "fn reconfigure_resends_with_new_settings"

## UC-18: Every sensor of Home Assistant's DSMR Reader gets its value

I add Home Assistant's DSMR Reader integration, and its sensors of gas, of today and of the quarter-hour peak show values,
with the right units, without a template of my own.

How: [Topics](topics.md#home-assistant). Design: ADR-3, ADR-30.

- `src/publisher.rs`: "fn gas_consumption_as_dsmr_reader"
- `src/publisher.rs`: "fn day_consumption_per_tariff"
- `src/publisher.rs`: "fn quarter_hour_peak_of_whole_quarters"
- `src/publisher.rs`: "fn rejected_telegrams_are_counted"
- `src/publisher.rs`: "fn no_tariff_without_one_from_the_meter"
- `src/publisher.rs`: "fn gas_meter_choice"
- `src/publisher.rs`: "fn gas_rate"
- `src/main.rs`: "fn notes_on_settings_home_assistant_cannot_read"
- `tests/dsmr_reader.rs`: "gas for Home Assistant"

Not tested: Home Assistant itself; the topics, units and conversions were compared with the source of its DSMR Reader
integration (`definitions.py`, `sensor.py`), and the values with the source of dsmr-reader v6. The costs and the month and year
totals stay empty: dsmr2mqtt has no prices and no database.

## UC-3: Never a wrong value

A telegram that was cut off or damaged on the cable is skipped, not published.

How: nothing to do. Design: ADR-2.

- `src/telegram.rs`: "fn rejects_wrong_crc"
- `src/telegram.rs`: "fn rejects_incomplete_telegram"
- `src/reader.rs`: "fn overlong_telegram_is_dropped"
- `tests/telegrams.rs`: "fn bad_line_keeps_previous_value"

## UC-4: Change a setting without a restart

I change the config file, and the program uses the new value within seconds. A mistake in the file changes nothing.

How: [Configuration](configuration.md#changes-while-running). Design: ADR-4.

- `src/config.rs`: "fn watcher_reports_each_change_once"
- `src/config.rs`: "fn command_line_wins_over_file"
- `src/config.rs`: "fn changes_are_named"
- `tests/container.sh`: "a broken config file is refused at the start"

## UC-5: A safe connection to my broker

User name and password, also from a file, and TLS, with or without my own CA and a client certificate.

How: [Configuration](configuration.md#mqtt-security). Design: ADR-6.

- `src/mqtt.rs`: "fn tls_reads_the_given_files"
- `src/mqtt.rs`: "fn credentials_must_fit_together"
- `src/config.rs`: "fn password_file"
- `tests/container-structure-test.yaml`: "root certificates, for MQTT over TLS without a CA file"

## UC-6: Run it in a container, and let the platform watch it

Docker, Podman or Kubernetes can see that it started, that it is not stuck, and that it does its job. It stops cleanly.

How: [Operations](operations.md#health-checks). Design: ADR-7, ADR-21.

- `src/health.rs`: "fn ready_needs_mqtt_and_a_recent_telegram"
- `src/health.rs`: "fn live_fails_when_the_loop_is_stuck"
- `src/health.rs`: "fn server_and_probe"
- `tests/container.sh`: "without a broker it is not ready"
- `tests/container.sh`: "Docker gets the health check of the image"
- `tests/container.sh`: "a graceful stop"
- `src/source.rs`: "fn a_silent_pipe_times_out_so_a_stop_is_noticed"

Not tested: Kubernetes itself, apart from the runs by hand of UC-13.

## UC-7: See it in my monitoring

The meter's values and the program's counters in Prometheus, or in anything that takes OpenTelemetry; the log too.

How: [Operations](operations.md#metrics). Design: ADR-8.

- `src/metrics.rs`: "fn meter_values"
- `src/metrics.rs`: "fn prometheus_text"
- `src/otel.rs`: "fn exports_metrics"
- `src/logging.rs`: "fn only_own_records_are_exported"

## UC-8: A small, distroless image that needs no rights

The image has only the program, the CA certificates and the time zones: no shell, package manager or library, as a Docker
Hardened Image. It runs as `nonroot` in group `dialout`, and can open the serial device.

How: [Building](building.md#container-image). Design: ADR-21.

- `tests/container-structure-test.yaml`: "distroless: no shell"
- `tests/container-structure-test.yaml`: "distroless: no package manager"
- `tests/container-structure-test.yaml`: "distroless: no busybox, the shell and tools of Alpine"
- `tests/container-structure-test.yaml`: "distroless: no /lib, so no C library or apk database; the binary is static"
- `tests/container-structure-test.yaml`: "nonroot, as in the Docker Hardened Images, in group dialout"
- `tests/container-structure-test.yaml`: "no Rust toolchain in the runtime image"
- `tests/container-structure-test.yaml`: "the binary runs: loader and libraries present"
- `tests/container.sh`: "the metrics for Prometheus"

Not tested: a serial device in the container; the tests use a FIFO.

## UC-9: Find out what happens

I can switch on more logging while it runs: every telegram, every message, and a summary now and then.

How: [Operations](operations.md#logging). Design: ADR-4.

- `src/logging.rs`: "fn summary_after_interval"
- `src/logging.rs`: "fn level_can_change"
- `src/config.rs`: "fn statistics_zero_is_off"

## UC-10: Build and test it with nothing but Docker

On any computer with Docker, the same commands build the program and the binaries for every Raspberry Pi, run every test and
check, and build the image. A script that misses a tool runs in the devcontainer, a Docker Hardened Image with the pinned
tools.

How: [Building](building.md), [Development](development.md), [Tests](testing.md). Design: ADR-23, ADR-27.

- `tests/unit.sh`: "a script without its tools runs again in the devcontainer"
- `tests/unit.sh`: "in the devcontainer a missing tool stops the script"
- `tests/unit.sh`: "task build runs in the devcontainer service of .devcontainer/compose.yaml, after compose.yaml for its .env"
- `tests/unit.sh`: "on Linux the files keep the owner of the caller"
- `tests/unit.sh`: "the devcontainer builds in target/linux, apart from the builds of the computer"
- `tests/unit.sh`: "the settings of the app are no DSMR_ variables, which the program and its tests would read"
- `tests/unit.sh`: "shellcheck reads validation/shellcheckrc"

Not tested here: the image of the devcontainer; GitHub Actions builds it on every pull request. Podman: the scripts accept
`CONTAINER_ENGINE=podman`, but only Docker was tried.

## UC-11: A release for my machine and my Raspberry Pi, with a version that says when

Every merge to `main` is a release, `yyyy.m.index` such as `2026.12.0`, that `dsmr2mqtt --version`, `/status` and the OpenTelemetry resource report.
It has an image for PCs (amd64) and every Raspberry Pi 2, 3, 4 and 5: arm64 with a 64-bit OS, arm/v7 with a 32-bit one, and
Docker picks the right one. It also has static binaries, for every machine of an architecture and for the CPU of each Pi.

How: [GitHub Actions](ci.md), [Versions](versions.md#release). Design: ADR-31, ADR-21, ADR-26, ADR-28.

- `tests/unit.sh`: "task build makes static binaries of both Raspberry Pi OS variants"
- `tests/unit.sh`: "task build makes binaries for the CPU of a Raspberry Pi 2, 3, 4 and 5, for the OS variants they have"
- `tests/unit.sh`: "the binary of a Raspberry Pi 5 is built for its Cortex-A76"
- `tests/unit.sh`: "the binary of a Raspberry Pi 2 is built for its Cortex-A7, 32-bit"
- `tests/unit.sh`: "the arm64 binaries are built on arm64, where the linker has the fix of the Cortex-A53"
- `tests/unit.sh`: "the armv7 binaries are built for arm/v7, cross-compiled on the build machine"
- `tests/unit.sh`: "the build stage of arm64 runs on arm64, that of amd64 and arm/v7 on the build machine"
- `tests/unit.sh`: "task build -- arm64 makes only the arm64 binaries, for a runner of that architecture"
- `tests/unit.sh`: "task build -- amd64 armv7 makes the others"
- `tests/binaries.sh`: "every binary starts on a model of the CPU of its Raspberry Pi"
- `tests/binaries.sh`: "a binary for every Raspberry Pi 2, 3, 4 and 5"
- `tests/unit.sh`: "in GitHub Actions a release publishes to ghcr.io of the repository"
- `tests/unit.sh`: "a repository of ENV_FILE wins over ghcr.io"
- `tests/unit.sh`: "outside GitHub Actions nothing is published without IMAGE_REPOSITORY"
- `tests/unit.sh`: "the index starts at 0"
- `tests/unit.sh`: "numbers, not text: 10 after 9"
- `src/main.rs`: "fn version_is_dev_or_a_release"
- `.github/workflows/build.yml`: "linux/arm/v7"

Not tested: a real Raspberry Pi. The binaries start on QEMU models of the CPU of each Pi; QEMU has no 32-bit model of the
Cortex-A53, A72 or A76, so the rpi3/4/5-armv7 ones start on its ARMv8 model `max`. The arm/v7 image is tested under QEMU,
the arm64 one on an arm64 runner. That the arm64 binaries are linked with the fix of the Cortex-A53 erratum is not checked
in them: it only changes code at a few addresses, and no test hits the erratum. The Raspberry Pi Zero and 1 (arm/v6) have
nothing. The steps that tag and release only
run on `main`.

## UC-12: Get everything through my own registry

The base images, the Alpine and Debian packages, the crates, Rust and the tools, in the image build, the binaries, the
devcontainer and GitHub Actions, can come from my own artifact registry, with the same settings as in somfy2mqtt; and the image
and the chart go to my registry.

How: [building](building.md#artifact-registry), [GitHub Actions](ci.md#registries). Design: ADR-22.

- `tests/unit.sh`: "the base images come from the mirror of .env"
- `tests/unit.sh`: "the packages in the image build come from the mirrors of .env"
- `tests/unit.sh`: "the token of the crates mirror is a build secret"
- `tests/unit.sh`: "the token is not a build argument"
- `tests/unit.sh`: "the devcontainer uses the registry of .env"
- `tests/unit.sh`: "compose.yaml runs the image of your registry"
- `Containerfile`: "replace-with = "mirror""

Tested by hand before ADR-22, with a local pull-through registry (ADR-16). Not tested since: a real mirror, and the workflows
against another registry than ghcr.io.

## UC-13: Run it on Kubernetes with Helm

`helm install` puts dsmr2mqtt on the node with the P1 cable, with the probes, a hardened pod, the password from a Secret, and
settings as values; a `helm upgrade` of a setting is applied without a restart. Each release publishes the chart, which runs
the image of that release.

The password and the certificates can come from OpenBao or Vault, and the pod may only reach DNS, the broker and the
collector.

How: [Kubernetes](kubernetes.md). Design: ADR-4, ADR-17, ADR-19, ADR-20.

- `tests/chart.sh`: "integers, not floats"
- `tests/chart.sh`: "a device plugin instead of the hostPath"
- `tests/chart.sh`: "a password without a user name"
- `tests/chart_config.rs`: "fn chart_configs_are_accepted"
- `scripts/chart.sh`: "helm lint --strict"
- `.github/workflows/build.yml`: "scripts/chart.sh push"
- `tests/chart.sh`: "OpenBao: the pod mounts what ESO makes"
- `tests/chart.sh`: "OpenBao: CA, certificate and key with a client certificate"
- `tests/chart.sh`: "out: DNS and the broker, nothing else"
- `tests/chart.sh`: "out: OpenBao is not reached by the pod (ESO does that)"

Tested by hand on a kind cluster, with Mosquitto and a pseudo-terminal as P1 port (see [Kubernetes](kubernetes.md#tests)),
the package pushed to and pulled from a local OCI registry, OpenBao with the External Secrets Operator (password and client
certificates), and the NetworkPolicy. Not tested: a real USB serial port on a node, a device plugin, the ServiceMonitor with a
Prometheus Operator, OpenBao over HTTPS, Stakater Reloader, and other CNIs than kindnet.

## UC-14: Keep every version pinned, and get a suggestion when there is a newer one

A build gives the same result tomorrow, and a pull request tells me about a newer Rust, base image, devcontainer or tool.

How: [Versions](versions.md). Design: ADR-25.

- `tests/unit.sh`: "the image is built from the pinned base images"
- `tests/unit.sh`: "versions.sh update rust writes rust-toolchain.toml"
- `tests/unit.sh`: "versions.sh update alpine pins the image by digest"
- `tests/unit.sh`: "versions.sh update devcontainer pins the base by digest, also in .devcontainer/compose.yaml"
- `tests/unit.sh`: "the pins agree after an update"
- `tests/unit.sh`: "a Containerfile with other versions"
- `tests/unit.sh`: "an image with another Rust than rust-toolchain.toml"
- `tests/unit.sh`: "a tool without a checksum"
- `tests/unit.sh`: "an action by tag"

Not tested here: the pull request that the `versions` workflow opens.

## UC-15: No secrets leave my installation

The broker password, keys and local settings are never in Git or in a build context.

How: `task validate -- secrets`. Design: ADR-22.

- `tests/unit.sh`: "local settings are never committed"
- `tests/unit.sh`: "a private key is never committed"
- `tests/unit.sh`: "the build context is an allowlist"
- `tests/unit.sh`: "load_env reads values and does not run them"

## UC-16: Only reviewed and tested changes reach main

Every change to `main` went through a pull request with a review and all checks, and has a name that says what it is.

How: [Rules of main](../CONTRIBUTING.md#rules-of-main), [Names](../CONTRIBUTING.md#names). Design: ADR-24.

- `tests/unit.sh`: "the ruleset of main requires the checks of every pull request"
- `tests/unit.sh`: "the job checks waits for every other job of the build"
- `tests/unit.sh`: "task github:rulesets updates a ruleset of the same name"
- `tests/unit.sh`: "task github:rulesets creates a ruleset that is not there yet"
- `tests/unit.sh`: "task github:rulesets -- owner/repo sets those of another repository"
- `tests/unit.sh`: "names: $want for $branch, $title"
- `tests/names.sh`: "Conventional Commits"

Not tested: the rulesets on GitHub itself, and `scripts/rulesets.sh` against the real API (the tests use a fake `gh`).
After a change of a file, an admin runs `task github:rulesets`.

## UC-17: Know what is in the image, where it comes from, and which findings do not apply

`docker pull` of a release gives the image of my platform from one multi-arch tag: the very image that was tested, not a
build of the same sources after the test. Its SBOM lists the crates in the binary, its
provenance says how it was built, and a signed VEX says which findings of a scanner do not apply, and why; cosign shows that
the release workflow of this repository made it.

How: [Building](building.md#sbom-and-vex), [GitHub Actions](ci.md). Design: ADR-28, ADR-29.

- `tests/unit.sh`: "the image of each architecture is built once, with its SBOM and provenance"
- `tests/unit.sh`: "the image is built in BuildKit of the pinned image, which can attach SBOM and provenance"
- `tests/unit.sh`: "it is built as an OCI layout in build/, from which the test and the push take it"
- `tests/unit.sh`: "the test gets that image in Docker"
- `tests/unit.sh`: "Docker with another image than the one that was built"
- `tests/unit.sh`: "the index of the image is what crane pushes, so the published digest is that of the tested image"
- `tests/unit.sh`: "the tested image is pushed as it is, by digest, without a tag of its own"
- `tests/unit.sh`: "a push builds nothing: what was tested is what is published"
- `tests/unit.sh`: "a push of another image than the tested one"
- `tests/unit.sh`: "a push of a staged image of another version"
- `tests/unit.sh`: "one multi-arch image of the three digests, as the version and latest"
- `tests/unit.sh`: "the multi-arch image is signed"
- `tests/unit.sh`: "the VEX is attached to the multi-arch image as a signed OpenVEX attestation"
- `tests/unit.sh`: "and to each platform, where a scanner of one platform looks"
- `tests/unit.sh`: "not to the attestation manifests beside the platforms"
- `tests/unit.sh`: "outside GitHub Actions cosign can sign with a key of COSIGN_KEY"
- `tests/unit.sh`: "the VEX of the repository is valid OpenVEX"
- `tests/unit.sh`: "accepted: a not_affected without a reason"
- `tests/unit.sh`: "accepted: a status that OpenVEX does not have"

Not tested here: the signing without a key, which only works in GitHub Actions; the first release does it. Tested by hand
with a local registry: each platform staged, tested and pushed with the same digest, the multi-arch image with the SBOM and provenance of each platform, the
crates in the SBOM, the VEX attestation with a cosign key, and grype that leaves out the findings of the VEX. The truth of a
VEX statement is not tested: it is a review.
