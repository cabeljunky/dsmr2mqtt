---
architecture: ../calm/dsmr2mqtt.architecture.json
url-to-local-file-mapping: ../calm/url-mapping.json
node-id: openbao
id: "openbao"
title: "OpenBao"
---

# OpenBao

## Details
<div class="table-container">
    <table>
        <tbody>
        <tr>
            <th>Unique Id</th>
            <td>openbao</td>
        </tr>
        <tr>
            <th>Name</th>
            <td>OpenBao</td>
        </tr>
        <tr>
            <th>Description</th>
            <td>Optional: OpenBao or Vault, with the MQTT password and certificates; the External Secrets Operator reads them into Secrets.</td>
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
  <img src="_diagrams/openbao-1.svg" alt="Diagram 1" />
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
            <td>charts/dsmr2mqtt/templates/openbao.yaml</td>
        </tr>
        </tbody>
    </table>
</div>
