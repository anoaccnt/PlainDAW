#!/usr/bin/env bash
# Builds the program for Linux x86_64 and Windows x86_64, checks each, and packs them in binaries/:
#   binaries/plaindaw-linux-x86_64.tar.gz    the program, for glibc 2.31 and newer
#   binaries/plaindaw-windows-x86_64.zip     the program, for 64-bit Windows 10 and 11
# Each with a read-me and the licences of the libraries built into it.
#
# Fetches what it needs into build-dist/ the first time: Zig (to link against an old glibc, so the
# program runs on older distributions), cargo-zigbuild, and the LLVM-MinGW toolchain for Windows
# (or LLVM_MINGW=/path/to/llvm-mingw to use one already there). With Wine installed, the Windows
# program is run too, and its sound must be the Linux program's, sample for sample.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
dist="$root/build-dist"
out="$root/binaries"
jobs="${JOBS:-$(( ($(nproc) + 1) / 2 ))}"
glibc="2.31"
export PATH="$HOME/.cargo/bin:$dist/zig-venv/bin:$PATH"
mkdir -p "$dist" "$out"
cd "$root"

# ---------------------------------------------------------------- tools
if ! "$dist/zig-venv/bin/python" -m ziglang version >/dev/null 2>&1; then
    python3 -m venv "$dist/zig-venv"
    "$dist/zig-venv/bin/pip" install -q ziglang
fi
command -v cargo-zigbuild >/dev/null || nice -n 10 cargo install -q cargo-zigbuild -j "$jobs"
rustup target add x86_64-pc-windows-gnullvm >/dev/null 2>&1
llvm="${LLVM_MINGW:-$dist/llvm-mingw-20231128-ucrt-ubuntu-20.04-x86_64}"
if [[ ! -x "$llvm/bin/x86_64-w64-mingw32-clang" ]]; then
    curl -sSfL "https://github.com/mstorsjo/llvm-mingw/releases/download/20231128/$(basename "$llvm").tar.xz" | tar -xJ -C "$dist"
fi

# ---------------------------------------------------------------- Linux
# (the system's libasound was built against a newer glibc: linking may not hold that against it;
# on the machine that runs the program, its own libasound goes with its own glibc)
RUSTFLAGS="-C link-arg=-Wl,--allow-shlib-undefined" nice -n 10 cargo zigbuild -q -j "$jobs" --profile dist --target "x86_64-unknown-linux-gnu.$glibc"
linux="$root/target/x86_64-unknown-linux-gnu/dist/plaindaw"
needs="$(objdump -T "$linux" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -uV | tail -1)"
if [[ "$(printf '%s\n%s\n' "$needs" "$glibc" | sort -V | tail -1)" != "$glibc" ]]; then
    echo "error: the Linux program needs glibc $needs, more than $glibc" >&2
    exit 1
fi

# ---------------------------------------------------------------- Windows
CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER="$llvm/bin/x86_64-w64-mingw32-clang" \
CC_x86_64_pc_windows_gnullvm="$llvm/bin/x86_64-w64-mingw32-clang" \
AR_x86_64_pc_windows_gnullvm="$llvm/bin/llvm-ar" \
    nice -n 10 cargo build -q -j "$jobs" --profile dist --target x86_64-pc-windows-gnullvm
windows="$root/target/x86_64-pc-windows-gnullvm/dist/plaindaw.exe"
# Only what comes with Windows: no DLL of the toolchain's to ship beside it.
odd="$("$llvm/bin/llvm-objdump" -p "$windows" | awk '/DLL Name/ {print tolower($3)}' |
       grep -vE '^(kernel32|ntdll|user32|gdi32|shell32|ole32|oleaut32|combase|dwmapi|imm32|uxtheme|opengl32|bcryptprimitives|advapi32|ws2_32|userenv|winmm|setupapi|api-ms-win-[a-z0-9-]+)\.dll$' || true)"
if [[ -n "$odd" ]]; then
    echo "error: the Windows program needs DLLs that do not come with Windows: $odd" >&2
    exit 1
fi

# ---------------------------------------------------------------- checks
check="$(mktemp -d "$dist/check-XXXXXX")"
trap 'rm -rf "$check"' EXIT
(cd "$check" && "$linux" new song >/dev/null && "$linux" check song >/dev/null && "$linux" render song -o linux.wav >/dev/null)
echo "Linux: makes, checks and renders a song (needs glibc $needs or newer)"
wine="$(command -v wine64 || command -v wine || true)"
if [[ -n "$wine" ]]; then
    cp "$windows" "$check/"
    (cd "$check" && WINEPREFIX="${WINEPREFIX:-$dist/wine}" WINEDEBUG=-all timeout 300 "$wine" plaindaw.exe render song -o windows.wav >/dev/null 2>&1)
    same="$("$linux" compare "$check/linux.wav" "$check/windows.wav")"
    if [[ "$same" != "the same, sample for sample" ]]; then
        echo "error: the Windows program's render is not the Linux program's:" >&2
        echo "$same" >&2
        exit 1
    fi
    echo "Windows (Wine): renders the song the same as Linux, sample for sample"
else
    echo "Windows: not run (no Wine here)"
fi

# ---------------------------------------------------------------- licences and read-me
licences() { # the libraries built into the program for a platform, with their licence files
    cargo metadata --format-version 1 --filter-platform "$1" | python3 -I -c '
import json, os, sys
m = json.load(sys.stdin)
root = m["resolve"]["root"]
ids = set()
stack = [root]
nodes = {n["id"]: n for n in m["resolve"]["nodes"]}
while stack:
    i = stack.pop()
    for d in nodes[i]["deps"]:
        if any(k["kind"] in (None, "build") for k in d["dep_kinds"]) and d["pkg"] not in ids:
            ids.add(d["pkg"]); stack.append(d["pkg"])
packages = sorted((p for p in m["packages"] if p["id"] in ids), key=lambda p: (p["name"], p["version"]))
print("The libraries built into PlainDAW, each with its licence. PlainDAW is made with Rust and these.\n")
for p in packages:
    print("=" * 78)
    print(f"{p['"'"'name'"'"']} {p['"'"'version'"'"']}: {p.get('"'"'license'"'"') or p.get('"'"'license_file'"'"') or '"'"'(see below)'"'"'}")
    if p.get("repository"): print(p["repository"])
    folder = os.path.dirname(p["manifest_path"])
    for name in sorted(os.listdir(folder)):
        if name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT")) and os.path.isfile(os.path.join(folder, name)):
            print(f"\n--- {name}\n")
            print(open(os.path.join(folder, name), encoding="utf-8", errors="replace").read().strip())
    print()
'
}

readme() { # $1: how to run it on that system
cat <<EOF
PlainDAW: a minimal, AI-friendly DAW

A song is a folder of plain files: instruments that make sound (nodes/*.node, written as code)
and commands that say what happens when (score/*.pat). You write them, or an AI does; PlainDAW
checks, plays, renders and measures them.

Start: double-click the program (on Linux, if your file manager does not run it, run $1 in a
terminal in this folder). The window opens on your songs: "New song" makes one, a short starter
song, and opens it. Play plays it; the window plays every change made to its files. Menu, Song,
"Render to WAV" writes it as render.wav in the song's folder.

Your songs are in the "songs" folder next to the program. The program writes nothing anywhere
else on your system: move this folder, and your songs go with it.

From a terminal:
  $1 new songs/my-song            a starter song
  $1 play songs/my-song --watch   hear it; it plays the new version whenever a file changes
  $1 help                         every command

With an AI:
  Inside a song, open Menu, AI. "Copy the reference" puts on the clipboard how the
  files are written, and where the program and the song are: paste it to your AI and ask it for a
  song or a sound. An AI that can run commands works in the song's
  folder itself: it writes the files, "check" says what is wrong, "measure --notes" and "compare"
  let it hear what it made. An AI in a chat writes the files for you to save in the song's folder
  (Menu, Song, "Show the folder" opens it). An AI that has only a folder of its own (in a
  container, say) gets a terminal in the song's folder through one file: Menu, AI, "Link a
  file...", and put the file in the folder the AI shares. The file tells it how it works. The
  window plays every change and says what is wrong, if anything is.
  ("$1 reference FOLDER" prints the same, for a song.)

PlainDAW: Copyright (C) 2026 anoaccnt. Free software under the GNU General Public License, version
3 or later, without any warranty (LICENSE.txt). You may use, change and share it; what you share
of it stays open under the same licence. Its source: https://github.com/anoaccnt/PlainDAW

THIRD-PARTY-LICENSES.txt: the libraries built into it, with their licences.
EOF
}

rm -rf "$out/plaindaw-linux-x86_64" "$out/plaindaw-windows-x86_64"
mkdir -p "$out/plaindaw-linux-x86_64" "$out/plaindaw-windows-x86_64"
cp "$linux" "$out/plaindaw-linux-x86_64/plaindaw"
cp LICENSE "$out/plaindaw-linux-x86_64/LICENSE.txt"
readme ./plaindaw > "$out/plaindaw-linux-x86_64/README.txt"
cat >> "$out/plaindaw-linux-x86_64/README.txt" <<'EOF'

Needs: Linux x86_64 with glibc 2.31 or newer (Ubuntu 20.04+, Debian 11+, Fedora 32+), ALSA
for sound (PulseAudio and PipeWire work through it), and OpenGL for the window.
EOF
licences x86_64-unknown-linux-gnu > "$out/plaindaw-linux-x86_64/THIRD-PARTY-LICENSES.txt"
cp "$windows" "$out/plaindaw-windows-x86_64/plaindaw.exe"
sed 's/$/\r/' LICENSE > "$out/plaindaw-windows-x86_64/LICENSE.txt"
readme plaindaw.exe | sed 's/$/\r/' > "$out/plaindaw-windows-x86_64/README.txt"
printf '\r\nNeeds: 64-bit Windows 10 or 11. Run it from a terminal (cmd or PowerShell) in its folder.\r\n' >> "$out/plaindaw-windows-x86_64/README.txt"
licences x86_64-pc-windows-gnullvm | sed 's/$/\r/' > "$out/plaindaw-windows-x86_64/THIRD-PARTY-LICENSES.txt"

rm -f "$out/plaindaw-linux-x86_64.tar.gz" "$out/plaindaw-windows-x86_64.zip"
tar -czf "$out/plaindaw-linux-x86_64.tar.gz" -C "$out" plaindaw-linux-x86_64
(cd "$out" && zip -qr plaindaw-windows-x86_64.zip plaindaw-windows-x86_64)
echo "Archive: $out/plaindaw-linux-x86_64.tar.gz ($(du -h "$out/plaindaw-linux-x86_64.tar.gz" | cut -f1))"
echo "Archive: $out/plaindaw-windows-x86_64.zip ($(du -h "$out/plaindaw-windows-x86_64.zip" | cut -f1))"
