{{/* Name of the chart, and of the resources */}}
{{- define "dsmr2mqtt.name" -}}
{{- default .Chart.Name .Values.nameOverride | trunc 63 | trimSuffix "-" }}
{{- end }}

{{- define "dsmr2mqtt.fullname" -}}
{{- if .Values.fullnameOverride }}
{{- .Values.fullnameOverride | trunc 63 | trimSuffix "-" }}
{{- else if contains (include "dsmr2mqtt.name" .) .Release.Name }}
{{- .Release.Name | trunc 63 | trimSuffix "-" }}
{{- else }}
{{- printf "%s-%s" .Release.Name (include "dsmr2mqtt.name" .) | trunc 63 | trimSuffix "-" }}
{{- end }}
{{- end }}

{{- define "dsmr2mqtt.selectorLabels" -}}
app.kubernetes.io/name: {{ include "dsmr2mqtt.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end }}

{{- define "dsmr2mqtt.labels" -}}
helm.sh/chart: {{ printf "%s-%s" .Chart.Name .Chart.Version | replace "+" "_" | trunc 63 | trimSuffix "-" }}
{{ include "dsmr2mqtt.selectorLabels" . }}
app.kubernetes.io/version: {{ .Values.image.tag | default .Chart.AppVersion | trunc 63 | quote }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
{{- end }}

{{/* repository:tag, repository:tag@digest, or repository@digest */}}
{{- define "dsmr2mqtt.image" -}}
{{- $tag := .Values.image.tag | default .Chart.AppVersion -}}
{{- if .Values.image.digest -}}
{{- if .Values.image.tag }}{{ printf "%s:%s@%s" .Values.image.repository $tag .Values.image.digest }}
{{- else }}{{ printf "%s@%s" .Values.image.repository .Values.image.digest }}{{ end -}}
{{- else -}}
{{- printf "%s:%s" .Values.image.repository $tag -}}
{{- end -}}
{{- end }}

{{/* Whether OpenBao gives the password, and the certificates */}}
{{- define "dsmr2mqtt.openbaoPassword" -}}
{{- if and (.Values.openbao | default dict).enabled .Values.openbao.mqttPassword.key }}true{{ end -}}
{{- end }}
{{- define "dsmr2mqtt.openbaoTls" -}}
{{- if and (.Values.openbao | default dict).enabled .Values.openbao.tls.key .Values.mqtt.tls.enabled }}true{{ end -}}
{{- end }}

{{/* The Secret with the MQTT password, if there is one: from OpenBao, an own Secret, or one of the chart */}}
{{- define "dsmr2mqtt.passwordSecret" -}}
{{- if include "dsmr2mqtt.openbaoPassword" . }}{{ include "dsmr2mqtt.fullname" . }}-openbao-mqtt
{{- else if .Values.mqtt.existingSecret }}{{ .Values.mqtt.existingSecret }}
{{- else if .Values.mqtt.password }}{{ include "dsmr2mqtt.fullname" . }}{{ end -}}
{{- end }}

{{/* Its key */}}
{{- define "dsmr2mqtt.passwordKey" -}}
{{- if include "dsmr2mqtt.openbaoPassword" . }}mqtt_password
{{- else if .Values.mqtt.existingSecret }}{{ .Values.mqtt.existingSecretKey }}
{{- else }}mqtt_password{{ end -}}
{{- end }}

{{/* The Secret with the certificates, if there is one */}}
{{- define "dsmr2mqtt.tlsSecret" -}}
{{- if include "dsmr2mqtt.openbaoTls" . }}{{ include "dsmr2mqtt.fullname" . }}-openbao-tls
{{- else if and .Values.mqtt.tls.enabled .Values.mqtt.tls.secret }}{{ .Values.mqtt.tls.secret }}{{ end -}}
{{- end }}

{{/* The SecretStore that the ExternalSecrets use */}}
{{- define "dsmr2mqtt.secretStore" -}}
{{- if .Values.openbao.secretStoreRef.name -}}
name: {{ .Values.openbao.secretStoreRef.name }}
kind: {{ .Values.openbao.secretStoreRef.kind }}
{{- else -}}
name: {{ include "dsmr2mqtt.fullname" . }}-openbao
kind: SecretStore
{{- end }}
{{- end }}

{{/* A TOML string: JSON escapes are valid TOML escapes */}}
{{- define "dsmr2mqtt.toml" -}}{{ toJson (toString .) }}{{- end }}

{{/* Container securityContext, also for the test pod */}}
{{- define "dsmr2mqtt.containerSecurity" -}}
allowPrivilegeEscalation: false
readOnlyRootFilesystem: true
capabilities:
  drop: [ALL]
{{- end }}
