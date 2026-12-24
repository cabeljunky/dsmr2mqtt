# Topics

The topics of [dsmr-reader](https://github.com/dsmrreader/dsmr-reader), with the prefix `dsmr` (`topic_prefix`). Only values
that changed are sent. Everything is sent again when the connection to the broker comes back, and when Home Assistant
announces itself with `online` on `homeassistant/status`. Design: ADR-3.

## Formats

`--format` decides how values are written:

| Value | `dsmr-reader` (default) | `legacy` (as the C version) |
| --- | --- | --- |
| Power | kW, `0.182` | W, `182` |
| Voltage | V, `227.8` | V, `227.800` |
| Current | A, whole, `1` | A, `1.600` |
| Energy, gas | kWh / m³, `143.608` | kWh / m³, `143.608` |
| Timestamps | ISO 8601 in UTC, `2023-02-01T14:50:56Z` | Unix time, `1675263056` |
| `dsmr_version` | `50` | `5.0` |
| Retained | every message | gas messages only |

## dsmr-reader topics

| Topic | |
| --- | --- |
| `dsmr/reading/timestamp` | time of the telegram |
| `dsmr/reading/id` | meter equipment ID |
| `dsmr/reading/electricity_delivered_1`, `_2` | energy used per tariff |
| `dsmr/reading/electricity_returned_1`, `_2` | energy returned per tariff |
| `dsmr/reading/electricity_delivered_today`, `electricity_returned_today` | energy since midnight |
| `dsmr/reading/electricity_currently_delivered`, `_returned` | power |
| `dsmr/reading/phase_currently_delivered_l1` … `_l3` | power per phase |
| `dsmr/reading/phase_currently_returned_l1` … `_l3` | power returned per phase |
| `dsmr/reading/phase_voltage_l1` … `_l3` | voltage |
| `dsmr/reading/phase_power_current_l1` … `_l3` | current |
| `dsmr/reading/extra_device_timestamp` | time of the gas reading |
| `dsmr/reading/extra_device_delivered` | gas meter reading |
| `dsmr/reading/extra_device_delivered_rate` | gas flow, m³/h |
| `dsmr/meter-stats/dsmr_version`, `electricity_tariff`, `switch_pos` | |
| `dsmr/meter-stats/message_short`, `message_long` | text messages |
| `dsmr/meter-stats/power_failure_count`, `long_power_failure_count` | |
| `dsmr/meter-stats/voltage_sag_count_l1` … `_l3` | |
| `dsmr/meter-stats/voltage_swell_count_l1` … `_l3` | |

- Meters with a single energy register (`1-0:1.8.0`, as in Sweden and Luxembourg) report it as tariff 1, like dsmr-reader does.
- "Today" totals count from the first telegram after midnight (or after start-up), in `timezone`.
- Meters that send no P1 version (Fluvius) get no `dsmr_version`.
- The gas meter is chosen like dsmr-reader does: of the M-bus channels with a reading, gas meters come first (not water meters),
  then the newest reading.

## Extra topics

These are not part of dsmr-reader. They are only sent by meters that report the value. Power is written like the other power
values (kW or W):

| Topic | Sent by |
| --- | --- |
| `dsmr/reading/electricity_average_demand` | Belgium (current quarter hour, `1-0:1.4.0`) |
| `dsmr/reading/electricity_maximum_demand_month` | Belgium (`1-0:1.6.0`) |
| `dsmr/reading/electricity_maximum_demand_month_timestamp` | Belgium |
| `dsmr/meter-stats/version_info` | Belgium (`0-0:96.1.4`) |
| `dsmr/meter-stats/fuse_threshold_l1` … `_l3` (A) | Belgium (`1-0:31.4.0` …) |
| `dsmr/reading/reactive_currently_delivered`, `_returned` | Sweden, Luxembourg |
| `dsmr/reading/reactive_delivered_total`, `_returned_total` (kvarh) | Sweden, Luxembourg |
| `dsmr/reading/phase_reactive_currently_delivered_l1` … `_l3` (and `_returned_`) | Sweden |
