# R142 C3: the sdb-os image: the sandbox image plus a RISC-V machine (QEMU),
# Linux's RISC-V system calls (qemu-user, the reference) and Rust's bare-metal
# RISC-V target. Build it only when no cell runs:
#   docker build -t subdollar-sandbox-os -f Dockerfile.os .
# R164 Q1: and SQLite as anybody would build it for RISC-V Linux (tickets 25, 26), in
# /usr/local/share/sdb-os. Sources and compiler are pinned by their checksums, and
# the program too (campaigns/sdb-os/sql/build.sh).
FROM subdollar-sandbox:latest AS sqlite
USER root
ADD --checksum=sha256:3ce0c9f16547e5d61b32e0d226926e9a2552ef4b91fccf7ab5ea1a623a77824b --chmod=644 \
    https://files.pythonhosted.org/packages/0c/b7/ecfdce6368cc3664d301f7f52db4fe1004aa7da7a12c4a9bf1de534ff6ab/ziglang-0.13.0-py3-none-manylinux_2_12_x86_64.manylinux2010_x86_64.musllinux_1_1_x86_64.whl /in/zig.whl
ADD --checksum=sha256:712a7d09d2a22652fb06a49af516e051979a3984adb067da86760e60ed51a7f5 --chmod=644 \
    https://www.sqlite.org/2024/sqlite-amalgamation-3460000.zip /in/sqlite.zip
COPY campaigns/sdb-os/sql /in/sql
RUN /in/sql/build.sh /in/zig.whl /in/sqlite.zip /tmp/out

FROM subdollar-sandbox:latest
USER root
RUN apt-get update -qq \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
        qemu-system-misc qemu-user opensbi \
    && rm -rf /var/lib/apt/lists/*
USER ubuntu
RUN rustup target add riscv64gc-unknown-none-elf
# The last layer, so that the machine and the emulator stay those of tickets 0-20.
COPY --from=sqlite --chown=root:root --chmod=755 /tmp/out /usr/local/share/sdb-os
