---
architecture: ../calm/dsmr2mqtt.architecture.json
url-to-local-file-mapping: ../calm/url-mapping.json
node-id: otel-exporter
id: "otel-exporter"
title: "OpenTelemetry exporter"
---

# OpenTelemetry exporter

## Details
<div class="table-container">
    <table>
        <tbody>
        <tr>
            <th>Unique Id</th>
            <td>otel-exporter</td>
        </tr>
        <tr>
            <th>Name</th>
            <td>OpenTelemetry exporter</td>
        </tr>
        <tr>
            <th>Description</th>
            <td>Sends the metrics, and optionally the log, to a collector over OTLP/HTTP.</td>
        </tr>
        <tr>
            <th>Node Type</th>
            <td>component</td>
        </tr>
        </tbody>
    </table>
</div>

## Interfaces
<p class="empty-message">No interfaces defined.</p>

## Related Nodes
<p align="center">
  <img src="_diagrams/otel-exporter-1.svg" alt="Diagram 1" />
</p>

## Controls
_No controls defined._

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
            <th>Source</th>
            <td>src/otel.rs, src/logging.rs</td>
        </tr>
        </tbody>
    </table>
</div>
