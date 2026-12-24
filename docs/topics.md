# Topics

The topics of [dsmr-reader](https://github.com/dsmrreader/dsmr-reader), with the prefix `dsmr` (`topic_prefix`). Only values
that changed are sent. Everything is sent again when the connection to the broker comes back, and when Home Assistant
announces itself with `online` on `homeassistant/status`. Design: ADR-3, ADR-30.

## Home Assistant

Home Assistant's [DSMR Reader](https://www.home-assistant.io/integrations/dsmr_reader/) integration reads these topics. It
needs the defaults:

- `format` `dsmr-reader`. With `legacy` its sensors show power 1000 times too high (W where it reads kW), no times (it cannot
  read Unix times), and nothing after a restart of Home Assistant until a value changes (only gas is retained).
- `topic_prefix` `dsmr`: it only reads the topics under `dsmr/`.

dsmr2mqtt logs a warning at the start, and when the config file changes, when one of the two is otherwise. Its gas sensor, its
day totals and its quarter-hour peak read the topics of [Home Assistant's topics](#home-assistants-topics); its sensors of
costs, prices and the totals of a month or a year stay empty: dsmr-reader computes them from its database and the prices in
it, which dsmr2mqtt does not have. Home Assistant calls tariff `1` "low" and the others "high": right for Dutch meters, the
other way around for Belgian ones, whose tariff 1 is the day tariff.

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
| `dsmr/meter-stats/rejected_telegrams` | telegrams skipped since the start (bad CRC, cut off) |

- Meters with a single energy register (`1-0:1.8.0`, as in Sweden and Luxembourg) report it as tariff 1, like dsmr-reader does.
- "Today" totals count from the first telegram after midnight (or after start-up), in `timezone`.
- Meters that send no P1 version (Fluvius) get no `dsmr_version`, and meters that send no tariff no `electricity_tariff`.
- The gas meter is chosen like dsmr-reader does: of the M-bus channels with a reading, gas meters come first, then the newest
  reading. Without a gas meter, a channel that does not say what it is; never a water, heat or other meter.
- `extra_device_delivered_rate` comes with every new gas reading, also `0.000` when no gas was used.
- `rejected_telegrams` counts since dsmr2mqtt started; dsmr-reader counts since its database was made.

## Home Assistant's topics

The topics of dsmr-reader that Home Assistant's DSMR Reader reads, from the same readings. Computed values are sent when they
change.

| Topic | |
| --- | --- |
| `dsmr/consumption/gas/delivered` | gas meter reading, m³ (as `extra_device_delivered`) |
| `dsmr/consumption/gas/read_at` | time of the gas reading; of a DSMR 4 meter one hour earlier, as dsmr-reader: its hourly reading is of the hour before |
| `dsmr/consumption/gas/currently_delivered` | gas used since the previous gas reading, m³ |
| `dsmr/day-consumption/electricity1`, `electricity2` | energy used today per tariff, kWh |
| `dsmr/day-consumption/electricity1_returned`, `electricity2_returned` | energy returned today per tariff |
| `dsmr/day-consumption/electricity_merged`, `electricity_returned_merged` | both tariffs |
| `dsmr/day-consumption/gas` | gas used today, m³, from the last reading before midnight |
| `dsmr/consumption/quarter-hour-peak-electricity/average_delivered` | average power of the last quarter hour, kW |
| `dsmr/consumption/quarter-hour-peak-electricity/read_at_start`, `read_at_end` | times of its first and last telegram |

- A quarter hour starts at :00, :15, :30 or :45. Its average is the energy used between its first and last telegram, per hour,
  as dsmr-reader computes it; it is sent with the first telegram of the next quarter, for every meter. The quarter in which
  dsmr2mqtt starts is left out: it would be the average of a part of it.
- Gas and its times are retained in both formats; the rest as the other values.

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
