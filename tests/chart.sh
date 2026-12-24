#!/usr/bin/env bash
# Tests of the Helm chart (charts/dsmr2mqtt): what it makes from its values, and that the program accepts the config file
# it writes. Runs in the devcontainer (helm, yq, cargo); task test runs it.
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source=../scripts/lib.sh
. scripts/lib.sh
require helm yq cargo

chart=charts/dsmr2mqtt
work=target/chart-test
rm -rf "${work}" && mkdir -p "${work}"
failures=0
expect() { # expect <description> <wanted> <got>
  if [ "$2" = "$3" ]; then echo "ok      $1"; else echo "failed  $1: wanted '$2', got '$3'" >&2; failures=$((failures + 1)); fi
}
# render <name> [helm argument...]: the manifests in ${work}/<name>.yaml, the config file in ${work}/configs/<name>.toml
render() {
  local name=$1
  shift
  helm template t "${chart}" "$@" >"${work}/${name}.yaml"
  mkdir -p "${work}/configs"
  yq eval-all --no-doc '[.] | map(select(.kind == "ConfigMap")) | .[0] | .data["config.toml"]' "${work}/${name}.yaml" \
    >"${work}/configs/${name}.toml"
}
# get <name> <kind> <yq expression>: of the first resource of that kind
get() { yq eval-all --no-doc "[.] | map(select(.kind == \"$2\")) | .[0] | $3" "${work}/$1.yaml"; }
# count <name> <kind>
count() { yq eval-all --no-doc "[.] | map(select(.kind == \"$2\")) | length" "${work}/$1.yaml"; }

render defaults
render full -f "${chart}/ci/full-values.yaml"
render plugin -f "${chart}/ci/device-plugin-values.yaml"
render tls-ca --set mqtt.tls.enabled=true --set mqtt.tls.secret=ca-only
render tls-system --set mqtt.tls.enabled=true
render openbao -f "${chart}/ci/openbao-values.yaml"
render otel-https --set opentelemetry.endpoint=https://otel.example.com
render no-netpol --set networkPolicy.enabled=false
render openbao-store --set mqtt.username=dsmr --set openbao.enabled=true --set openbao.secretStoreRef.name=openbao

# --- the pod ----------------------------------------------------------------------------------------
expect "one pod, the old one gone first" "1 Recreate" "$(get defaults Deployment '.spec.replicas + " " + .spec.strategy.type')"
expect "image of the chart's release" "ghcr.io/cabeljunky/dsmr2mqtt:latest" "$(get defaults Deployment '.spec.template.spec.containers[0].image')"
expect "image pinned by digest" \
  "registry.example.com/home/dsmr2mqtt:2026.12.0@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef" \
  "$(get full Deployment '.spec.template.spec.containers[0].image')"
expect "probes on the health port" "/startupz /livez /readyz" \
  "$(get defaults Deployment '.spec.template.spec.containers[0] | [.startupProbe, .livenessProbe, .readinessProbe] | map(.httpGet.path) | join(" ")')"
expect "not root, nothing writable" "true true false" \
  "$(get defaults Deployment '.spec.template.spec | [.securityContext.runAsNonRoot, .containers[0].securityContext.readOnlyRootFilesystem, .containers[0].securityContext.allowPrivilegeEscalation] | join(" ")')"
expect "the device from the node" "/dev/ttyUSB0 CharDevice" \
  "$(get defaults Deployment '.spec.template.spec.volumes[] | select(.name == "p1") | .hostPath.path + " " + .hostPath.type')"
expect "privileged only when asked" "null true" \
  "$(get defaults Deployment '.spec.template.spec.containers[0].securityContext.privileged') $(get full Deployment '.spec.template.spec.containers[0].securityContext.privileged')"
expect "a device plugin instead of the hostPath" "1 0" \
  "$(get plugin Deployment '.spec.template.spec.containers[0].resources.limits["squat.ai/serial"]') $(get plugin Deployment '[.spec.template.spec.volumes[] | select(.name == "p1")] | length')"
expect "no Secret without a password" "0" "$(count defaults Secret)"
expect "a Secret of the chart for a password" "mqtt_password" "$(get plugin Secret '.data | keys | .[0]')"
expect "an own Secret, under its own key" "mqtt password mqtt_password" \
  "$(get full Deployment '.spec.template.spec.volumes[] | select(.name == "password") | .secret.secretName + " " + .secret.items[0].key + " " + .secret.items[0].path')"
expect "the config as a directory, so changes arrive" "null" \
  "$(get defaults Deployment '.spec.template.spec.containers[0].volumeMounts[] | select(.name == "config") | .subPath')"
expect "a ServiceMonitor when asked" "0 1" "$(count defaults ServiceMonitor) $(count full ServiceMonitor)"
expect "metrics port for Prometheus follows the health port" "9090" "$(get full Service '.metadata.annotations["prometheus.io/port"]')"

# --- OpenBao, through the External Secrets Operator -------------------------------------------------
expect "OpenBao: an ExternalSecret each for password and certificates" "2" "$(count openbao ExternalSecret)"
expect "OpenBao: the pod mounts what ESO makes" "t-dsmr2mqtt-openbao-mqtt t-dsmr2mqtt-openbao-tls" \
  "$(get openbao Deployment '[.spec.template.spec.volumes[] | select(.name == "password" or .name == "tls") | .secret.secretName] | join(" ")')"
expect "OpenBao: the password under the key the program reads" "mqtt_password mqtt_password" \
  "$(get openbao ExternalSecret '.spec.data[0].secretKey') $(get openbao Deployment '.spec.template.spec.volumes[] | select(.name == "password") | .secret.items[0].path')"
expect "OpenBao: CA, certificate and key with a client certificate" "ca.crt tls.crt tls.key" \
  "$(yq eval-all --no-doc '[.] | map(select(.kind == "ExternalSecret" and .metadata.name == "t-dsmr2mqtt-openbao-tls")) | .[0].spec.data | map(.secretKey) | join(" ")' "${work}/openbao.yaml")"
expect "OpenBao: a SecretStore of the chart, with Kubernetes auth and its own ServiceAccount" "t-dsmr2mqtt-openbao dsmr2mqtt t-dsmr2mqtt-openbao" \
  "$(get openbao SecretStore '.metadata.name + " " + .spec.provider.vault.auth.kubernetes.role + " " + .spec.provider.vault.auth.kubernetes.serviceAccountRef.name')"
expect "OpenBao: the ServiceAccount has no token in a pod" "false" "$(get openbao ServiceAccount '.automountServiceAccountToken')"
expect "OpenBao: Reloader restarts the pod when they change" "t-dsmr2mqtt-openbao-mqtt,t-dsmr2mqtt-openbao-tls" \
  "$(get openbao Deployment '.spec.template.metadata.annotations["secret.reloader.stakater.com/reload"]')"
expect "OpenBao: an existing ClusterSecretStore, and then no store or ServiceAccount of the chart" "openbao ClusterSecretStore 0 0" \
  "$(get openbao-store ExternalSecret '.spec.secretStoreRef.name + " " + .spec.secretStoreRef.kind') $(count openbao-store SecretStore) $(count openbao-store ServiceAccount)"
expect "OpenBao: no Secret of the chart beside it" "0" "$(count openbao-store Secret)"

# --- network policy -------------------------------------------------------------------------------------
# rules <name>: the egress rules as "port/protocol..." per rule
rules() { get "$1" NetworkPolicy '.spec.egress | map(.ports | map((.port | tostring) + "/" + .protocol) | join(",")) | join(" ")'; }
expect "a NetworkPolicy by default, in and out" "Ingress Egress" "$(get defaults NetworkPolicy '.spec.policyTypes | join(" ")')"
expect "in: only the health port" "health" "$(get defaults NetworkPolicy '.spec.ingress[0].ports | map(.port) | join(" ")')"
expect "out: DNS and the broker, nothing else" "53/UDP,53/TCP 1883/TCP" "$(rules defaults)"
expect "out: DNS only to kube-dns" "kube-system kube-dns" \
  "$(get defaults NetworkPolicy '.spec.egress[0].to[0] | .namespaceSelector.matchLabels["kubernetes.io/metadata.name"] + " " + .podSelector.matchLabels["k8s-app"]')"
expect "out: the broker's port follows mqtt.port, the collector's its URL, and extraEgress" "53/UDP,53/TCP 8883/TCP 4318/TCP 123/UDP" "$(rules full)"
expect "out: an https collector without a port is 443" "53/UDP,53/TCP 1883/TCP 443/TCP" "$(rules otel-https)"
expect "out: OpenBao is not reached by the pod (ESO does that)" "53/UDP,53/TCP 8883/TCP" "$(rules openbao)"
expect "the selector is the pod of the chart" "dsmr2mqtt t" \
  "$(get defaults NetworkPolicy '.spec.podSelector.matchLabels | .["app.kubernetes.io/name"] + " " + .["app.kubernetes.io/instance"]')"
expect "none when turned off" "0" "$(count no-netpol NetworkPolicy)"

# --- the config file ---------------------------------------------------------------------------------
expect "integers, not floats" "statistics_interval = 300" "$(grep statistics_interval "${work}/configs/defaults.toml")"
expect "health checks on the probe port" 'listen = "0.0.0.0:9090"' "$(grep 'listen' "${work}/configs/full.toml")"
expect "no OpenTelemetry section without an endpoint" "0" "$(grep -c opentelemetry "${work}/configs/defaults.toml" || true)"
expect "CA only, no client certificate" "1 0" \
  "$(grep -c '^ca = ' "${work}/configs/tls-ca.toml") $(grep -c '^cert = ' "${work}/configs/tls-ca.toml" || true)"

# --- values that are refused --------------------------------------------------------------------------
refused() { if helm template t "${chart}" "${@:2}" >/dev/null 2>&1; then expect "$1" refused accepted; else expect "$1" refused refused; fi; }
refused "an unknown log level" --set logging.level=loud
refused "a misspelt value" --set mqtt.hots=broker
refused "a device outside /dev" --set serial.device=/tmp/p1
refused "a password without a user name" --set mqtt.password=secret
refused "OpenBao without anything to read" --set openbao.enabled=true --set openbao.mqttPassword.key=
refused "OpenBao: a password without a user name" --set openbao.enabled=true
refused "OpenBao: a server that is not a URL" --set mqtt.username=a --set openbao.enabled=true --set openbao.store.server=openbao:8200
refused "a ServiceMonitor without a Service" --set serviceMonitor.enabled=true --set service.enabled=false

# --- the program accepts every config file --------------------------------------------------------------
DSMR2MQTT_CHART_CONFIGS="${PWD}/${work}/configs" cargo test --locked --quiet --test chart_config -- --nocapture 2>&1 |
  tee "${work}/cargo.log" | grep -E '^(ok|checked) ' || true
grep -q "^checked 9 chart configs" "${work}/cargo.log" || { cat "${work}/cargo.log" >&2; failures=$((failures + 1)); }

[ "${failures}" = 0 ] || { echo "${failures} failed" >&2; exit 1; }
