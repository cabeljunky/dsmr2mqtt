---
architecture: ../calm/dsmr2mqtt.architecture.json
url-to-local-file-mapping: ../calm/url-mapping.json
node-id: meter-reader
id: "meter-reader"
title: "Meter reader"
---

# Meter reader

## Details
<div class="table-container">
    <table>
        <tbody>
        <tr>
            <th>Unique Id</th>
            <td>meter-reader</td>
        </tr>
        <tr>
            <th>Name</th>
            <td>Meter reader</td>
        </tr>
        <tr>
            <th>Description</th>
            <td>Opens the serial port (115200 baud 8N1, or 9600 baud 7E1 for DSMR 2.2 and 3.0) or a file, and cuts the stream into telegrams.</td>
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
  <img src="_diagrams/meter-reader-1.svg" alt="Diagram 1" />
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
            <td>src/source.rs, src/reader.rs</td>
        </tr>
        </tbody>
    </table>
</div>
