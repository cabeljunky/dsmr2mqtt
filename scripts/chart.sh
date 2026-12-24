#!/usr/bin/env bash
# The Helm chart of dsmr2mqtt, charts/dsmr2mqtt (ADR-17).
#
#   scripts/chart.sh lint                    helm lint --strict, with the defaults and with each file of charts/dsmr2mqtt/ci
#   scripts/chart.sh package <version> [dir] build/dsmr2mqtt-<version>.0.tgz (or in dir), for the image of that release
#   scripts/chart.sh push <version> [dir]    push that package to oci://CHART_REPOSITORY
#
# A chart version has to be semver, so the release 202612.0 is the chart 202612.0.0; its appVersion and image tag are
# 202612.0. The package points at IMAGE_REPOSITORY:<version> when IMAGE_REPOSITORY is set (.env): a release installs from
# your registry. CHART_REPOSITORY (.env) defaults to the folder of IMAGE_REPOSITORY with /charts, such as
# ghcr.io/me/charts. Log in first: helm registry login <host>.
# shellcheck source=lib.sh
. "$(dirname "$0")/lib.sh"

CHART=charts/dsmr2mqtt

version() { scripts/version.sh check "${1:-}" >&2 || exit 1; echo "$1"; }

cmd_lint() {
  local values
  require helm
  for values in "" "$CHART"/ci/*.yaml; do
    helm lint --strict --quiet "$CHART" ${values:+--values "$values"} >/dev/null || die "helm lint ${values:-(defaults)}"
  done
  ok "chart lint: the defaults and $(find "$CHART/ci" -name '*.yaml' | wc -l | tr -d ' ') files of values"
}

cmd_package() {
  local v dir tmp
  v=$(version "${1:-}"); dir=${2:-build}
  require helm yq
  tmp=$(mktemp -d); mkdir -p "$dir"
  cp -R "$CHART" "$tmp/"
  if [ -n "${IMAGE_REPOSITORY:-}" ]; then
    REPO=$IMAGE_REPOSITORY yq -i '.image.repository = strenv(REPO)' "$tmp/dsmr2mqtt/values.yaml"
  fi
  helm lint --strict --quiet "$tmp/dsmr2mqtt" >/dev/null
  helm package "$tmp/dsmr2mqtt" --version "$v.0" --app-version "$v" --destination "$dir" >/dev/null
  rm -rf "$tmp"
  ok "chart $dir/dsmr2mqtt-$v.0.tgz (image ${IMAGE_REPOSITORY:-$(yq '.image.repository' "$CHART/values.yaml")}:$v)"
}

cmd_push() {
  local v dir repository
  v=$(version "${1:-}"); dir=${2:-build}
  repository=${CHART_REPOSITORY:-}
  if [ -z "$repository" ] && [ -n "${IMAGE_REPOSITORY:-}" ]; then repository=${IMAGE_REPOSITORY%/*}/charts; fi
  [ -n "$repository" ] || die "CHART_REPOSITORY and IMAGE_REPOSITORY are empty: set one in .env"
  [ -f "$dir/dsmr2mqtt-$v.0.tgz" ] || die "no $dir/dsmr2mqtt-$v.0.tgz: scripts/chart.sh package $v first"
  require helm
  helm push "$dir/dsmr2mqtt-$v.0.tgz" "oci://${repository#oci://}"
  ok "chart oci://${repository#oci://}/dsmr2mqtt:$v.0"
}

cmd=${1:-}; [ $# -eq 0 ] || shift
case $cmd in
  lint|package|push) "cmd_$cmd" "$@" ;;
  *) usage ;;
esac
