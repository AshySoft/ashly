#!/usr/bin/env bash
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
host=$(rustc -vV | sed -n 's/^host: //p')
target=${1:-$host}
out=${CARGO_TARGET_DIR:-$root/target}
mkdir -p "$out/training"
work=$(cd "$out/training" && pwd)
if command -v cygpath > /dev/null; then
  work=$(cygpath -m "$work")
fi

profdata=$(rustc --print sysroot)/lib/rustlib/$host/bin/llvm-profdata
if ! command -v "$profdata" > /dev/null; then
  profdata=llvm-profdata
fi

build() {
  cargo build --locked --profile dist --manifest-path "$root/Cargo.toml" --target "$target" \
    --config "target.$target.rustflags=['$1']" "${@:2}"
}

rm -rf "$work/counts" "$work/runs"
mkdir -p "$work/runs"
build "-Cprofile-generate=$work/counts" --target-dir "$work"
for program in "$root"/training/*.ash; do
  (cd "$work/runs" && LLVM_PROFILE_FILE="$work/counts/%p.profraw" "$work/$target/dist/ashly" "$program" > /dev/null)
done
"$profdata" merge -o "$work/ashly.profdata" "$work/counts"
build "-Cprofile-use=$work/ashly.profdata"
