# R142 C3: the sdb-os image: the sandbox image plus a RISC-V machine (QEMU),
# Linux's RISC-V system calls (qemu-user, the reference) and Rust's bare-metal
# RISC-V target. Build it only when no cell runs:
#   docker build -t subdollar-sandbox-os -f Dockerfile.os .
FROM subdollar-sandbox:latest
USER root
RUN apt-get update -qq \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
        qemu-system-misc qemu-user opensbi \
    && rm -rf /var/lib/apt/lists/*
USER ubuntu
RUN rustup target add riscv64gc-unknown-none-elf
