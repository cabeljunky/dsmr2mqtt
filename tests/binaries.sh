#!/usr/bin/env bash
# Start every binary of build/ on a QEMU model of the CPU of its Raspberry Pi, and see that it runs (--version). The binaries
# are static, so QEMU needs no libraries of the target. Needs the qemu-user of the devcontainer: without it, it runs there. GitHub Actions runs it after
# task build -- all.
#
#   tests/binaries.sh [build folder]
#
# The CPU of each binary: its own (rpi*), or the oldest board that it is for (linux-*). QEMU has no 32-bit model of the
# Cortex-A53, A72 or A76: the rpi3/4/5-armv7 ones start on "max", an ARMv8 CPU in 32-bit mode. Not tested: a real Pi.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
# shellcheck source=../scripts/lib.sh
. scripts/lib.sh
require qemu-aarch64 qemu-arm qemu-x86_64
dir=${1:-build}
failed=0 count=0
pass() { count=$((count + 1)); }
fail() { failed=$((failed + 1)) count=$((count + 1)); err "$1"; [ -z "${2:-}" ] || printf '%s\n' "$2" >&2; }

# qemu <Rust target> <CPU of the build>: the emulator and the CPU model
qemu() {
  case $1 in
    aarch64-*) echo "qemu-aarch64 -cpu ${2:-cortex-a53}" ;;   # linux-arm64: the Pi 3
    armv7-*)
      case ${2:-} in ''|cortex-a7) echo "qemu-arm -cpu cortex-a7" ;;  # linux-armv7: the Pi 2
                     *) echo "qemu-arm -cpu max" ;; esac ;;
    x86_64-*) echo "qemu-x86_64 -cpu qemu64" ;;
  esac
}

ls "$dir"/dsmr2mqtt-* >/dev/null 2>&1 || die "no binaries in $dir: task build -- all"
boards=""
for name in $(target_names); do
  file=$dir/dsmr2mqtt-$name
  [ -f "$file" ] || continue
  read -r -a cmd <<< "$(qemu "$(rust_target "$name")" "$(target_cpu "$name")")"
  if out=$("${cmd[@]}" "$file" --version 2>&1) && grep -qE '^dsmr2mqtt (dev|[0-9]{4}\.[0-9]{1,2}\.[0-9]+)$' <<< "$out"; then
    pass; printf 'OK    %-12s on %s %s: %s\n' "$name" "${cmd[0]#qemu-}" "${cmd[2]}" "$out"
    case $name in rpi*) boards="$boards ${name%%-*}" ;; esac
  else
    fail "every binary starts on a model of the CPU of its Raspberry Pi: $name (${cmd[*]})" "$(head -n 5 <<< "$out")"
  fi
done
# with all of them built: one for each board
if [ -f "$dir/dsmr2mqtt-rpi5-arm64" ]; then
  got=$(tr ' ' '\n' <<< "$boards" | sed '/^$/d' | sort -u | xargs)
  if [ "$got" = "rpi2 rpi3 rpi4 rpi5" ]; then
    ok "a binary for every Raspberry Pi 2, 3, 4 and 5"
  else
    fail "a binary for every Raspberry Pi 2, 3, 4 and 5" "      got: $got"
  fi
fi

[ "$failed" = 0 ] || die "$failed of $count binary tests failed"
ok "$count binaries start on the CPU of their Raspberry Pi"
