# Own CA certificates

Put the CA certificates that the builds have to trust here, such as the one of your registry mirror: one PEM certificate
per file, named `*.crt`. Never put a private key in this repository. `task validate -- certs` checks the files.

The devcontainer and both stages of the image build trust them, and so does the image itself: a broker or OpenTelemetry
collector with a certificate of your own CA then needs no `DSMR_MQTT_CA`. On Kubernetes the chart can add more
([Kubernetes](../../docs/kubernetes.md)).
