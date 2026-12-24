# Kubernetes

dsmr2mqtt runs on Kubernetes with the Helm chart in [`charts/dsmr2mqtt`](../charts/dsmr2mqtt) (ADR-17). Without Helm,
[`examples/kubernetes/dsmr2mqtt.yaml`](../examples/kubernetes/dsmr2mqtt.yaml) is the same as plain manifests.

## Install

Every release publishes the chart next to the image ([GitHub Actions](ci.md)):

```sh
kubectl label node <node with the P1 cable> dsmr2mqtt/p1=true
kubectl create namespace dsmr
kubectl -n dsmr create secret generic mqtt --from-literal=mqtt_password=<password>

helm install dsmr2mqtt oci://ghcr.io/<owner>/charts/dsmr2mqtt --version 2026.12.0 -n dsmr \
  --set mqtt.host=mosquitto.mqtt.svc --set mqtt.username=dsmr --set mqtt.existingSecret=mqtt \
  --set-string 'nodeSelector.dsmr2mqtt/p1=true' --set serial.privileged=true
helm test dsmr2mqtt -n dsmr
```

From a checkout: `helm install dsmr2mqtt charts/dsmr2mqtt …`; it then runs `image.repository:latest`.

## Versions

The chart of release `2026.12.0` has the version and `appVersion` `2026.12.0` (ADR-31): it runs the image of the same release, unless `image.tag` or `image.digest` says otherwise. The chart in the repository has
version `0.0.0` and runs `latest`. The charts of the releases before, `202612.0.0` to `202612.2.0`, are higher in semver than
every new one: give `--version`.

## Values

[`values.yaml`](../charts/dsmr2mqtt/values.yaml) has them all, with comments; `values.schema.json` refuses unknown names and
wrong types before anything is installed. The main ones:

| Value | Default | What |
| --- | --- | --- |
| `serial.device` | `/dev/ttyUSB0` | the P1 port on the node, and in the container |
| `serial.privileged` | `false` | let the container open the device without a device plugin |
| `serial.deviceResource` | `{}` | a device plugin's resource instead, e.g. `{squat.ai/serial: 1}` |
| `nodeSelector` | `{}` | the node with the P1 cable |
| `mqtt.host`, `mqtt.port` | `mosquitto`, `1883` | the broker |
| `mqtt.username`, `mqtt.existingSecret`, `mqtt.existingSecretKey` | | the log-in; the password from a Secret of your own |
| `mqtt.password` | | or a password, which the chart puts in a Secret |
| `mqtt.tls.enabled`, `mqtt.tls.secret`, `mqtt.tls.clientCertificate` | | TLS; the Secret has `ca.crt`, and `tls.crt` and `tls.key` for a client certificate (as cert-manager makes it) |
| `output.format`, `output.timezone` | `dsmr-reader` | the [topics](topics.md) |
| `logging.*`, `health.*`, `opentelemetry.*` | | as in the [config file](configuration.md) |
| `image.repository`, `image.tag`, `image.digest` | the release | another registry, or a pinned image |
| `serviceMonitor.enabled` | `false` | a ServiceMonitor for the Prometheus Operator |
| `openbao.*` | off | the password and certificates from OpenBao or Vault: [below](#openbao) |
| `networkPolicy.*` | on | what may reach the pod, and what it may reach: [below](#network-policy) |
| `extraEnv`, `extraEnvFrom` | | e.g. `OTEL_EXPORTER_OTLP_HEADERS` from a Secret |

The chart writes the [config file](configuration.md) into a ConfigMap, mounted as a directory. A `helm upgrade` that changes
a setting reaches the program within about a minute, and it applies it without a restart (ADR-4); the pod stays.

## What the chart does

- One replica, `strategy: Recreate`: two readers cannot share a serial port, and the old pod lets go of it first.
- The three probes: `/startupz`, `/livez`, `/readyz` ([operations](operations.md#health-checks)). Ready needs MQTT and a
  telegram within `health.telegramTimeout`; a broker that is away makes it not ready, not restarted.
- User 65532 (`nonroot`, as in the Docker Hardened Images), group 20 (`dialout`), no privilege escalation, a read-only root file system, no capabilities, no token of the
  service account.
- A Service for `/metrics`, with `prometheus.io/*` annotations; it also lists the pod when it is not ready.
- `helm test` runs `dsmr2mqtt probe live` against the Service.

## OpenBao

The MQTT password and the TLS certificates can come from [OpenBao](https://openbao.org) (or Vault, which has the same API),
through the [External Secrets Operator](https://external-secrets.io) (ESO): it reads them from a KV engine and keeps them in
Secrets, which the pod mounts as it mounts its own (ADR-19). ESO has to be in the cluster; the pod itself never talks to
OpenBao.

In OpenBao, once (Kubernetes auth; `dsmr` is the namespace, `dsmr2mqtt` the release):

```sh
bao auth enable kubernetes
bao write auth/kubernetes/config kubernetes_host=https://kubernetes.default.svc
bao policy write dsmr2mqtt - <<'HCL'
path "secret/data/dsmr2mqtt/*" { capabilities = ["read"] }
HCL
bao write auth/kubernetes/role/dsmr2mqtt policies=dsmr2mqtt ttl=10m \
  bound_service_account_names=dsmr2mqtt-openbao bound_service_account_namespaces=dsmr
bao kv put secret/dsmr2mqtt/mqtt password=<password>
bao kv put secret/dsmr2mqtt/tls ca.crt=@ca.crt tls.crt=@client.crt tls.key=@client.key   # only for TLS
```

Then:

```sh
helm install dsmr2mqtt <chart> -n dsmr --set mqtt.username=dsmr \
  --set openbao.enabled=true --set openbao.store.server=https://openbao.openbao.svc:8200 \
  --set openbao.store.caProvider.type=Secret --set openbao.store.caProvider.name=openbao-ca \
  --set openbao.store.caProvider.key=ca.crt
# with TLS: --set mqtt.tls.enabled=true --set mqtt.tls.clientCertificate=true --set openbao.tls.key=dsmr2mqtt/tls
```

| Value | Default | What |
| --- | --- | --- |
| `openbao.secretStoreRef.name`, `.kind` | | a SecretStore or ClusterSecretStore of your own; empty: the chart makes a SecretStore, with a ServiceAccount `<release>-openbao` for the Kubernetes auth |
| `openbao.store.server`, `.path`, `.version`, `.namespace` | `https://openbao.openbao.svc:8200`, `secret`, `v2` | OpenBao, and its KV engine |
| `openbao.store.auth.mountPath`, `.role` | `kubernetes`, `dsmr2mqtt` | the Kubernetes auth |
| `openbao.store.caProvider` | | the CA of OpenBao's HTTPS, from a Secret or ConfigMap |
| `openbao.mqttPassword.key`, `.property` | `dsmr2mqtt/mqtt`, `password` | the password; empty key: not from OpenBao |
| `openbao.tls.key`, `.caProperty`, `.certProperty`, `.keyProperty` | empty, `ca.crt`, `tls.crt`, `tls.key` | the certificates, with `mqtt.tls.enabled` |
| `openbao.refreshInterval` | `1h` | how often ESO reads them again |
| `openbao.reloader` | `false` | restart the pod when they change, with [Stakater Reloader](https://github.com/stakater/Reloader) |

The program reads the password and the certificates when it starts. A change in OpenBao reaches the Secret within
`refreshInterval`, and the program after a restart: `openbao.reloader`, or `kubectl rollout restart`.

Certificates that OpenBao's PKI engine issues (not stored in KV): a cert-manager `Issuer` of type `vault` makes a Secret with
`ca.crt`, `tls.crt` and `tls.key`; give its name in `mqtt.tls.secret`.

## Network policy

On by default (ADR-20): a NetworkPolicy that lets in only the health port (the probes, `/metrics`, `/status`), and lets out
only:

- DNS, to `kube-dns` in `kube-system` (`networkPolicy.dns`);
- the broker, on `mqtt.port`; anywhere, or only to `networkPolicy.mqttTo`;
- the OpenTelemetry collector, on the port of `opentelemetry.endpoint`; anywhere, or only to `networkPolicy.otelTo`;
- `networkPolicy.extraEgress`.

Not the Kubernetes API, not OpenBao (ESO reads it), not the internet. `networkPolicy.ingressFrom` narrows who may read the
metrics, e.g. only the namespace of Prometheus. The kubelet's probes are not held by it on the usual CNIs. It needs a CNI that
enforces NetworkPolicies (Calico, Cilium, kindnet, ...); others ignore it. `networkPolicy.enabled=false` leaves it out.

## Upgrades

`helm upgrade --reuse-values` keeps the values of the installed release, and does not take the defaults of values that are new
in the chart. The chart falls back to the defaults for `networkPolicy` and `openbao`; for the rest, use
`helm upgrade --reset-then-reuse-values`.

## The serial device

The device is a `hostPath` of type `CharDevice`. That is not enough on most container runtimes: a container may only open the
devices it was given, and a USB serial port is not one of them. Either:

- a device plugin, such as [generic-device-plugin](https://github.com/squat/generic-device-plugin), and
  `serial.deviceResource`: the plugin gives the device, the chart mounts no `hostPath`; or
- `serial.privileged: true`, which gives the container every device of the node.

If the device belongs to another group than 20 on the node (`ls -ln /dev/ttyUSB0`), add it to `serial.supplementalGroups`.

## Tests

- `tests/chart.sh` (in `task test`): what the chart makes from each kind of values, what it refuses, and that the program
  accepts every config file it writes (`tests/chart_config.rs`).
- `task validate -- kubernetes`: `helm lint --strict` with each file in `charts/dsmr2mqtt/ci`, and kubeconform on what that
  makes.
- By hand, on a kind cluster: with Mosquitto in the cluster and a pseudo-terminal on the node that sends a recorded DSMR 5
  telegram every second, the pod became ready, the values came on MQTT, `helm test` passed, and a `helm upgrade` of the log
  settings was applied without a restart.
- By hand, on kind with OpenBao 2.7.4 (dev mode) and ESO 3.0.0: the chart's SecretStore logged in with Kubernetes auth; the
  password from OpenBao reached the program, and a broker that requires it accepted it (and refused a wrong one); a change in
  OpenBao reached the Secret in 11 s; with the CA and client certificate from OpenBao, the program connected to a broker that
  requires client certificates.
- By hand, the NetworkPolicy on kind (kindnet): the pod stayed ready, reached the broker's TLS port, not its other port and not
  OpenBao; `/status` answered another pod; `helm test` passed; and an upgrade with `--reuse-values` of a release without
  `networkPolicy` worked.

Not tested: a real USB serial port on a node (a pseudo-terminal is a device that runtimes allow by themselves), a device
plugin, the ServiceMonitor with a Prometheus Operator, the chart from the registry of a release, OpenBao over HTTPS with
`caProvider`, Stakater Reloader, cert-manager with OpenBao's PKI, and the NetworkPolicy with Calico or Cilium.
