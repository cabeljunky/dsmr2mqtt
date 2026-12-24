# GitHub Actions

Four workflows in [.github/workflows](../.github/workflows), as in somfy2mqtt (ADR-24). They run the same scripts as a computer
does, with the tools of `scripts/tools.txt` (`.github/actions/tools`).

| Workflow | When | What |
| --- | --- | --- |
| `validate` | every pull request | `scripts/validate.sh`, `tests/unit.sh`, `tests/chart.sh`, `cargo test` and the CALM CLI |
| `names` | every pull request | the name of the branch and the title: [CONTRIBUTING.md](../CONTRIBUTING.md#names) |
| `build` | every pull request, and every merge to `main` | the binaries, each started on a QEMU model of the CPU of its Raspberry Pi 2, 3, 4 or 5; the image for amd64, arm64 and arm/v7 and its test, when the code changes; `checks` waits for all jobs. A merge also makes a release ([versions.md](versions.md#release)) |
| `versions` | every Monday | a pull request with new versions |

A merge to `main` publishes, after all builds and tests:

| What | Where |
| --- | --- |
| the binaries and `SHA256SUMS` | the GitHub release `<version>` |
| the Helm chart `dsmr2mqtt-<version>.0.tgz` | the GitHub release, and `oci://<CHART_REPOSITORY>/dsmr2mqtt` |
| the image, one multi-arch image of three platforms, with SBOM, provenance and a signed VEX ([building](building.md#sbom-and-vex)) | `<IMAGE_REPOSITORY>:<version>` and `:latest`; without `IMAGE_REPOSITORY` in `ENV_FILE`, `ghcr.io/<owner>/<repo>` |

| Platform | Built on |
| --- | --- |
| `linux/amd64` | an amd64 runner |
| `linux/arm64` | an arm64 runner (`ubuntu-24.04-arm`): no emulation, the test starts the real image |
| `linux/arm/v7` | an amd64 runner, cross-compiled; its test under QEMU |

The binaries the same way (ADR-28): `binaries-build` makes the arm64 ones on an arm64 runner and the amd64 and armv7 ones on
an amd64 runner; `binaries` puts them together, starts each on a QEMU model of its Pi, and makes `SHA256SUMS`.

Each platform is built once (`scripts/image.sh stage`), tested, and that image is pushed as it is, by digest only, without
a tag, with its SBOM and provenance: no second build. The job `release` makes the multi-arch
image of the three, and signs it with cosign without a key (`id-token: write`; Sigstore's public log). Runs on `main` wait for
each other, so two releases never get the same version.

## Set up once

1. Optional **variables**:

   | Variable | Value |
   | --- | --- |
   | `ENV_FILE` | the contents of a `.env`: your mirrors, `IMAGE_REPOSITORY` (such as `ghcr.io/<owner>/dsmr2mqtt`) and `CHART_REPOSITORY`. Not for secrets |

2. **Secrets**:

   | Secret | Value |
   | --- | --- |
   | `DHI_USERNAME`, `DHI_TOKEN` | a login for `dhi.io`, for the base of the devcontainer; not needed with a mirror in `REGISTRY_DHI_IO` |
   | `REGISTRY_USERNAME`, `REGISTRY_PASSWORD` | only for another registry than ghcr.io (which uses the token of the workflow) |
   | `MIRROR_USERNAME`, `MIRROR_PASSWORD` | a login for the mirror of `REGISTRY_DOCKER_IO`, if it needs one |
   | `CARGO_REGISTRY_MIRROR_TOKEN` | the token of `CARGO_REGISTRY_MIRROR`, if it needs one |
   | `VERSIONS_TOKEN` | optional: a token for the versions pull request, so that `validate` runs on it |

3. For the `versions` workflow: allow GitHub Actions to create pull requests (*Settings > Actions > General*).
4. Put the rulesets of `.github/rulesets` on GitHub: `gh auth login` as an admin of the repository, then
   `task github:rulesets` (or `-- <owner>/<repo>`). It makes `protect-main` and `protect-release-tags`, or updates them by name;
   run it again after a change of a file ([CONTRIBUTING.md](../CONTRIBUTING.md#rules-of-main)). `scripts/rulesets.sh list`
   shows what is on GitHub.
5. After the first publish to ghcr.io: *Packages > dsmr2mqtt > Package settings*, make it public if others should pull it.

The arm64 runner is free for public repositories; in a private one it uses your Actions minutes.
