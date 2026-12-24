# Operations

Running dsmr2mqtt in a container, and watching it: health checks, metrics, OpenTelemetry and logging.

## Which image

`ghcr.io/<owner>/dsmr2mqtt` has one image for three platforms, and Docker pulls the right one by itself:

| Machine | Operating system | Platform |
| --- | --- | --- |
| PC, server | 64-bit | `linux/amd64` |
| Raspberry Pi 3, 4, 5 | 64-bit (Raspberry Pi OS 64-bit, Ubuntu) | `linux/arm64` |
| Raspberry Pi 2, 3, 4, 5 | 32-bit (Raspberry Pi OS 32-bit) | `linux/arm/v7` |

`uname -m` tells which: `aarch64` is arm64, `armv7l` is arm/v7. The Raspberry Pi Zero and 1 (`armv6l`) have no image.

## Docker and Podman

The service `dsmr2mqtt` of [`compose.yaml`](../compose.yaml) runs it: set `APP_SERIAL` (the serial device) and `APP_MQTT_URL`
(the broker) in `.env` (`task setup`), and start it:

```sh
docker compose up -d                    # a release from IMAGE_REPOSITORY:IMAGE_TAG; or --build for your own
```

The other settings are in that file, as comments. Without compose:

```sh
docker run -d --device /dev/ttyUSB0 -e DSMR_MQTT_URL=broker.lan dsmr2mqtt
```

The image has a `HEALTHCHECK` (`dsmr2mqtt probe ready`), so `docker ps` shows `healthy` when MQTT is connected and telegrams
arrive. Docker only reports it; it does not restart an unhealthy container.

## Kubernetes

The Helm chart: [Kubernetes](kubernetes.md). Without Helm,
[`examples/kubernetes/dsmr2mqtt.yaml`](../examples/kubernetes/dsmr2mqtt.yaml) has a ConfigMap with the config file, a Deployment with
the three probes and a hardened security context, and a Service for Prometheus. The comments at the top show how to apply it.

- One replica, with `strategy: Recreate`: two readers cannot share a serial port.
- A `nodeSelector` puts the pod on the node with the P1 cable.
- The ConfigMap is mounted as a directory, so changes reach the program (ADR-4), within about a minute.
- The password comes from a Secret, through `password_file`.

## Serial device

The image runs as user `nonroot` (uid 65532, as in the Docker Hardened Images) in group `dialout` (gid 20, as on Debian and Ubuntu). If the device belongs to
another group on your host (`ls -ln /dev/ttyUSB0`), add it with `--group-add <gid>`, `group_add` in compose, or
`supplementalGroups` in Kubernetes.

On Kubernetes, a `hostPath` volume is not enough on most runtimes: the container may only open the devices it was given. Use a
device plugin, such as [generic-device-plugin](https://github.com/squat/generic-device-plugin), and request the device as a
resource; or, if you have to, `privileged: true`. The manifest has both, as comments.

Docker Desktop on macOS and Windows cannot pass a USB serial device into a container.

## Health checks

An HTTP server on `health.listen` (default `0.0.0.0:8080`; `off` closes it). Design: ADR-7.

| Path | 200 when | Use |
| --- | --- | --- |
| `/startupz` | the settings are applied, the meter is open, MQTT is set up | startup probe |
| `/livez` (also `/healthz`) | the main loop ran in the last 60 seconds | liveness probe: restart when stuck |
| `/readyz` | started, MQTT connected, and a telegram within `telegram_timeout` | readiness probe, `HEALTHCHECK` |
| `/status` | always: the state as JSON | people |
| `/metrics` | always: Prometheus text | Prometheus |

Otherwise the checks answer `503` with the reason, such as `not connected to the MQTT broker` or `no telegram for 75s`.

Liveness does not depend on the broker or the meter: restarting does not bring them back, and the program reconnects by itself.
Readiness tells you that something outside is wrong.

`dsmr2mqtt probe [startup|live|ready]` asks a running program, for a container without `curl` or `wget`. It finds the address in
the same settings (`--health-listen`, `DSMR_HEALTH_LISTEN`, `--config`), or takes `--address`. Exit code 0: passes; 1: fails or no
answer; 2: the health checks are off.

```sh
docker exec dsmr2mqtt dsmr2mqtt probe ready
```

```json
{"version":"2026.12.0","uptime_seconds":9,"startup":true,"live":true,"ready":true,"mqtt_connected":true,
 "last_telegram_seconds_ago":0,"telegrams":10,"rejected":0,"parse_errors":0,"messages":55,"dropped":0}
```

When the serial device is a named pipe without data, a read can block, and `/livez` fails after 60 seconds. A serial port never
blocks for more than a second.

## Metrics

The same measurements go to Prometheus (`/metrics`) and to OpenTelemetry; they are listed in
[`src/metrics.rs`](../src/metrics.rs). Design: ADR-8.

| OpenTelemetry | Prometheus | Labels |
| --- | --- | --- |
| `dsmr.energy` (kWh) | `dsmr_energy_kilowatthours_total` | `direction` (delivered, returned), `tariff` (1, 2) |
| `dsmr.power` (kW) | `dsmr_power_kilowatts` | `direction` |
| `dsmr.phase.power` (kW) | `dsmr_phase_power_kilowatts` | `direction`, `phase` (l1, l2, l3) |
| `dsmr.phase.voltage` (V) | `dsmr_phase_voltage_volts` | `phase` |
| `dsmr.phase.current` (A) | `dsmr_phase_current_amperes` | `phase` |
| `dsmr.tariff` | `dsmr_tariff` | |
| `dsmr.power_failures` | `dsmr_power_failures_total` | `kind` (short, long) |
| `dsmr.voltage_events` | `dsmr_voltage_events_total` | `kind` (sag, swell), `phase` |
| `dsmr.gas` (m³) | `dsmr_gas_cubic_meters_total` | |
| `dsmr2mqtt.telegrams` | `dsmr2mqtt_telegrams_total` | |
| `dsmr2mqtt.telegrams.rejected` | `dsmr2mqtt_telegrams_rejected_total` | |
| `dsmr2mqtt.telegrams.parse_errors` | `dsmr2mqtt_telegrams_parse_errors_total` | |
| `dsmr2mqtt.messages` | `dsmr2mqtt_messages_total` | |
| `dsmr2mqtt.messages.dropped` | `dsmr2mqtt_messages_dropped_total` | |
| `dsmr2mqtt.mqtt.connected` | `dsmr2mqtt_mqtt_connected` | |
| `dsmr2mqtt.ready` | `dsmr2mqtt_ready` | |
| `dsmr2mqtt.telegram.age` (s) | `dsmr2mqtt_last_telegram_age_seconds` | |
| `dsmr2mqtt.uptime` (s) | `dsmr2mqtt_uptime_seconds` | |

The meter's values appear after the first telegram. Phases that a single-phase meter does not have are left out.

## OpenTelemetry

The metrics above, and with `logs = true` also the log, go to a collector over OTLP/HTTP with protobuf (`/v1/metrics`,
`/v1/logs`). It is on when an endpoint is set:

```toml
[opentelemetry]
endpoint = "http://otel-collector:4318"
interval = 60
logs = true
headers = { authorization = "Bearer <token>" }
```

The usual variables of the OpenTelemetry SDK work as well: `OTEL_EXPORTER_OTLP_ENDPOINT` (which turns the export on),
`OTEL_EXPORTER_OTLP_METRICS_ENDPOINT`, `OTEL_EXPORTER_OTLP_HEADERS`, `OTEL_SERVICE_NAME` and `OTEL_RESOURCE_ATTRIBUTES`. A
setting of dsmr2mqtt wins over them. The resource has `service.name` (`dsmr2mqtt`) and `service.version`. An `https://` endpoint
uses the system's root certificates.

Only the program's own log records are exported, not those of the libraries. When the program stops, it sends what it still has.
If the collector is away, that export is lost and the next one comes at the next interval; the program keeps working.

## Logging

On stderr, at `[logging] level` (`info`). This can all change while running, through the config file:

- `telegrams = true`: every telegram read from the meter.
- `messages = true`: every MQTT message sent.
- `statistics_interval = 300`: every 300 seconds a line like `Last 300s: 300 telegrams (0 rejected, 0 with parse errors), 9123
  messages (0 dropped), MQTT connected`.

If `RUST_LOG` is set, it decides what is logged instead of `level`, as usual for Rust programs.
