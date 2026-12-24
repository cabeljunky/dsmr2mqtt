# AGENTS.md

dsmr2mqtt reads a DSMR smart meter on its P1 port and publishes the values to MQTT. README.md has the layout; docs/ has the
details.

## How to work here

1. Find the use case of the change in [docs/use-cases.md](docs/use-cases.md), and read the decisions it names in
   [docs/decisions.md](docs/decisions.md).
2. Something new gets a use case first: what it is for, how to use it, its decisions, the tests that prove it, and what is not
   tested.
3. Keep to the decisions. If the change needs another choice, say so to the user; when they agree, add an ADR and mark the old one
   "Replaced by ADR-n". Do not work around a decision without saying so.
4. Write the tests, name them in the use case, and run them. `task validate -- docs` fails when a use case names a test that is
   not there.
5. A new or changed part, connection or flow: change the model in `docs/calm`, and run `task calm:docs`. Never edit the pages
   it makes.
6. Update the docs in the same change.

## Commands

```sh
task validate               # all checks of the files, also cargo fmt and clippy; -- <check> for one
task test                   # the Rust tests, the scripts with fakes, the chart
task test:rust -- <name>    # some Rust tests
task build -- all && task test:binaries     # the static binaries for every Raspberry Pi, on QEMU
task image:build && task test:container     # the image: structure, probes, metrics, graceful stop
task calm:docs              # when docs/calm changed
tests/names.sh <branch> <title>
```

A script that misses a tool runs in the devcontainer by itself (a Docker Hardened Image: `docker login dhi.io`); only Docker is
needed.

## Rules

- Work on a branch and open a pull request; never merge it yourself. Names: CONTRIBUTING.md#names. A new job in the build
  workflow goes in the `needs` of its job `checks` (ADR-24).
- Run `task validate` and `task test` after every change; `task test:container` when the image or the start changes.
- Pin every version: `versions.env`, `rust-toolchain.toml`, `scripts/tools.txt` with checksums, actions by commit, crates in
  Cargo.lock (ADR-25). `task validate -- versions` checks it.
- The image stays distroless and non-root (ADR-21): no shell or package manager in it, so a test cannot use one.
- No secrets in Git: no `.env`, keys or tokens.
- Scripts run in Bash on macOS and in the devcontainer: no GNU-only options on the host side.
- The topics and their formats are what users' Home Assistant setups depend on: change them only with a use case and an ADR.
- Say what was tested and what was not. A recorded telegram is not a serial port, and QEMU is not a Raspberry Pi.
- Code and text of other projects are only used under their licence. Do not copy files from private repositories.
