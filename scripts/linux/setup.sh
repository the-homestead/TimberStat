#!/usr/bin/env bash
# Sets up this clone: installs Lefthook and turns the git hooks on.
#   setup.sh           for everyone
#   setup.sh deps      also installs the libraries the app needs to build (Debian and Ubuntu)
#   setup.sh release   also installs the tools that releases need
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."

lefthook_version=2.3.3
bin="$HOME/.local/bin"

install_lefthook() {
    local arch sum file
    case "$(uname -m)" in
        x86_64)
            arch=x86_64
            sum=4c3fe083094aac832cd739a7bc66db729d176c4094b5a6440de122634504d7d7
            ;;
        aarch64 | arm64)
            arch=arm64
            sum=88f74d941442643f64d47ae88b0d7ab9bd33b96d2ebf561996cb4f2fe03b2956
            ;;
        *)
            echo "No Lefthook build for $(uname -m). See https://lefthook.dev" >&2
            return 1
            ;;
    esac
    echo "Installing lefthook $lefthook_version to $bin..."
    file="$(mktemp)"
    curl --proto '=https' -fsSL -o "$file" \
        "https://github.com/evilmartians/lefthook/releases/download/v$lefthook_version/lefthook_${lefthook_version}_Linux_$arch"
    if ! echo "$sum  $file" | sha256sum --check --status; then
        rm -f "$file"
        echo "The lefthook download does not match its checksum, so it was not installed." >&2
        return 1
    fi
    mkdir -p "$bin"
    install -m 755 "$file" "$bin/lefthook"
    rm -f "$file"
}

install_deps() {
    if ! command -v apt-get >/dev/null; then
        echo "Only apt is supported here. The README lists the libraries to install." >&2
        return 1
    fi
    sudo apt-get update
    sudo apt-get install -y libfontconfig1-dev libxkbcommon-dev libxkbcommon-x11-dev \
        libwayland-dev libxcb1-dev libvulkan-dev
}

case "${1:-}" in
    "" | deps | release) ;;
    *)
        echo "Usage: setup.sh [deps|release]" >&2
        exit 2
        ;;
esac

if ! command -v cargo >/dev/null; then
    echo "Rust is missing. Install it from https://rustup.rs, then run this again." >&2
    exit 1
fi

if [[ ${1:-} == deps ]]; then install_deps; fi
if [[ ${1:-} == release ]]; then
    for tool in cargo-release git-cliff cargo-deny; do
        command -v "$tool" >/dev/null || cargo install --locked "$tool"
    done
fi

export PATH="$PATH:$bin"
if command -v lefthook >/dev/null; then
    echo "lefthook is already installed."
else
    install_lefthook
fi
lefthook install

echo
echo "Done. The git hooks are on. \"lefthook uninstall\" turns them off."
echo "If git later says it can't find lefthook, add $bin to your PATH."
