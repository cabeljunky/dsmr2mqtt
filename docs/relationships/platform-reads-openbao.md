---
architecture: ../calm/dsmr2mqtt.architecture.json
url-to-local-file-mapping: ../calm/url-mapping.json
relationship-id: platform-reads-openbao
id: "platform-reads-openbao"
title: "Platform Reads Openbao"
---

# Platform Reads Openbao

## Details
<div class="table-container">
    <table>
        <tbody>
        <tr>
            <th>Unique Id</th>
            <td>platform-reads-openbao</td>
        </tr>
        <tr>
            <th>Description</th>
            <td>The External Secrets Operator reads the password and certificates (Kubernetes auth); the pod of the program does not reach OpenBao.</td>
        </tr>
        <tr>
            <th>Protocol</th>
            <td>HTTPS</td>
        </tr>
        </tbody>
    </table>
</div>

## Related Nodes
<p align="center">
  <img src="_diagrams/platform-reads-openbao-1.svg" alt="Diagram 1" />
</p>

## Controls
_No controls defined._

## Metadata
<p class="empty-message">No metadata defined.</p>
