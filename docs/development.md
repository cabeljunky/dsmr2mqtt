# Development

## The devcontainer

[`.devcontainer/`](../.devcontainer), with its own `compose.yaml`: a Docker Hardened Image of Debian (`dhi.io`, pinned by digest in
`versions.env`), with the Rust of `rust-toolchain.toml`, every tool of `scripts/tools.txt` (pinned, with checksums), QEMU, gdb,
the Mosquitto clients and Claude Code, and a Mosquitto broker next to it. It uses the Docker of the computer through its socket,
for the image, the binaries and the CALM CLI. Its builds are in `target/linux`, apart from those of the computer. Design:
ADR-23, ADR-27.

Pulling its base needs `docker login dhi.io`, or a mirror in `REGISTRY_DHI_IO` (`.env`).

`.devcontainer/compose.yaml` is used after the `compose.yaml` of the app, which makes the root the folder of the project:
Docker Compose then reads the `.env` there, and the paths are from the root. `devcontainer.json` names both files in that
order, and so does `scripts/devcontainer.sh`; by hand:
`docker compose --file compose.yaml --file .devcontainer/compose.yaml run --rm devcontainer`. A `docker compose up` of the app
alone does not see the devcontainer.

The settings of the checks are in `validation/`: `hadolint.yaml`, `shellcheckrc`, `yamllint.yaml` and `schema-exceptions`.
`task validate` passes them to each tool, and the devcontainer gives them to the shellcheck and hadolint extensions of VS Code.
`.editorconfig` stays in the root, where editors look for it.

- **From a terminal:** `task <name>`, or the scripts in `scripts/`. A script that misses a tool starts the devcontainer for that
  command and stops it after; `task shell` gives a shell in it. `task tools:install` installs the tools on your computer
  instead (Homebrew on a Mac).
- **VS Code:** "Reopen in Container".
- **RustRover:** *File → Remote Development → Dev Containers*.

Inside the devcontainer, the scripts run directly.

Replay a recorded telegram and watch what is published:

```sh
task run                                       # from outside; or inside:
mosquitto_sub -h mosquitto -t 'dsmr/#' -v &
cargo run -- -d tests/data/p1-example-5.0.txt --log-messages
```

`DSMR_MQTT_URL` is set to the `mosquitto` service. To read a real meter in the devcontainer, uncomment `devices:` in
`.devcontainer/compose.yaml` (Linux only: Docker Desktop on macOS and Windows cannot pass a USB device through).

## Layout

```text
src/                 the program (table below)
tests/               tests on recorded telegrams (*.rs, data/), of the scripts (unit.sh), the chart, the image, the binaries
scripts/             what the tasks run; lib.sh has the shared parts, tools.txt the pinned tools
validation/          the settings of task validate
Taskfile.yml         the tasks
compose.yaml         the app
.devcontainer/       the devcontainer: its compose.yaml (after the one of the app), Containerfile, devcontainer.json
Containerfile        the image and the binaries
charts/dsmr2mqtt/    the Helm chart
certs/ca/            own CAs that the builds trust
examples/            Kubernetes and a config file to start from
docs/                the documentation and the architecture model
.github/             workflows, the tools action, Dependabot, the rulesets
versions.env         pinned versions; rust-toolchain.toml has Rust; .env.example: local settings
```

| File | What it does |
| --- | --- |
| `src/main.rs` | command line, the main loop, applying new settings |
| `src/config.rs` | settings from the command line, environment and config file; the watcher |
| `src/source.rs`, `src/reader.rs` | serial port or file; cutting the stream into telegrams |
| `src/telegram.rs`, `src/parser.rs`, `src/crc.rs` | checking and reading a telegram |
| `src/data.rs` | the values of the meter |
| `src/publisher.rs` | MQTT messages in the two formats |
| `src/mqtt.rs` | the MQTT connection, TLS |
| `src/health.rs` | health checks, status, the HTTP server, `probe` |
| `src/metrics.rs` | the list of measurements, Prometheus text |
| `src/otel.rs` | the OpenTelemetry export |
| `src/logging.rs` | logging, also to OpenTelemetry; the summary |

## A change

See [CONTRIBUTING.md](../CONTRIBUTING.md). In short: a use case with tests, within the decisions, the model when the
architecture changes, and `task validate` and `task test`.
