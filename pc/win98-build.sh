#!/usr/bin/env bash
# Build the Windows 98 (Win9x) legacy PC port with the rust9x toolchain.
#
# Requirements:
#   - rust9x precompiled toolchain linked into rustup as `rust9x`
#     (see docs/WIN98.md);
#   - 32-bit MSVC import libraries: point VOXIDE_WIN98_LIBS at a folder holding
#     kernel32.lib, user32.lib, gdi32.lib, advapi32.lib, winmm.lib, ws2_32.lib,
#     msvcrt.lib (for example the VC98 / Platform SDK Lib folder).
set -euo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$ROOT/pc"

TOOLCHAIN=${VOXIDE_TOOLCHAIN:-"$HOME/.cache/voxide-toolchain"}
if [ -d "$TOOLCHAIN/rustup" ]; then
    export RUSTUP_HOME="$TOOLCHAIN/rustup"
    export CARGO_HOME="$TOOLCHAIN/cargo"
    export PATH="$TOOLCHAIN/cargo/bin:$PATH"
fi

if ! cargo +rust9x --version >/dev/null 2>&1; then
    echo "win98-build: rust9x toolchain not found; link it with 'rustup toolchain link rust9x <dir>' (see docs/WIN98.md)" >&2
    exit 1
fi

find_libdir() {
    if [ -n "${VOXIDE_WIN98_LIBS:-}" ] && [ -f "$VOXIDE_WIN98_LIBS/KERNEL32.LIB" -o -f "$VOXIDE_WIN98_LIBS/kernel32.lib" ]; then
        printf '%s\n' "$VOXIDE_WIN98_LIBS"
        return 0
    fi
    local candidates=(
        "$HOME/Documents/reg2-debug/reG2/3rdParty/GTA2Hax/3rdParty/gta2_re_compile_tools/VC98/Lib"
        "$HOME/VC98/Lib"
        "$HOME/msvc98/Lib"
        "/opt/msvc98/Lib"
        "/usr/local/msvc98/Lib"
    )
    for d in "${candidates[@]}"; do
        if [ -f "$d/KERNEL32.LIB" ] || [ -f "$d/kernel32.lib" ]; then
            printf '%s\n' "$d"
            return 0
        fi
    done
    return 1
}

if ! LIBSRC=$(find_libdir); then
    echo "win98-build: set VOXIDE_WIN98_LIBS to a 32-bit MSVC import library folder" >&2
    exit 1
fi

# Use the library made by win98-unicows.sh when there is one.
if [ -z "${VOXIDE_UNICOWS_LIB:-}" ] && [ -f "$ROOT/pc/win98-unicows/unicows.lib" ]; then
    VOXIDE_UNICOWS_LIB="$ROOT/pc/win98-unicows/unicows.lib"
fi

LIBS="$ROOT/pc/target/win98-libs"
mkdir -p "$LIBS"
for name in kernel32 user32 gdi32 advapi32 winmm ws2_32 msvcrt shell32 ole32 imm32; do
    src=""
    for ext in LIB lib; do
        for up in "$LIBSRC/${name^^}.$ext" "$LIBSRC/$name.$ext"; do
            if [ -f "$up" ]; then src=$up; break 2; fi
        done
    done
    if [ -z "$src" ]; then
        # Optional WinMM/Imm32 libraries are not used by the core executable;
        # make an empty archive so rustc/lld never fails on an unused default.
        llvm-lib /nologo /llvmlibempty /out:"$LIBS/$name.lib" >/dev/null 2>&1 || true
    else
        ln -sf "$src" "$LIBS/$name.lib"
    fi
done
if [ -n "${VOXIDE_UNICOWS_LIB:-}" ]; then
    # An MSLU import library to use instead; ship unicows.dll with the game.
    cp --remove-destination "$VOXIDE_UNICOWS_LIB" "$LIBS/unicows.lib"
elif [ ! -f "$LIBSRC/unicows.lib" ] && [ ! -f "$LIBSRC/UNICOWS.LIB" ]; then
    # Placeholder so the link succeeds. The result does NOT run on Windows 98,
    # whose Unicode entry points are stubs: see win98-unicows.sh.
    echo "win98-build: warning: no unicows.lib; this EXE will not run on Windows 98" >&2
    llvm-lib /nologo /llvmlibempty /out:"$LIBS/unicows.lib" >/dev/null 2>&1
fi

export RUSTFLAGS="-C link-arg=/LIBPATH:$LIBS -C link-arg=/SAFESEH:NO -C link-arg=/NXCOMPAT:NO -C link-arg=/SUBSYSTEM:WINDOWS,4.00 -C link-arg=/ENTRY:mainCRTStartup ${RUSTFLAGS:-}"
exec cargo +rust9x build --release --target i686-rust9x-windows-msvc \
    --features legacy-win98 --bin voxide-pc "$@"
