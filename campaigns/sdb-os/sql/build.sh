#!/bin/sh
# Builds the SQLite of tickets 25 and 26 (Dockerfile.os): build.sh ZIG.whl SQLITE.zip OUT.
# The same inputs give the same file: another one is an error, because every checked kernel
# must meet the same program.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
want=09950d02db9ed7a3318f41aece9123fcf01ecdfb1592a994eb6f823f15580b50
work="$(mktemp -d)"
python3 -I -c 'import sys, zipfile
for a in sys.argv[2:]: zipfile.ZipFile(a).extractall(sys.argv[1])' "$work" "$1" "$2"
mkdir -p "$3"
cp "$here/main.c" "$3/main.c"
chmod +x "$work/ziglang/zig"
flags="-target riscv64-linux-musl -static -fno-pie -no-pie -O2 -fno-sanitize=all \
-DSQLITE_THREADSAFE=0 -DSQLITE_OMIT_LOAD_EXTENSION -DSQLITE_DEFAULT_MEMSTATUS=0 \
-DSQLITE_TEMP_STORE=3 -DHAVE_USLEEP=1 -Wl,--image-base=0x10000 -Wl,-s"
cd "$work"/sqlite-amalgamation-*
cp "$here/main.c" main.c
# shellcheck disable=SC2086
HOME="$work" "$work/ziglang/zig" cc $flags -o sql main.c sqlite3.c -lm 2>/dev/null
got="$(sha256sum sql | cut -d' ' -f1)"
[ "$got" = "$want" ] || { echo "another program: $got" >&2; exit 1; }
cp sql "$3/sql"
{
    echo "SQLite 3.46.0, the amalgamation from sqlite.org, unchanged; musl from zig 0.13.0"
    echo "zig cc $flags -o sql main.c sqlite3.c -lm"
    echo "sha256 $got"
} >"$3/build.txt"
rm -rf "$work"
