---
architecture: ../calm/dsmr2mqtt.architecture.json
url-to-local-file-mapping: ../calm/url-mapping.json
flow-id: flow-build
id: "flow-build"
title: "Build and check the image"
---

# Build and check the image

## Details
<div class="table-container">
    <table>
        <tbody>
        <tr>
            <th>Unique Id</th>
            <td>flow-build</td>
        </tr>
        <tr>
            <th>Name</th>
            <td>Build and check the image</td>
        </tr>
        <tr>
            <th>Description</th>
            <td>From a change to an image that is ready to run, with only Docker on the computer.</td>
        </tr>
        </tbody>
    </table>
</div>

## Sequence Diagram
<p align="center">
  <img src="_diagrams/flow-build-1.svg" alt="Diagram 1" />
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
            <th>Use Cases</th>
            <td>UC-1, UC-8, UC-10, UC-11</td>
        </tr>
        <tr>
            <th>Decisions</th>
            <td>ADR-1, ADR-9, ADR-21, ADR-23, ADR-27</td>
        </tr>
        </tbody>
    </table>
</div>
