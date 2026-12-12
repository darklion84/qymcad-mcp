#!/usr/bin/env bash
# Builds the OpenCASCADE fork that QymCAD 0.2 is built on, and links it into this checkout as `.occt`.
#
# QymCAD 0.2 needs its own kernel fork, built from source: a system or Homebrew OpenCASCADE does not fit.
# QymCAD pins the fork in `packaging/occt.env` of its release tag; OCCT_REPO and OCCT_COMMIT below are that pin
# and move together with the QymCAD tag in Cargo.toml (docs/UPGRADING.md). The cmake options are the ones of
# QymCAD's packaging/README.md ("The kernel").
#
# Takes about 25 minutes and 120 MB. Needs cmake and a C++17 compiler. Run again after a pin change.
#   QYMCAD_OCCT_PREFIX  where to install (default: ~/.local/opt/qymcad-occt/<commit>)
#   QYMCAD_OCCT_WORK    where to download and build (default: a temporary directory, removed afterwards)
set -euo pipefail

OCCT_REPO="QymIs-Tech/OCCT"
OCCT_COMMIT="aa850739a924b041bb81b6a36fab32392884d4cf" # tag V8_0_1-qymcad-1, pinned by QymCAD v0.2.0-dev.20261211

root="$(cd "$(dirname "$0")/.." && pwd)"
prefix="${QYMCAD_OCCT_PREFIX:-$HOME/.local/opt/qymcad-occt/${OCCT_COMMIT:0:12}}"
marker="$prefix/.qymcad-occt-commit"

if [ "$(cat "$marker" 2>/dev/null || true)" != "$OCCT_COMMIT" ]; then
    command -v cmake >/dev/null || { echo "build-occt.sh: cmake is required (macOS: brew install cmake)" >&2; exit 1; }
    if [ -n "${QYMCAD_OCCT_WORK:-}" ]; then
        work="$QYMCAD_OCCT_WORK"
        mkdir -p "$work"
    else
        work="$(mktemp -d "${TMPDIR:-/tmp}/qymcad-occt.XXXXXX")"
        trap 'rm -rf "$work"' EXIT
    fi
    jobs="$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 4)"
    echo "build-occt.sh: building $OCCT_REPO@${OCCT_COMMIT:0:12} into $prefix (log: $work/build.log)"
    curl -sSL --fail -o "$work/occt.tar.gz" "https://github.com/${OCCT_REPO}/archive/${OCCT_COMMIT}.tar.gz"
    tar -xf "$work/occt.tar.gz" -C "$work"
    {
        cmake -S "$work/OCCT-${OCCT_COMMIT}" -B "$work/build" \
            -DCMAKE_POLICY_VERSION_MINIMUM=3.5 -DCMAKE_BUILD_TYPE=Release -DBUILD_LIBRARY_TYPE=Shared \
            -DINSTALL_DIR="$prefix" -DINSTALL_DIR_LAYOUT=Unix \
            -DBUILD_RELEASE_DISABLE_EXCEPTIONS=OFF \
            -DBUILD_MODULE_Draw=OFF -DBUILD_MODULE_Visualization=OFF -DBUILD_DOC_Overview=OFF \
            -DUSE_FREETYPE=OFF -DUSE_TK=OFF -DUSE_FREEIMAGE=OFF \
            -DUSE_RAPIDJSON=OFF -DUSE_DRACO=OFF -DUSE_OPENGL=OFF -DUSE_GLES2=OFF
        cmake --build "$work/build" --target install -j"$jobs"
    } >"$work/build.log" 2>&1 || { tail -n 40 "$work/build.log" >&2; echo "build-occt.sh: the build failed" >&2; exit 1; }
    # Written last: an interrupted install leaves no marker and is built again.
    printf '%s\n' "$OCCT_COMMIT" >"$marker"
fi

# `.cargo/config.toml` points the kernel bridge at `.occt`; the binaries carry its real path as their rpath.
ln -sfn "$prefix" "$root/.occt"
echo "build-occt.sh: OK, .occt -> $prefix"
