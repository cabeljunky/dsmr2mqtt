#!/usr/bin/env bash
# Test a built container image: its files and settings (container-structure-test), then start it without a meter and
# without a broker, and check the probes, the health check of the image, the metrics and a graceful stop. Needs Docker;
# about a minute. Without container-structure-test here, it runs in the devcontainer.
#
#   tests/container.sh [image]      default: dsmr2mqtt:dev (task image:build)
#
# PLATFORM (.env): the platform of the image, such as linux/arm/v7; another architecture than the computer's runs in QEMU.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
# shellcheck source=../scripts/lib.sh
. scripts/lib.sh
require container-structure-test "$ENGINE"

IMAGE=${1:-dsmr2mqtt:dev} NAME=dsmr2mqtt-test-$$
"$ENGINE" image inspect "$IMAGE" >/dev/null 2>&1 || die "no image $IMAGE: run task image:build"

container-structure-test test --image "$IMAGE" --config tests/container-structure-test.yaml ${PLATFORM:+--platform "$PLATFORM"}

failed=0
check() { if [ "$2" = "$3" ]; then ok "$1"; else err "$1: expected $2, got $3"; failed=1; fi; }
# probe <startup|live|ready>: the exit code of the probe command, which asks /startupz, /livez or /readyz. Through exec,
# so it works without a published port, also in the devcontainer.
probe() { if "$ENGINE" exec "$NAME" dsmr2mqtt probe "$1" >/dev/null 2>&1; then echo 0; else echo $?; fi; }

# A volume for the files of the tests: a folder of this computer would not be seen when the script runs in the
# devcontainer, whose Docker is the one of the computer.
"$ENGINE" volume create "$NAME" >/dev/null
trap '"$ENGINE" rm -f "$NAME" "$NAME-p1" >/dev/null 2>&1 || true; "$ENGINE" volume rm "$NAME" >/dev/null 2>&1 || true' EXIT
helper=$(image_from docker.io "$BASE_ALPINE")

# a broken config file is refused at the start
"$ENGINE" run --rm --volume "$NAME:/config" --entrypoint sh "$helper" -c 'printf "[mqtt]\nhots = 1\n" > /config/bad.toml'
if out=$("$ENGINE" run --rm ${PLATFORM:+--platform "$PLATFORM"} --volume "$NAME:/config:ro" "$IMAGE" --config /config/bad.toml 2>&1); then
  check "a broken config file is refused at the start" "exit 1" "exit 0"
else
  check "a broken config file is refused at the start" "unknown field" "$(grep -o 'unknown field' <<< "$out" | head -n 1)"
fi

# A meter that sends nothing, and no MQTT broker: it starts and is live, but it is not ready. The P1 port is a FIFO in a
# volume, kept open by a helper container: a recorded file would end, and the program with it.
"$ENGINE" run -d --name "$NAME-p1" --volume "$NAME:/p1" --entrypoint sh "$helper" \
  -c 'mkfifo -m 666 /p1/p1 && exec sleep 300 > /p1/p1' >/dev/null
for _ in $(seq 1 30); do "$ENGINE" exec "$NAME-p1" test -p /p1/p1 2>/dev/null && break; sleep 1; done
"$ENGINE" run -d --name "$NAME" ${PLATFORM:+--platform "$PLATFORM"} --volume "$NAME:/p1:ro" "$IMAGE" \
  --device /p1/p1 --mqtt-host 127.0.0.1 >/dev/null
for _ in $(seq 1 30); do [ "$(probe startup)" = 0 ] && break; sleep 1; done
check "it starts" 0 "$(probe startup)"
check "it is live" 0 "$(probe live)"
check "without a broker it is not ready" 1 "$(probe ready)"
health=$("$ENGINE" inspect -f '{{.State.Health.Status}}' "$NAME")
case $health in unhealthy|starting) health=reported ;; esac
check "Docker gets the health check of the image" reported "$health"
# The image has no shell or HTTP client: the wget of the helper image asks for /metrics, in the network of the container
metrics=$("$ENGINE" run --rm --network "container:$NAME" --entrypoint wget "$helper" \
  -qO- http://127.0.0.1:8080/metrics | grep -c '^dsmr2mqtt_' || true)
check "the metrics for Prometheus" 8 "$metrics"
"$ENGINE" stop -t 20 "$NAME" >/dev/null
check "a graceful stop" 0 "$("$ENGINE" inspect -f '{{.State.ExitCode}}' "$NAME")"
[ "$failed" = 0 ] || { "$ENGINE" logs "$NAME" >&2; exit 1; }
ok "container $IMAGE"
