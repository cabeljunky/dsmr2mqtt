#!/usr/bin/env bash
# Check the files of this repository against the standards we use. Without the tools here, it runs in the devcontainer.
#
#   scripts/validate.sh [check...]    every check, or only the ones you name:
#
#   rust        cargo fmt, and clippy without warnings: for this machine, and for 32 bits (a Raspberry Pi with a 32-bit OS)
#   scripts     shellcheck on every shell script
#   docker      hadolint and docker build --check on every Containerfile
#   compose     docker compose config on compose.yaml, and with .devcontainer/compose.yaml after it
#   yaml        yamllint on every YAML file
#   workflows   actionlint on the GitHub workflows
#   schemas     every YAML and JSON file names its schema (validation/schema-exceptions has the others)
#   chart       helm lint of charts/dsmr2mqtt with each file of its ci/, and kubeconform on what it makes and on
#               examples/kubernetes, against the schemas of Kubernetes (downloads them: needs the network)
#   versions    versions.env, rust-toolchain.toml, the Containerfile, the compose files, tools.txt and the workflows: pinned,
#               and the same everywhere
#   certs       certs/ca: valid CA certificates
#   secrets     no .env, private key or token that Git would commit
#   vex         vex/*.openvex.json: OpenVEX 0.2.0, each statement with a status, and a reason for each not_affected
#   docs        the CALM model, the use cases and the decisions agree (docs/tooling/calm.py check)
#
# The settings of the checks are in validation/.
# shellcheck source=lib.sh
. "$(dirname "$0")/lib.sh"

CHECKS=(rust scripts docker compose yaml workflows schemas chart versions certs secrets vex docs)

# tools <check>: what a check needs
tools() {
  case $1 in
    rust) echo cargo arm-linux-gnueabihf-gcc ;;
    scripts) echo shellcheck ;;
    docker) echo hadolint "$ENGINE" ;;
    compose) echo "$ENGINE" ;;
    yaml) echo yamllint ;;
    workflows) echo actionlint ;;
    chart) echo helm kubeconform ;;
    certs) echo openssl ;;
    docs) echo python3 ;;
    vex) echo jq ;;
  esac
}

check_rust() {
  cargo fmt --check
  cargo clippy --locked --all-targets --quiet -- -D warnings
  # 32 bits, as on Raspberry Pi OS 32-bit: other sizes of usize and time
  cargo clippy --locked --all-targets --quiet --target armv7-unknown-linux-gnueabihf -- -D warnings
}

check_scripts() {
  local f list=()
  while IFS= read -r f; do list+=("$f"); done < <(files 'scripts/*.sh' 'tests/*.sh' 'docs/tooling/*.sh' '.githooks/*')
  shellcheck --rcfile validation/shellcheckrc -x "${list[@]}"
}

check_docker() {
  local f out list=()
  while IFS= read -r f; do list+=("$f"); done < <(files 'Containerfile' '*/Containerfile' '*.Containerfile')
  hadolint --config validation/hadolint.yaml "${list[@]}"
  for f in "${list[@]}"; do
    # the check needs some base image for an ARG without default: one from docker.io, so it works without a login to dhi.io
    out=$("$ENGINE" buildx build --check --file "$f" --build-arg "BASE_IMAGE=$(image_from docker.io "$BASE_ALPINE")" \
      --build-arg "NODE_IMAGE=$(image_from docker.io "$CALM_NODE_IMAGE")" "$(dirname "$f")" 2>&1) ||
      { printf '%s\n' "$out" >&2; die "$f: docker build --check failed"; }
  done
}

check_compose() {
  "$ENGINE" compose --file compose.yaml config --quiet
  "$ENGINE" compose --file compose.yaml --file .devcontainer/compose.yaml config --quiet
}
check_yaml() { files '*.yaml' '*.yml' | tr '\n' '\0' | xargs -0 yamllint --strict -c validation/yamllint.yaml; }
check_workflows() { actionlint .github/workflows/*.yml; }

check_schemas() {
  local f p bad=0 skip
  while IFS= read -r f; do
    skip=0
    while IFS= read -r p; do
      # shellcheck disable=SC2053  # the pattern of the exception is a glob
      [[ $p =~ ^(#|$) ]] || [[ $f != $p ]] || skip=1
    done < validation/schema-exceptions
    [ "$skip" = 0 ] || continue
    # shellcheck disable=SC2016  # a literal $schema
    case $f in
      *.json) grep -q '"\$schema"' "$f" ;;
      *) grep -q '^# yaml-language-server: \$schema=' <<< "$(head -n 3 "$f")" ;;
    esac || { err "$f: no schema (\$schema, or # yaml-language-server: \$schema=...); or add it to validation/schema-exceptions"; bad=1; }
  done < <(files '*.yaml' '*.yml' '*.json')
  [ "$bad" = 0 ]
}

check_chart() {
  local chart=charts/dsmr2mqtt values work=target/validate-chart
  scripts/chart.sh lint
  rm -rf "$work" && mkdir -p "$work"
  for values in "" "$chart"/ci/*.yaml; do
    helm template dsmr2mqtt "$chart" ${values:+--values "$values"} > "$work/$(basename "${values:-defaults.yaml}")"
  done
  # the schemas of Kubernetes, and those of the ServiceMonitor and External Secrets from the CRDs catalog
  kubeconform -strict -summary -kubernetes-version 1.27.0 \
    -schema-location default \
    -schema-location 'https://raw.githubusercontent.com/datreeio/CRDs-catalog/main/{{.Group}}/{{.ResourceKind}}_{{.ResourceAPIVersion}}.json' \
    "$work"/*.yaml examples/kubernetes/*.yaml
}

check_versions() {
  local var image line bad=0 digest='@sha256:[0-9a-f]{64}$'
  [[ $(toolchain) =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "rust-toolchain.toml: channel is not a version such as 1.100.1: '$(toolchain)'"
  for var in BASE_RUST BASE_ALPINE DEVCONTAINER_BASE CALM_NODE_IMAGE BUILDKIT_IMAGE; do
    image=${!var}
    [[ $image =~ ^[a-z0-9/._-]+:[A-Za-z0-9._-]+$digest ]] || die "versions.env: $var is not pinned by digest: '$image'"
  done
  [[ $BASE_RUST == library/rust:"$(toolchain)"-* ]] ||
    die "versions.env: BASE_RUST is not Rust $(toolchain) of rust-toolchain.toml: $BASE_RUST"
  for var in BASE_RUST BASE_ALPINE; do
    [ "$(arg_default Containerfile "$var")" = "${!var}" ] || die "Containerfile: ARG $var is not the one of versions.env (task versions:update)"
  done
  grep -qF -- "\${DEVCONTAINER_BASE:-$DEVCONTAINER_BASE}" .devcontainer/compose.yaml ||
    die ".devcontainer/compose.yaml: the default of DEVCONTAINER_BASE is not the one of versions.env (task versions:update)"
  [[ $CALM_CLI_VERSION =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "versions.env: CALM_CLI_VERSION is not a version: '$CALM_CLI_VERSION'"
  ! grep -vE '^(#|$)' scripts/tools.txt | awk '$3 != "pip" && ($6 !~ /^[0-9a-f]{64}$/ || $7 !~ /^[0-9a-f]{64}$/)' | grep . ||
    die "scripts/tools.txt: checksum missing (scripts/tools.sh checksums)"
  # the other images of the compose files by digest, the GitHub Actions by commit
  while IFS= read -r line; do
    [[ $line == *@sha256:* ]] || { err "not pinned by digest: $line"; bad=1; }
  done < <(grep -HnE '^ +image: ' compose.yaml .devcontainer/compose.yaml | grep -vE 'image: (dsmr2mqtt-devcontainer|\$\{IMAGE_REPOSITORY)')
  while IFS= read -r line; do
    [[ $line =~ uses:\ *[^@]+@[0-9a-f]{40}( |$) ]] || { err "action not pinned by commit: $line"; bad=1; }
  done < <(grep -HnE '^\s+(- )?uses: ' .github/workflows/*.yml .github/actions/*/action.yml | grep -v 'uses: \./')
  [ -f Cargo.lock ] || { err "Cargo.lock is missing"; bad=1; }
  [ "$bad" = 0 ]
}

check_certs() {
  local crt
  for crt in certs/ca/*; do
    case $crt in
      certs/ca/README.md) continue ;;
      *.crt) ;;
      *) die "$crt: only .crt files (PEM) are used; rename or remove it" ;;
    esac
    [ "$(grep -c 'BEGIN CERTIFICATE' "$crt")" = 1 ] || die "$crt: needs exactly one PEM certificate per file"
    [[ $(openssl x509 -in "$crt" -noout -ext basicConstraints 2>/dev/null) == *CA:TRUE* ]] || die "$crt: not a CA certificate"
    openssl x509 -in "$crt" -noout -checkend 0 >/dev/null || die "$crt: expired"
  done
}

check_secrets() {
  local f bad=0
  while IFS= read -r f; do
    case $f in .env|*/.env) err "$f must not be in Git: local settings"; bad=1; continue ;; esac
    [ -f "$f" ] || continue
    if grep -qE -- '^-----BEGIN ([A-Z]+ )*PRIVATE KEY-----|gh[pousr]_[A-Za-z0-9]{36}' "$f"; then err "$f: a key or token"; bad=1; fi
  done < <(files)
  [ "$bad" = 0 ]
}

# The rules of the OpenVEX schema that a hand-written file breaks (its schema refuses a $schema key in the file)
check_vex() {
  local f bad=0 problems
  for f in vex/*.openvex.json; do
    [ -f "$f" ] || continue
    problems=$(jq -r '
      def need($k): if has($k) then empty else "no \($k)" end;
      (need("@context"), need("@id"), need("author"), need("timestamp"), need("version"), need("statements")),
      (if .["@context"] != "https://openvex.dev/ns/v0.2.0" then "@context is not OpenVEX 0.2.0" else empty end),
      (if (.statements | length) == 0 then "no statements" else empty end),
      (.statements[]? | . as $s | ($s.vulnerability.name // "?") as $v |
        (if ($s.products | length) > 0 then empty else "\($v): no products" end),
        (if ["not_affected", "affected", "fixed", "under_investigation"] | index($s.status) then empty
         else "\($v): status \($s.status)" end),
        (if $s.status == "not_affected" and ($s.justification == null and $s.impact_statement == null)
         then "\($v): not_affected needs a justification or an impact_statement" else empty end),
        (if $s.justification == null or (["component_not_present", "vulnerable_code_not_present",
           "vulnerable_code_not_in_execute_path", "vulnerable_code_cannot_be_controlled_by_adversary",
           "inline_mitigations_already_exist"] | index($s.justification)) then empty
         else "\($v): justification \($s.justification)" end),
        (if $s.status == "affected" and $s.action_statement == null then "\($v): affected needs an action_statement" else empty end))
    ' "$f") || { err "$f: not JSON"; bad=1; continue; }
    [ -z "$problems" ] || { while IFS= read -r line; do err "$f: $line"; done <<< "$problems"; bad=1; }
  done
  [ "$bad" = 0 ]
}

check_docs() { python3 docs/tooling/calm.py check; }

[ $# -gt 0 ] || set -- "${CHECKS[@]}"
# a new shell per check, so that set -e works in it and one failing check does not hide the others
if [ "${VALIDATE_ONE:-}" = 1 ]; then "check_$1"; exit; fi
for check in "$@"; do in_list "$check" "${CHECKS[@]}" || usage; done
# shellcheck disable=SC2046  # a list of words
require $(for check in "$@"; do tools "$check"; done)
failed=()
for check in "$@"; do
  if VALIDATE_ONE=1 "$0" "$check"; then ok "validate: $check"; else err "validate: $check"; failed+=("$check"); fi
done
[ ${#failed[@]} -eq 0 ] || die "failed: ${failed[*]}"
