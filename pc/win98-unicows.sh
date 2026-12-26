#!/usr/bin/env bash
# Generate an MSLU import library (unicows.lib) from Microsoft's UNICOWS.DLL.
# Without it every Unicode call fails on Windows 98 with error 120.
#
# Usage: ./win98-unicows.sh path/to/UNICOWS.DLL path/to/VC98/Lib [out.lib]
# Then:  VOXIDE_UNICOWS_LIB=$PWD/win98-unicows/unicows.lib ./win98-build.sh
# Ship UNICOWS.DLL next to the game.
set -euo pipefail
[ $# -ge 2 ] || { sed -n '2,8p' "$0"; exit 2; }
dll=$1 libs=$2
out=${3:-"$(dirname "$(readlink -f "$0")")/win98-unicows/unicows.lib"}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# Exported names of the DLL.
i686-w64-mingw32-objdump -p "$dll" |
    sed -n '/\[Ordinal\/Name Pointer\] Table/,/^$/p' | awk 'NR>1 && NF {print $NF}' >"$tmp/exports"
# The stdcall "@N" suffixes come from the Microsoft import libraries.
for n in kernel32 user32 gdi32 advapi32 shell32 winmm; do
    for f in "$libs/$n.lib" "$libs/${n^^}.LIB"; do
        if [ -f "$f" ]; then llvm-nm "$f" 2>/dev/null; break; fi
    done
done | grep -oE '__imp__[A-Za-z0-9_]+@[0-9]+' | sed 's/__imp__//' | sort -u >"$tmp/decorated"

{
    printf 'LIBRARY unicows.dll\nEXPORTS\n'
    awk -F@ 'NR==FNR {e[$1]=1; next} $1 in e' "$tmp/exports" "$tmp/decorated"
} >"$tmp/unicows.def"
mkdir -p "$(dirname "$out")"
llvm-dlltool -m i386 -k -d "$tmp/unicows.def" -D unicows.dll -l "$out"
echo "wrote $out ($(($(wc -l <"$tmp/unicows.def") - 2)) functions)"
