---
architecture: ../calm/dsmr2mqtt.architecture.json
url-to-local-file-mapping: ../calm/url-mapping.json
node-id: binaries
id: "binaries"
title: "Release binaries"
---

# Release binaries

## Details
<div class="table-container">
    <table>
        <tbody>
        <tr>
            <th>Unique Id</th>
            <td>binaries</td>
        </tr>
        <tr>
            <th>Name</th>
            <td>Release binaries</td>
        </tr>
        <tr>
            <th>Description</th>
            <td>Static binaries for every machine of amd64, arm64 and arm/v7, and for the CPU of each Raspberry Pi 2, 3, 4 and 5; in each GitHub release with SHA256SUMS.</td>
        </tr>
        <tr>
            <th>Node Type</th>
            <td>data-asset</td>
        </tr>
        </tbody>
    </table>
</div>

## Interfaces
<p class="empty-message">No interfaces defined.</p>

## Related Nodes
<p align="center">
  <img src="_diagrams/binaries-1.svg" alt="Diagram 1" />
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
            <td>scripts/build.sh, the stage binary of the Containerfile</td>
        </tr>
        </tbody>
    </table>
</div>
