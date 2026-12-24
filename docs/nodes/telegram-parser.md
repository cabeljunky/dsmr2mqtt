---
architecture: ../calm/dsmr2mqtt.architecture.json
url-to-local-file-mapping: ../calm/url-mapping.json
node-id: telegram-parser
id: "telegram-parser"
title: "Telegram parser"
---

# Telegram parser

## Details
<div class="table-container">
    <table>
        <tbody>
        <tr>
            <th>Unique Id</th>
            <td>telegram-parser</td>
        </tr>
        <tr>
            <th>Name</th>
            <td>Telegram parser</td>
        </tr>
        <tr>
            <th>Description</th>
            <td>Checks the CRC and reads the values of a telegram.</td>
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
  <img src="_diagrams/telegram-parser-1.svg" alt="Diagram 1" />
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
            <td>src/telegram.rs, src/parser.rs, src/crc.rs</td>
        </tr>
        </tbody>
    </table>
</div>
