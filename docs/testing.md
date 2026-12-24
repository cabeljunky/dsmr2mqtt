# Tests

| Command | What it checks | Time |
| --- | --- | --- |
| `task validate` | the files: fmt, clippy (also for 32 bits), scripts, Containerfiles, compose, YAML, workflows, schemas, the chart, versions, CAs, no secrets, the model | a minute, the first time more |
| `task test:rust` | the Rust code: unit tests in every module, and the tests on recorded telegrams | seconds after the first build |
| `task test:unit` | the scripts, with fakes for Docker, crane and the network; the rules of the repository | seconds |
| `task test:chart` | the Helm chart: what it renders, its schema, and that the program accepts the config file it writes; no Kubernetes | seconds |
| `task test:binaries` | every binary of `build/` starts on a QEMU model of the CPU of its Pi 2, 3, 4 or 5 (after `task build -- all`) | a minute |
| `task test:container -- [image]` | a built image: its files, then it starts, answers the probes and the metrics, and stops cleanly | about a minute |
| `task calm:validate` | the model against the CALM schemas | seconds |
| `task ci` | validate, test, the binaries and the image: what GitHub runs | |

`task test` runs `test:rust`, `test:unit` and `test:chart`. A script that misses a tool runs in the devcontainer, so they need
only Docker (ADR-27). `task validate -- <check>` runs one check; the checks are listed in `scripts/validate.sh`, their settings
are in `validation/`.

## Recorded telegrams

- `tests/data/p1-example-{3.0,4.0,5.0}.txt` come from dsmr-p1-parser; the CRCs of the DSMR 4 and 5 examples were corrected,
  since the originals did not match their content. `tests/data/p1-example-2.2.txt` was written for this repository, after the
  layout of DSMR 2.2. `tests/telegrams.rs` uses them. Which meter each file is: [meters](meters.md#meters-in-the-tests).
- `tests/data/dsmr-reader/` are telegrams of real meters from the test suite of
  [dsmr-reader](https://github.com/dsmrreader/dsmr-reader): Iskra, Kaifa, Landis+Gyr, Fluvius, Smarty and Kamstrup.
  `tests/dsmr_reader.rs` checks that we read the same values from them as dsmr-reader does. These files are CC BY-NC 4.0, not
  Apache-2.0: see [their README](../tests/data/dsmr-reader/README.md).

## The image

[`tests/container-structure-test.yaml`](../tests/container-structure-test.yaml), then [`tests/container.sh`](../tests/container.sh):

- entrypoint, user `65532:20`, port 8080; `nonroot` in group `dialout`
- distroless: no shell, no package manager, no build tools or sources; CA certificates and time zones are there
- the binary starts: `--version` and `--help`; a missing device stops it with a message; `probe` fails when nothing runs
- a broken config file stops it with a message
- started on a FIFO as P1 port, without a broker: started and live, not ready; the health check of the image is reported, the
  metrics are served, and `docker stop` ends it with exit code 0

`tests/container.sh` uses the Alpine image of `versions.env` as helper, for the FIFO and to fetch `/metrics`: the image has no
shell or HTTP client.

## Names

`tests/names.sh <branch> <title>` checks a branch name and a pull request title ([CONTRIBUTING.md](../CONTRIBUTING.md#names)).

## What is not tested

- A real serial port. The switch between 115200 baud 8N1 and 9600 baud 7E1 is tested on a pseudo-terminal, which stays at 8
  data bits: that tests the dropped parity bit, not a cable that does 7E1.
- A real broker with TLS: the tests check that the certificates are read, not a TLS connection.
- Kubernetes: `task validate -- chart` checks the chart and the example against the Kubernetes schemas, and
  `tests/chart.sh` what the chart makes. The chart was installed by hand on a kind cluster ([Kubernetes](kubernetes.md#tests));
  that is not part of `task test`, and a real USB serial port on a node is not tested.
- The GitHub workflows, before they run on GitHub: actionlint checks them.
- A real Raspberry Pi: the binaries start on QEMU models of their CPU, and the arm/v7 image is tested under QEMU.
- Podman.
