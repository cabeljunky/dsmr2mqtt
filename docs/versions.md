# Versions

Every version is pinned, so a build gives the same result until someone changes a pin (ADR-25).

| File | What |
| --- | --- |
| `rust-toolchain.toml` | the Rust of every build, with its components and targets |
| `versions.env` | the base images of the `Containerfile` and of the devcontainer, by digest; the BuildKit of the pushes; the CALM CLI and its Node image |
| `Containerfile`, `compose.yaml` | the same as defaults of their `ARG`s and of `DEVCONTAINER_BASE`: `task validate -- versions` checks that they agree |
| `scripts/tools.txt` | the tools of the devcontainer and GitHub Actions, and rustup, with checksums |
| `Cargo.lock` | the crates: Dependabot updates them |
| `.github/workflows`, `.github/actions` | the actions, by commit: Dependabot updates them |
| `.devcontainer/compose.yaml` | the Mosquitto of the devcontainer, by digest: Dependabot |

```sh
task versions:check                              # pinned and latest versions
task versions:update                             # update everything
task versions:update -- rust                     # only one: rust, alpine, devcontainer, calm, buildkit, tools
task versions:update -- rust 1.100.1             # a certain version
```

Every Monday the `versions` workflow opens a pull request with the updates. The Alpine and Debian packages follow their pinned
base image. After an update of the CALM CLI, run `task calm:docs` and look at what changed in the pages.

## Release

Merge to `main`: every merge is a release (ADR-31). GitHub Actions builds the binaries and the images, tests them, then tags the
commit and makes a GitHub release with the binaries, `SHA256SUMS` and the Helm chart `dsmr2mqtt-<version>.tgz` (ADR-26). With
`IMAGE_REPOSITORY`, the image gets the same version for amd64, arm64 and arm/v7, and the chart goes to `oci://CHART_REPOSITORY`
and runs that image. When a build or a test fails, there is no tag and no release.

The version is `yyyy.m.index`: the year and month of the release in UTC, and an index that starts at 0 in every month
(ADR-31). It is semver, so Cargo, Helm, OCI tags and tools such as Renovate take it as it is: the month has no leading 0,
because semver does not allow one.

| Merge | Version |
| --- | --- |
| the first in December 2026 | `2026.12.0` |
| the next one | `2026.12.1` |
| the first in January 2027 | `2027.1.0` |
| the first in October 2027 | `2027.10.0` |

The releases before, `202612.0` to `202612.2`, have the old form `yyyymm.index`. Compared as semver they are higher than every
new one (202612 is more than 2026): a tool that picks the highest version picks them. Pin a version, or use `latest`.

`scripts/version.sh next` prints the next one, from the tags that your clone has.

- Every change to `main` is a release, also one with only documentation.
- `main` only takes reviewed pull requests whose checks passed, as one squashed commit: see
  [CONTRIBUTING.md](../CONTRIBUTING.md#rules-of-main). Only GitHub Actions makes the tags of a release, and nobody can move them.
- When a job is added to the build, add it to the `needs` of the job `checks`: `tests/unit.sh` fails until it is there.

The version is compiled in: `dsmr2mqtt --version`, `/status`, `service.version` in OpenTelemetry, and the image label
`org.opencontainers.image.version`. It is the version of the Cargo package: the build of a release sets it in its copy of
`Cargo.toml` and `Cargo.lock`, so the program, the SBOM of the image and `cargo auditable` all name the release. Any build that is not a release
says `dev`, and its package version is the `0.0.0` of `Cargo.toml`. A build of your own with a version:
`VERSION=2026.12.0 task image:build`; `scripts/version.sh check` refuses anything else.
