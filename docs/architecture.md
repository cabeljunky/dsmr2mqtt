# Architecture

The parts of dsmr2mqtt, what is around it, and how they work together. Everything on this page and the pages it links to is
made from one [FINOS CALM](https://calm.finos.org) 1.0 model: [dsmr2mqtt.architecture.json](calm/dsmr2mqtt.architecture.json)
(ADR-11).

[index.md](index.md) has a page for every node, relationship and flow. What it has to do is in the [use cases](use-cases.md),
and why it is built like this in the [decisions](decisions.md).

![Architecture](_diagrams/index-1.svg)

## Flows

| Flow | What happens | Use cases | Decisions |
| --- | --- | --- | --- |
| [A telegram to MQTT](flows/flow-telegram.md) | What happens to every telegram. | UC-1, UC-2, UC-3 | ADR-2, ADR-3, ADR-18 |
| [Home Assistant starts again](flows/flow-ha-online.md) | Everything is sent again, so it knows every value at once. | UC-2 | ADR-3 |
| [A change of the config file](flows/flow-config-change.md) | Only the parts whose settings changed start again. | UC-4 | ADR-4 |
| [Health checks](flows/flow-probes.md) | How a container platform knows that it works. | UC-6 | ADR-7 |
| [Export to OpenTelemetry](flows/flow-telemetry.md) | Metrics and the log to a collector. | UC-7 | ADR-8 |
| [Build and check the image](flows/flow-build.md) | From a change to an image, with only Docker on the computer. | UC-1, UC-8, UC-10 | ADR-1, ADR-5, ADR-9, ADR-12 |
| [A release](flows/flow-release.md) | A pull request is checked; every merge to main is a release. | UC-10, UC-11, UC-12, UC-13 | ADR-13, ADR-14, ADR-15, ADR-16, ADR-17 |
| [Install with Helm](flows/flow-helm.md) | An operator installs or changes dsmr2mqtt with the Helm chart. | UC-13 | ADR-4, ADR-17, ADR-19, ADR-20 |

### A telegram to MQTT

![A telegram to MQTT](flows/_diagrams/flow-telegram-1.svg)

### Home Assistant starts again

![Home Assistant starts again](flows/_diagrams/flow-ha-online-1.svg)

### A change of the config file

![A change of the config file](flows/_diagrams/flow-config-change-1.svg)

### Health checks

![Health checks](flows/_diagrams/flow-probes-1.svg)

### Export to OpenTelemetry

![Export to OpenTelemetry](flows/_diagrams/flow-telemetry-1.svg)

### Build and check the image

![Build and check the image](flows/_diagrams/flow-build-1.svg)

### A release

![A release](flows/_diagrams/flow-release-1.svg)

### Install with Helm

![Install with Helm](flows/_diagrams/flow-helm-1.svg)

## Inside the program

The steps of the main loop and of a health check, with the choices in them. CALM models parts, not steps, so these are
Mermaid diagrams kept in [templates/uml](tooling/templates/uml): see [the page](uml/application-flow.md).

### The main loop

![The main loop](uml/_diagrams/application-flow-1.svg)

### A health check

![A health check](uml/_diagrams/application-flow-2.svg)

## Controls

The rules that keep the values right and the program safe. Their settings are in the model; [calm/controls](calm/controls)
has the schema each one has to follow.

| Control | What it does | Decision |
| --- | --- | --- |
| `crc-checked` | A telegram that is incomplete or has a wrong CRC is not published. | ADR-2 |
| `same-as-dsmr-reader` | Recorded telegrams of real meters give the values that dsmr-reader reads from them. | ADR-9 |
| `secure-mqtt` | TLS with the system's or your own CA, client certificates, and the password from a file; a password is never logged. | ADR-6 |
| `unprivileged-image` | The image runs as an unprivileged user, has one static binary and no build tools. | ADR-5 |
| `health-checks` | The platform can see that it started, is not stuck, and does its job. | ADR-7 |

## Changing the architecture

The generated pages are never edited by hand. Change the sources and make them again:

```sh
task calm:validate      # the model against the CALM schemas, and against the use cases, decisions and this page
task calm:docs          # validate, then make every page and diagram
task hooks              # once: do calm:docs by itself when a commit changes the model
```

Both need Docker and Python 3; the first run builds an image with the CALM CLI and a browser for the diagrams.
`task validate -- docs` runs only the Python check, without Docker, and fails when the pages are older than the model.

| In `docs/` | | |
| --- | --- | --- |
| [calm/](calm) | the model, the URL mapping, a schema per control, `pages.sha256` | source |
| [tooling/templates/uml/](tooling/templates/uml) | the steps inside the program, in Mermaid | source |
| `architecture.md`, `use-cases.md`, `decisions.md` | this page, the requirements, the reasons | source |
| [tooling/](tooling) | `calm.sh` (validate, generate), `calm.py` (check, place), `calm.Containerfile` | source |
| [index.md](index.md), `nodes/`, `relationships/`, `flows/`, `uml/`, `_diagrams/` | a page and a diagram for everything in the model | generated |
