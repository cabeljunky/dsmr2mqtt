# dsmr2mqtt

Reads the telegrams of a DSMR smart meter (Netherlands, Belgium, Luxembourg, Sweden) on its P1 port and publishes the values to
an MQTT broker, with the topics of [dsmr-reader](https://github.com/dsmrreader/dsmr-reader), so that Home Assistant sensors made
for it keep working.

A Rust rewrite of [cabeljunky/dsmr2mqtt](https://github.com/cabeljunky/dsmr2mqtt), which was written in C on top of
[dsmr-p1-parser](https://github.com/lvzon/dsmr-p1-parser) and libmosquitto.

- DSMR 2.2 to 5.0.2, Belgium and Sweden, without a setting for the version; tested with telegrams of Iskra, Kaifa,
  Landis+Gyr, Fluvius and Kamstrup meters ([meters](docs/meters.md); not Luxembourg's encrypted Smarty)
- CRC check: damaged telegrams are skipped
- values as dsmr-reader writes them, or as the C version (`--format`)
- MQTT with user/password (or a password file) and TLS
- a config file whose changes apply without a restart
- health checks for Docker and Kubernetes, Prometheus metrics, and an OpenTelemetry export
- a Helm chart, published with every release
- a distroless, non-root image of about 10 MB (built on Alpine, like a Docker Hardened Image), for PCs and the Raspberry Pi
  2, 3, 4 and 5 (64-bit and 32-bit OS), and static binaries for every Raspberry Pi in each release

| Release file | For | CPU |
| --- | --- | --- |
| `dsmr2mqtt-linux-arm64` | Raspberry Pi OS 64-bit: Pi 3, 4, 5, Zero 2 | any ARMv8 |
| `dsmr2mqtt-linux-armv7` | Raspberry Pi OS 32-bit: Pi 2 and newer | any ARMv7 |
| `dsmr2mqtt-rpi2-armv7` | Pi 2, 32-bit OS | Cortex-A7 |
| `dsmr2mqtt-rpi3-arm64`, `-rpi3-armv7` | Pi 3, Zero 2 and Pi 2 v1.2, 64-bit or 32-bit OS | Cortex-A53 |
| `dsmr2mqtt-rpi4-arm64`, `-rpi4-armv7` | Pi 4, 400, CM4, 64-bit or 32-bit OS | Cortex-A72 |
| `dsmr2mqtt-rpi5-arm64`, `-rpi5-armv7` | Pi 5, 500, CM5, 64-bit or 32-bit OS | Cortex-A76 |
| `dsmr2mqtt-linux-amd64` | PCs and servers | any x86-64 |
| container image | amd64, arm64 and arm/v7: distroless, only the binary ([Operations](docs/operations.md)) | |
| `dsmr2mqtt-<version>.0.tgz` | the Helm chart for that image ([Kubernetes](docs/kubernetes.md)) | |

The binaries are static: they run on every Linux of their architecture. The `rpi*` ones are made for the CPU of that board and
may not run on an older one (the `rpi5` ones need ARMv8.2, which a Pi 3 or 4 does not have); the `linux-*` ones run on every
board of their architecture. `uname -m` on the Pi says which OS you have: `aarch64` (64-bit) or `armv7l` (32-bit).
`SHA256SUMS` has the checksums.

## Start

To run it: set the serial device and the broker in `.env` (`task setup`, then `APP_SERIAL` and `APP_MQTT_URL`), and
`docker compose up -d`. Or copy a binary to the Pi: `dsmr2mqtt -d /dev/ttyUSB0 -m broker.lan`.
[Operations](docs/operations.md) has Kubernetes and the rest.

To work on it you need Docker: a script that misses a tool runs in the devcontainer, a Docker Hardened Image with every tool;
run `docker login dhi.io` first (or set your mirror in `.env`). `task tools:install` puts the tools on your computer instead.

```sh
task setup                       # makes .env
task validate                    # check all files: fmt, clippy, scripts, Containerfiles, YAML, schemas, chart, versions, secrets
task test                        # the Rust tests, the scripts, the chart
task build                       # build/dsmr2mqtt-* for every Raspberry Pi
task image:build                 # the container image dsmr2mqtt:dev
task test:container              # start it, check the probes, stop it
task run                         # replay a recorded telegram to the devcontainer's broker
```

`task --list` shows every task.

## Documentation

- [Use cases](docs/use-cases.md): what it is for, and the tests that show that it works
- [Decisions](docs/decisions.md): why it is built like this
- [Architecture](docs/architecture.md): the parts and how they work together, in diagrams
- [Configuration](docs/configuration.md): every setting, the config file, MQTT security, changes while running
- [Topics](docs/topics.md): what is published, in which format
- [Meters](docs/meters.md): the DSMR versions and countries, and which are tested
- [Operations](docs/operations.md): Docker, Kubernetes, the serial device, health checks, metrics, OpenTelemetry, logging
- [Kubernetes](docs/kubernetes.md): the Helm chart
- [Building](docs/building.md): the binaries, the container image, your own registry
- [Tests](docs/testing.md): what is tested, and how to run it
- [Development](docs/development.md): the devcontainer, the layout, the code
- [Versions](docs/versions.md): pinned versions, releases
- [GitHub Actions](docs/ci.md): what runs when, what gets published

## Layout

```text
.env.example      settings; copy to .env
versions.env      pinned versions; rust-toolchain.toml has Rust, scripts/tools.txt the tools
Taskfile.yml      tasks; they call scripts/
scripts/          bash scripts
validation/       settings of task validate: shellcheck, hadolint, yamllint, files without a schema
src/              the program
tests/            tests on recorded telegrams, of the scripts (unit.sh), the chart, the image, the binaries, names.sh
Containerfile     the container image and the binaries
charts/dsmr2mqtt/ the Helm chart for Kubernetes
certs/ca/         own CAs that the builds trust
compose.yaml      the app; .devcontainer/compose.yaml the devcontainer, after it
examples/         Kubernetes, a config file
docs/             documentation and the architecture model
.github/          GitHub Actions, Dependabot, the rulesets
```

## Contribute

[CONTRIBUTING.md](CONTRIBUTING.md): how to make a change, the names of branches and pull requests, and the rules of `main`.

## License

Apache License 2.0, as the original. The telegrams in `tests/data/dsmr-reader/` are CC BY-NC 4.0, see
[their README](tests/data/dsmr-reader/README.md).
