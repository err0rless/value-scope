#!/usr/bin/env bash
# Runs cargo for x86_64-pc-windows-msvc from WSL, linking against the Visual
# Studio and Windows SDK libraries of the host.
#   scripts/windows-cargo.sh build --release
set -euo pipefail
cd "$(dirname "$0")/.."
target=x86_64-pc-windows-msvc

newest() { printf '%s\n' "$@" | sort -V | tail -1; }
vc=${VC_ROOT:-$(newest '/mnt/c/Program Files'*/'Microsoft Visual Studio'/*/*/VC/Tools/MSVC/*)}
sdk=${WIN_SDK_LIB:-$(newest '/mnt/c/Program Files (x86)/Windows Kits/10/Lib'/10.*)}
for dir in "$vc/lib/x64" "$sdk/um/x64" "$sdk/ucrt/x64"; do
    [[ -d $dir ]] || { echo "Missing library directory: $dir" >&2; exit 1; }
done

CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER="$(rustc --print sysroot)/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld"
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER
sep=$'\x1f'
# Panic messages contain the paths of source files. Those of this computer stay out.
remap="--remap-path-prefix=$PWD=value-scope${sep}--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo"
export CARGO_ENCODED_RUSTFLAGS="-Ctarget-feature=+crt-static${sep}${remap}${sep}-Lnative=$vc/lib/x64${sep}-Lnative=$sdk/um/x64${sep}-Lnative=$sdk/ucrt/x64"
# A separate directory lets Linux and Windows builds run at the same time.
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/target/windows}
cmd=$1; shift
exec cargo "$cmd" --target "$target" "$@"
