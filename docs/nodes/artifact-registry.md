---
architecture: ../calm/dsmr2mqtt.architecture.json
url-to-local-file-mapping: ../calm/url-mapping.json
node-id: artifact-registry
id: "artifact-registry"
title: "Artifact registry"
---

# Artifact registry

## Details
<div class="table-container">
    <table>
        <tbody>
        <tr>
            <th>Unique Id</th>
            <td>artifact-registry</td>
        </tr>
        <tr>
            <th>Name</th>
            <td>Artifact registry</td>
        </tr>
        <tr>
            <th>Description</th>
            <td>Optional: a company mirror of Docker Hub, dhi.io, the Alpine and Debian packages, crates.io and the tools, used instead of them by the builds.</td>
        </tr>
        <tr>
            <th>Node Type</th>
            <td>service</td>
        </tr>
        </tbody>
    </table>
</div>

## Interfaces
<p class="empty-message">No interfaces defined.</p>

## Related Nodes
<p align="center">
  <img src="_diagrams/artifact-registry-1.svg" alt="Diagram 1" />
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
            <td>REGISTRY_*, ALPINE_MIRROR, DEBIAN_MIRROR, CARGO_REGISTRY_MIRROR (docs/building.md#artifact-registry)</td>
        </tr>
        </tbody>
    </table>
</div>
