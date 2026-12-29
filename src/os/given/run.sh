#!/usr/bin/env bash
# ./run.sh INIT [FILE...]: build the kernel, pack the files, boot. The harness
# grades with the same commands. A source file (*.rs) is compiled first and
# packed under its name without the ending.
set -euo pipefail
cd "$(dirname "$0")"
T=riscv64gc-unknown-none-elf
init="${1:?usage: ./run.sh INIT [FILE...]}"; shift
out="$(mktemp -d)"; trap 'rm -rf "$out"' EXIT
RUSTFLAGS="-Clink-arg=-T$PWD/link.ld" cargo build --release --offline --locked --target "$T"
files=()
for f in "$@"; do
    if [[ "$f" == *.rs ]]; then
        p="$out/$(basename "$f" .rs)"
        rustc --edition 2021 -Copt-level=2 -Cpanic=abort -Clink-arg=-s \
            -Clink-arg=-T"$PWD/prog.ld" --target "$T" "$f" -o "$p"
        f="$p"
    fi
    files+=("$f")
done
disk=(); idle=off
[[ -z "${DISK:-}" ]] || idle=on disk=(-global virtio-mmio.force-legacy=false -drive "file=$DISK,format=raw,if=none,id=disk" -device virtio-blk-device,drive=disk,bus=virtio-mmio-bus.0)
# SMP=4: as many processors, and real time instead of counted instructions.
cores=(-smp 1 -icount "shift=0,sleep=$idle"); [[ -z "${SMP:-}" ]] || cores=(-smp "$SMP" -accel tcg,thread=multi)
# SCREEN=FOLDER [KEYS=wwd]: a screen, pictures of it, and keys (screen.py).
play=(timeout "${SECONDS_MAX:-10}")
[[ -z "${SCREEN:-}" ]] || play=(python3 screen.py "$SCREEN" "${KEYS:-}" "${SECONDS_MAX:-10}") idle=on
[[ -n "${SMP:-}" ]] || cores=(-smp 1 -icount "shift=0,sleep=$idle")
python3 bundle.py "$out/bundle" "$init" "${files[@]}"
"${play[@]}" qemu-system-riscv64 -machine virt -m 128M "${cores[@]}" \
    -display none -serial stdio -monitor none -bios default \
    -kernel "target/$T/release/kernel" \
    -device "loader,file=$out/bundle,addr=0x84000000,force-raw=on" "${disk[@]}" </dev/null
