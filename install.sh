#!/bin/sh
# Installs the latest github-yearly-summary release into ~/.local/bin (or $BIN_DIR).
set -eu

main() {
  name=github-yearly-summary
  base=https://github.com/ducks/$name/releases/latest/download
  bin_dir=${BIN_DIR:-$HOME/.local/bin}

  case $(uname -s) in
    Linux) os=linux ;;
    Darwin) os=macos ;;
    *) fail "no prebuilt binary for $(uname -s), see https://github.com/ducks/$name" ;;
  esac
  case $(uname -m) in
    x86_64 | amd64) arch=x86_64 ;;
    aarch64 | arm64) arch=aarch64 ;;
    *) fail "no prebuilt binary for $(uname -m), see https://github.com/ducks/$name" ;;
  esac
  asset=$name-$os-$arch

  tmp=$(mktemp -d)
  trap 'rm -r "$tmp"' EXIT
  curl -fsSL -o "$tmp/$asset" "$base/$asset"
  curl -fsSL -o "$tmp/SHA256SUMS" "$base/SHA256SUMS"

  want=$(awk -v asset="$asset" '$2 == asset { print $1 }' "$tmp/SHA256SUMS")
  if command -v sha256sum >/dev/null; then
    got=$(sha256sum "$tmp/$asset")
  else
    got=$(shasum -a 256 "$tmp/$asset")
  fi
  if [ -z "$want" ] || [ "${got%% *}" != "$want" ]; then
    fail "checksum mismatch for $asset"
  fi

  mkdir -p "$bin_dir"
  chmod 755 "$tmp/$asset"
  mv "$tmp/$asset" "$bin_dir/$name"
  echo "Installed $bin_dir/$name"
  case :$PATH: in
    *":$bin_dir:"*) echo "Run: $name" ;;
    *) echo "Run: $bin_dir/$name" ;;
  esac
}

fail() {
  echo "install: $1" >&2
  exit 1
}

# Called last so a truncated download does nothing.
main
