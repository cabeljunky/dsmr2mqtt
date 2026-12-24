---
architecture: ../calm/dsmr2mqtt.architecture.json
url-to-local-file-mapping: ../calm/url-mapping.json
node-id: health-server
id: "health-server"
title: "Health server"
---

# Health server

## Details
<div class="table-container">
    <table>
        <tbody>
        <tr>
            <th>Unique Id</th>
            <td>health-server</td>
        </tr>
        <tr>
            <th>Name</th>
            <td>Health server</td>
        </tr>
        <tr>
            <th>Description</th>
            <td>HTTP: startup, liveness and readiness checks, a status page and Prometheus metrics.</td>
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
  <img src="_diagrams/health-server-1.svg" alt="Diagram 1" />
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
            <td>src/health.rs, src/metrics.rs</td>
        </tr>
        </tbody>
    </table>
</div>
