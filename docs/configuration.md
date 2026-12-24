# Configuration

Every setting can be given in three ways. The first one found wins:

1. on the command line,
2. as an environment variable,
3. in a config file (`--config <file>` or `DSMR_CONFIG`), see [`examples/config.toml`](../examples/config.toml).

An empty environment variable counts as not set. `dsmr2mqtt --help` describes every option. The option letters and
environment variables of the C version still work. Design: ADR-4.

| Command line | Environment | Config file | Default |
| --- | --- | --- | --- |
| `--config` | `DSMR_CONFIG` | | |
| `-d, --device` | `DSMR_SERIAL` | `[serial] device` | `/dev/ttyUSB0` |
| `-m, --mqtt-host` | `DSMR_MQTT_URL` | `[mqtt] host` | `localhost` |
| `-p, --mqtt-port` | `DSMR_MQTT_PORT` | `[mqtt] port` | 1883, with TLS 8883 |
| `-u, --mqtt-user` | `DSMR_MQTT_USER` | `[mqtt] username` | |
| `-w, --mqtt-password` | `DSMR_MQTT_PASSWORD` | `[mqtt] password` | |
| `--mqtt-password-file` | `DSMR_MQTT_PASSWORD_FILE` | `[mqtt] password_file` | |
| `--mqtt-tls` | `DSMR_MQTT_TLS` | `[mqtt] tls` | off |
| `-a, --mqtt-ca` | `DSMR_MQTT_CA` | `[mqtt] ca` | |
| `-c, --mqtt-cert` | `DSMR_MQTT_CRT` | `[mqtt] cert` | |
| `-k, --mqtt-key` | `DSMR_MQTT_KEY` | `[mqtt] key` | |
| `--client-id` | `DSMR_MQTT_CLIENT_ID` | `[mqtt] client_id` | `dsmr2mqtt-<pid>` |
| `-t, --topic-prefix` | `DSMR_MQTT_TOPIC` | `[mqtt] topic_prefix` | `dsmr` |
| `-f, --format` | `DSMR_FORMAT` | `[output] format` | `dsmr-reader` |
| `--timezone` | `DSMR_TIMEZONE` | `[output] timezone` | `Europe/Amsterdam` |
| `--log-level` (`-v` = debug) | `DSMR_LOG_LEVEL` | `[logging] level` | `info` |
| `--log-telegrams` | `DSMR_LOG_TELEGRAMS` | `[logging] telegrams` | off |
| `--log-messages` | `DSMR_LOG_MESSAGES` | `[logging] messages` | off |
| `--statistics-interval` | `DSMR_STATISTICS_INTERVAL` | `[logging] statistics_interval` | 0 (off) |
| `--health-listen` | `DSMR_HEALTH_LISTEN` | `[health] listen` | `0.0.0.0:8080`; `off` for none |
| `--telegram-timeout` | `DSMR_TELEGRAM_TIMEOUT` | `[health] telegram_timeout` | 60 seconds |
| `--otel` | `DSMR_OTEL` | `[opentelemetry] enabled` | on when an endpoint is set |
| `--otel-endpoint` | `DSMR_OTEL_ENDPOINT` | `[opentelemetry] endpoint` | `OTEL_EXPORTER_OTLP_ENDPOINT` |
| `--otel-interval` | `DSMR_OTEL_INTERVAL` | `[opentelemetry] interval` | 60 seconds |
| `--otel-logs` | `DSMR_OTEL_LOGS` | `[opentelemetry] logs` | off |
| | | `[opentelemetry] headers` | `OTEL_EXPORTER_OTLP_HEADERS` |
| | | `[opentelemetry] service_name` | `OTEL_SERVICE_NAME`, else `dsmr2mqtt` |

A switch without a value (`--mqtt-tls`) means `true`; `--mqtt-tls false` turns it off.

## Serial device

The P1 port: 115200 baud 8N1 (DSMR 4 and 5, and the Belgian and Swedish variants). With no valid telegram for 15 seconds, the
program tries 9600 baud 7E1 (DSMR 2.2 and 3.0), and back; at 9600 baud it also drops the parity bit, for cables that stay at 8
data bits. Nothing has to be set; see [meters](meters.md#the-serial-line). A regular file or a named pipe is read as it is,
which is how the tests and `task run` replay recorded telegrams.

The device belongs to a group, usually `dialout`; the user needs to be in it. See [Operations](operations.md#serial-device) for
containers.

## MQTT security

- User name and password: `username` with `password`, or `password_file` (e.g. `/run/secrets/mqtt_password` for a Docker or
  Kubernetes secret). A password in the command line or environment wins over one in the file. A password is never logged.
- TLS with a broker certificate from a public authority: `tls = true`. The system's root certificates are trusted; the image
  includes them.
- TLS with your own CA: `ca = "/certs/ca.crt"` (this turns TLS on).
- Client certificate: `cert` and `key` as well.

Wrong combinations, such as a password without a user name or a certificate without its key, stop the program at the start.

## Changes while running

The config file is checked every 2 seconds. When it changes, only what changed starts again:

| Changed | What happens |
| --- | --- |
| `[serial]` | the new device is opened; if that fails, the old one stays |
| `[mqtt]` (connection) | a new connection; the old one is closed |
| `topic_prefix`, `[output]` | new topics or format, and every value is sent again; daily totals carry on |
| `[logging]` | at once |
| `[health]` | the server moves to the new address; a new `telegram_timeout` applies at once |
| `[opentelemetry]` | the export stops, sends what it has, and starts with the new settings |

A file with a mistake is not applied: the error is logged and the current settings stay. A value set on the command line or in
the environment keeps winning over the file.

In a container, mount the directory that holds the config file, not the file itself. Many editors save by replacing the file,
and a container with a single mounted file keeps seeing the old one. The same goes for a Kubernetes ConfigMap mounted with
`subPath`.
