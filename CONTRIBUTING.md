# Contributing

## A change

1. Make a branch (see [names](#names)).
2. Find where the change belongs in the [use cases](docs/use-cases.md) and [decisions](docs/decisions.md). New behaviour gets a
   use case with tests; a different choice gets a new decision.
3. Make the change. [AGENTS.md](AGENTS.md) has the rules, for people as well.
4. A part, connection or flow changed? Change the [architecture model](docs/architecture.md#changing-the-architecture) too.
5. Run the checks; they need only Docker:

   ```sh
   task validate && task test
   task build -- all && task test:binaries                  # when the code or the Containerfile changes
   task image:build && task test:container                  # when the image or the start changes
   ```

6. Open a pull request with a title as below. Say what it changes, and what you did not test: on a Raspberry Pi, with a meter?

## Names

| What | Form | Example |
| --- | --- | --- |
| branch | `<type>/<what>`, lower case, words joined by `-` | `feat/otel-traces` |
| pull request title | [Conventional Commits](https://www.conventionalcommits.org): `<type>(<scope>): <what>`, at most 72 characters, no full stop; `!` after the type when it breaks something | `fix(parser): read Kamstrup gas readings` |

Types: `feat`, `fix`, `docs`, `test`, `ci`, `build`, `refactor`, `perf`, `chore`, `revert`. The scope is optional: a part, such
as `parser`, `mqtt`, `health`, `image`. `tests/names.sh <branch> <title>` checks both; GitHub runs it on every pull request.

## Rules of main

`main` is protected by `.github/rulesets/protect-main.json` (ADR-24), the same as in somfy2mqtt:

- only through a pull request, never a direct push, force push or deletion
- one approving review by someone else than who pushed last; a new push asks for a new review, and every comment has to be resolved
- the checks `validate`, `checks` (the binaries, the images and their tests) and `names` pass, on a branch that is up to date with `main`
- signed commits, and a linear history
- squash merge only: the title of the pull request becomes the one commit on `main`, and a release ([versions.md](docs/versions.md#release))

Repository admins may merge their own pull request without a review. On GitHub that also skips the checks, so wait until they pass.

`.github/rulesets/protect-release-tags.json` lets only GitHub Actions make a tag `yyyy.m.index`. Nobody can change or move one, an
old one `yyyymm.index`, or an old tag `v*`. Admins can delete a wrong one. Put both on GitHub with `task github:rulesets` (your `gh` login, as an admin), again after a change of a file.

## Releases

Every merge to `main` is a release, with the version `yyyy.m.index` ([versions](docs/versions.md#release), ADR-31). The title of
the pull request is what the release notes show, so make it say what changed for a user; mark a change that breaks something
with `!`.

## Licence

Contributions are under the [Apache License 2.0](LICENSE), as the rest of the repository.
