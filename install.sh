#!/bin/sh
# Installs the latest Sontara on macOS or Linux, no Rust needed:
#
#   curl -fsSL https://github.com/AstwareDev/sontara/releases/latest/download/install.sh | sh
#
# It picks the right download for this computer, puts `sontara` in
# ~/.local/bin (or $SONTARA_INSTALL_DIR) and tells you if that folder is
# not on your PATH yet. SONTARA_VERSION=v0.1.0 installs a given version.
set -eu

repo="AstwareDev/sontara"
dir="${SONTARA_INSTALL_DIR:-$HOME/.local/bin}"

case "$(uname -s)" in
  Linux) os="unknown-linux-musl" ;;
  Darwin) os="apple-darwin" ;;
  *) echo "Sontara: this script is for macOS and Linux. On Windows, download the .zip from https://github.com/$repo/releases/latest" >&2; exit 1 ;;
esac
case "$(uname -m)" in
  x86_64 | amd64) arch="x86_64" ;;
  arm64 | aarch64) arch="aarch64" ;;
  *) echo "Sontara: no download for a $(uname -m) processor yet." >&2; exit 1 ;;
esac

name="sontara-$arch-$os"
if [ -n "${SONTARA_VERSION:-}" ]; then
  url="https://github.com/$repo/releases/download/$SONTARA_VERSION/$name.tar.gz"
else
  url="https://github.com/$repo/releases/latest/download/$name.tar.gz"
fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT INT TERM

echo "Downloading $name ..."
if command -v curl >/dev/null 2>&1; then
  curl -fsSL "$url" -o "$tmp/sontara.tar.gz"
else
  wget -qO "$tmp/sontara.tar.gz" "$url"
fi
tar -xzf "$tmp/sontara.tar.gz" -C "$tmp"

mkdir -p "$dir"
mv "$tmp/$name/sontara" "$dir/sontara"
chmod +x "$dir/sontara"

echo "Installed: $dir/sontara"
case ":$PATH:" in
  *":$dir:"*) echo "Run it with: sontara   (or 'sontara setup' for an app icon)" ;;
  *) echo "Add this to your shell profile, then open a new terminal:"
     echo "  export PATH=\"$dir:\$PATH\"" ;;
esac
