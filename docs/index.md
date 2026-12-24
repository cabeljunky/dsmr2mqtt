---
architecture: calm/dsmr2mqtt.architecture.json
url-to-local-file-mapping: calm/url-mapping.json
id: index
title: Welcome to CALM Documentation
sidebar_position: 1
slug: /
---

# Welcome to CALM Documentation

This documentation is generated from the **CALM Architecture-as-Code** model.

## High Level Architecture
<p align="center">
  <img src="_diagrams/index-1.svg" alt="Diagram 1" />
</p>

## Nodes
- [Operator](nodes/operator.md)
- [Developer](nodes/developer.md)
- [Smart meter](nodes/smart-meter.md)
- [dsmr2mqtt](nodes/dsmr2mqtt.md)
- [Settings](nodes/settings.md)
- [Config file](nodes/config-file.md)
- [Meter reader](nodes/meter-reader.md)
- [Telegram parser](nodes/telegram-parser.md)
- [Publisher](nodes/publisher.md)
- [MQTT client](nodes/mqtt-client.md)
- [Health server](nodes/health-server.md)
- [OpenTelemetry exporter](nodes/otel-exporter.md)
- [MQTT broker](nodes/mqtt-broker.md)
- [Home automation](nodes/home-automation.md)
- [Container platform](nodes/container-platform.md)
- [Prometheus](nodes/prometheus.md)
- [OpenTelemetry collector](nodes/otel-collector.md)
- [Container image](nodes/container-image.md)
- [Release binaries](nodes/binaries.md)
- [Helm chart](nodes/helm-chart.md)
- [OpenBao](nodes/openbao.md)
- [Tests](nodes/checks.md)
- [Tasks and scripts](nodes/tasks.md)
- [Devcontainer](nodes/devcontainer.md)
- [GitHub Actions](nodes/github-actions.md)
- [Container registry](nodes/image-registry.md)
- [Sigstore](nodes/sigstore.md)
- [Artifact registry](nodes/artifact-registry.md)

## Relationships
- [Dsmr2mqtt Parts](relationships/dsmr2mqtt-parts.md)
- [Platform Runs](relationships/platform-runs.md)
- [Operator Configures](relationships/operator-configures.md)
- [Operator Deploys](relationships/operator-deploys.md)
- [Operator Installs Chart](relationships/operator-installs-chart.md)
- [Chart Deploys Image](relationships/chart-deploys-image.md)
- [Chart Writes Config](relationships/chart-writes-config.md)
- [Platform Reads Openbao](relationships/platform-reads-openbao.md)
- [Developer Changes](relationships/developer-changes.md)
- [Settings Reads Config](relationships/settings-reads-config.md)
- [Reader Reads Meter](relationships/reader-reads-meter.md)
- [Reader Gives Telegram](relationships/reader-gives-telegram.md)
- [Parser Gives Values](relationships/parser-gives-values.md)
- [Parser Reports Health](relationships/parser-reports-health.md)
- [Publisher Sends](relationships/publisher-sends.md)
- [Mqtt Publishes](relationships/mqtt-publishes.md)
- [Automation Subscribes](relationships/automation-subscribes.md)
- [Settings Restarts Mqtt](relationships/settings-restarts-mqtt.md)
- [Settings Reopens Meter](relationships/settings-reopens-meter.md)
- [Settings Configures Publisher](relationships/settings-configures-publisher.md)
- [Settings Configures Observability](relationships/settings-configures-observability.md)
- [Platform Probes](relationships/platform-probes.md)
- [Prometheus Scrapes](relationships/prometheus-scrapes.md)
- [Exporter Reads Health](relationships/exporter-reads-health.md)
- [Exporter Sends](relationships/exporter-sends.md)
- [Checks Test Image](relationships/checks-test-image.md)
- [Developer Runs Tasks](relationships/developer-runs-tasks.md)
- [Tasks Use Devcontainer](relationships/tasks-use-devcontainer.md)
- [Devcontainer Runs Checks](relationships/devcontainer-runs-checks.md)
- [Tasks Build Image](relationships/tasks-build-image.md)
- [Tasks Build Binaries](relationships/tasks-build-binaries.md)
- [Tasks Set Rulesets](relationships/tasks-set-rulesets.md)
- [Image Build Uses Mirror](relationships/image-build-uses-mirror.md)
- [Actions Run Tasks](relationships/actions-run-tasks.md)
- [Actions Push Image](relationships/actions-push-image.md)
- [Actions Sign With Sigstore](relationships/actions-sign-with-sigstore.md)
- [Actions Push Chart](relationships/actions-push-chart.md)
- [Platform Pulls Image](relationships/platform-pulls-image.md)

## Flows
- [A telegram to MQTT](flows/flow-telegram.md)
- [Home Assistant starts again](flows/flow-ha-online.md)
- [A change of the config file](flows/flow-config-change.md)
- [Health checks](flows/flow-probes.md)
- [Export to OpenTelemetry](flows/flow-telemetry.md)
- [Build and check the image](flows/flow-build.md)
- [A release](flows/flow-release.md)
- [Install with Helm](flows/flow-helm.md)

## Metadata
<div class="table-container">
    <table>
        <thead>
        <tr>
            <th>Key</th>
            <th>Value</th>
        </tr>
        </thead>
        <tbody>
        <tr>
            <th>Version</th>
            <td>1.0.0</td>
        </tr>
        <tr>
            <th>Calm Version</th>
            <td>1.0</td>
        </tr>
        <tr>
            <th>Use Cases</th>
            <td>docs/use-cases.md</td>
        </tr>
        <tr>
            <th>Decisions</th>
            <td>docs/decisions.md</td>
        </tr>
        </tbody>
    </table>
</div>

## ADRs
- [decisions.md](decisions.md)
