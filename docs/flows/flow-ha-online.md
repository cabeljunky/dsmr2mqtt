---
architecture: ../calm/dsmr2mqtt.architecture.json
url-to-local-file-mapping: ../calm/url-mapping.json
flow-id: flow-ha-online
id: "flow-ha-online"
title: "Home Assistant starts again"
---

# Home Assistant starts again

## Details
<div class="table-container">
    <table>
        <tbody>
        <tr>
            <th>Unique Id</th>
            <td>flow-ha-online</td>
        </tr>
        <tr>
            <th>Name</th>
            <td>Home Assistant starts again</td>
        </tr>
        <tr>
            <th>Description</th>
            <td>Everything is sent again, so it knows every value at once.</td>
        </tr>
        </tbody>
    </table>
</div>

## Sequence Diagram
<p align="center">
  <img src="_diagrams/flow-ha-online-1.svg" alt="Diagram 1" />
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
            <td>UC-2</td>
        </tr>
        <tr>
            <th>Decisions</th>
            <td>ADR-3</td>
        </tr>
        </tbody>
    </table>
</div>
