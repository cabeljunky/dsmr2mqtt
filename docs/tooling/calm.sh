#!/usr/bin/env bash
# The architecture model (docs/calm) with the FINOS CALM CLI. Needs Docker and Python 3.
#
#   docs/tooling/calm.sh validate     calm.py check, then calm validate --strict: the CALM 1.0 schemas and every control
#                                     against its requirement in docs/calm/controls
#   docs/tooling/calm.sh generate     validate, then calm docify: a page with a diagram for every node, relationship and
#                                     flow, and the pages in templates/uml; calm.py place puts them in docs/
#
# The CLI runs in an image built from calm.Containerfile with the versions in versions.env, without network. docs/ goes in
# and the pages come out as a tar stream, so it also works from the devcontainer, with the Docker of the computer.
set -euo pipefail

cd "$(dirname "$0")/../.."
# shellcheck source=../../scripts/lib.sh
. scripts/lib.sh
require "${ENGINE}" python3 tar

image="dsmr2mqtt-calm:${CALM_CLI_VERSION}"
work=docs/tooling/.work
model=dsmr2mqtt.architecture.json

calm_image() {
  "${ENGINE}" image inspect "${image}" >/dev/null 2>&1 && return
  log "Building ${image} (once)"
  "${ENGINE}" build --quiet --tag "${image}" --file docs/tooling/calm.Containerfile \
    --build-arg "NODE_IMAGE=$(image_from docker.io "${CALM_NODE_IMAGE}")" --build-arg "CALM_CLI_VERSION=${CALM_CLI_VERSION}" docs/tooling >/dev/null
}

# calm <argument...>: in docs/calm in the container. What it writes in /work/out comes back to docs/tooling/.work.
calm() {
  rm -rf "${work}" && mkdir -p "${work}"
  # shellcheck disable=SC2016  # $@ and $status are for the shell in the container
  COPYFILE_DISABLE=1 tar -cf - -C docs calm tooling/templates |
    "${ENGINE}" run --rm --interactive --network none --entrypoint sh "${image}" -c '
      tar -xf - && mkdir out && cd calm && calm "$@" </dev/null >../out/calm.log 2>&1; status=$?
      cd .. && tar -cf - -C out . && exit ${status}' sh "$@" | tar -xf - -C "${work}" || {
    cat "${work}/calm.log" >&2 2>/dev/null
    die "calm $1"
  }
}

validate() {
  python3 docs/tooling/calm.py check --model
  calm_image
  calm validate --architecture "${model}" --url-to-local-file-mapping url-mapping.json --strict --format pretty
  grep -vi 'file-system-document-loader' "${work}/calm.log" | grep -iE 'error|warning|issues' | sed 's/^/        /' || true
  ok "calm validate --strict"
}

generate() {
  validate
  local options=(--architecture "${model}" --url-to-local-file-mapping url-mapping.json --export-diagrams svg
    --browser-path /usr/bin/chromium-browser)
  calm docify "${options[@]}" --output ../out/site
  mkdir -p "${work}.keep" && rm -rf "${work}.keep/site" && mv "${work}/site" "${work}.keep/site"
  calm docify "${options[@]}" --output ../out/uml --template-dir ../tooling/templates/uml
  mv "${work}.keep/site" "${work}/site" && rm -rf "${work}.keep"
  if grep -iE 'warn|error' "${work}/calm.log"; then warn "calm docify: see above"; fi
  python3 docs/tooling/calm.py place "${work}"
  rm -rf "${work}"
  python3 docs/tooling/calm.py check
}

case ${1:-} in
  validate | generate) "$1" ;;
  *) sed -n '2,/^set /p' "$0" | sed '$d; s/^# \{0,1\}//'; exit 2 ;;
esac
