#!/usr/bin/env bash
# R155 D3: a build folder belongs to one checkout. When two share one, cargo
# takes the other's build for its own (it compares names and times, not the
# folder), so a gate can test code that is not in its commit. Sourced by gate.sh
# and os-proofs.sh from the checkout's top folder.
own_target() {
    local target
    target="$(realpath -m "${CARGO_TARGET_DIR:-target}")"
    [[ "$target" == "$(realpath .)/"* ]] && return 0
    echo "FATAL: this checkout builds in $target, which other checkouts may share; cargo could test their code. Remove the link \`target\` or unset CARGO_TARGET_DIR" >&2
    return 1
}
