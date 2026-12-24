---
id: application-flow
title: Application flow
---

# Application flow

What happens inside the program. CALM describes the parts and not the steps inside them, so this page is kept by hand in
`docs/tooling/templates/uml/application-flow.md`. The [flows](../index.md#flows) show how the parts work together.

## The main loop

```mermaid
---
config:
  handDrawnSeed: 1
---
flowchart TB
  a(["start"]) --> b["Settings: command line, environment, config file"]
  b --> c{"Valid?"}
  c -->|no| x(["Stop with a message"])
  c -->|yes| d["Health server, OpenTelemetry, MQTT, open the meter"]
  d --> e["Report a round: live"]
  e --> f{"Config file changed?"}
  f -->|yes, valid| g["Restart the parts that changed"]
  f -->|yes, a mistake| h["Log it, keep the settings"]
  f -->|no| i
  g --> i["Read for at most a second"]
  h --> i
  i --> j{"What came?"}
  j -->|a telegram| k{"Complete, CRC right?"}
  k -->|no| l["Skip it, count it"]
  k -->|yes| m["Read the values; ready"]
  m --> n["Publish what changed"]
  j -->|nothing for 15 s| o["Try the other line mode: 115200 8N1 or 9600 7E1"]
  j -->|end of a file| y(["Stop"])
  l --> e
  n --> e
  o --> e
```

## A health check

```mermaid
---
config:
  handDrawnSeed: 1
---
flowchart TB
  a(["GET"]) --> b{"Started?"}
  b -->|no| n503(["503 starting"])
  b -->|yes| c{"Which?"}
  c -->|/startupz| ok(["200 ok"])
  c -->|/livez| d{"A round within 60 s?"}
  d -->|yes| ok
  d -->|no| n503b(["503 stuck"])
  c -->|/readyz| e{"MQTT connected?"}
  e -->|no| n503c(["503 not connected"])
  e -->|yes| f{"A telegram within telegram_timeout?"}
  f -->|yes| ok
  f -->|no| n503d(["503 no telegram"])
```
