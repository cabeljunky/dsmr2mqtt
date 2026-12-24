---
architecture: ../calm/dsmr2mqtt.architecture.json
url-to-local-file-mapping: ../calm/url-mapping.json
flow-id: flow-config-change
id: "flow-config-change"
title: "A change of the config file"
---

# A change of the config file

## Details
<div class="table-container">
    <table>
        <tbody>
        <tr>
            <th>Unique Id</th>
            <td>flow-config-change</td>
        </tr>
        <tr>
            <th>Name</th>
            <td>A change of the config file</td>
        </tr>
        <tr>
            <th>Description</th>
            <td>Only the parts whose settings changed start again; a file with a mistake changes nothing.</td>
        </tr>
        </tbody>
    </table>
</div>

## Sequence Diagram
<p align="center">
  <img src="_diagrams/flow-config-change-1.svg" alt="Diagram 1" />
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
            <td>UC-4</td>
        </tr>
        <tr>
            <th>Decisions</th>
            <td>ADR-4</td>
        </tr>
        </tbody>
    </table>
</div>
