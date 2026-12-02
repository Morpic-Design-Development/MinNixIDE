#!/bin/sh
set -eu

repo="Morpic-Design-Development/MinNixIDE"
dir="${MINNIX_INSTALL_DIR:-$HOME/.local/bin}"

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) asset="minnix-linux-x64" ;;
  Darwin-arm64) asset="minnix-macos-arm64" ;;
  Darwin-x86_64) asset="minnix-macos-x64" ;;
  *) echo "Unsupported system: $(uname -s) $(uname -m)" >&2; exit 1 ;;
esac

base="https://github.com/$repo/releases/latest/download"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

echo "Downloading $asset ..."
curl -fsSL "$base/$asset" -o "$tmp/minnix"
curl -fsSL "$base/SHA256SUMS" -o "$tmp/SHA256SUMS"

expected="$(grep " $asset\$" "$tmp/SHA256SUMS" | cut -d' ' -f1)"
if command -v sha256sum >/dev/null 2>&1; then
  actual="$(sha256sum "$tmp/minnix" | cut -d' ' -f1)"
else
  actual="$(shasum -a 256 "$tmp/minnix" | cut -d' ' -f1)"
fi
if [ -z "$expected" ] || [ "$expected" != "$actual" ]; then
  echo "Checksum mismatch, install cancelled" >&2
  exit 1
fi

mkdir -p "$dir"
install -m 755 "$tmp/minnix" "$dir/minnix"
echo "Installed: $dir/minnix"

case ":$PATH:" in
  *":$dir:"*) ;;
  *) echo "Add $dir to your PATH first, e.g. export PATH=\"$dir:\$PATH\"" ;;
esac
echo "Next: minnix login"
