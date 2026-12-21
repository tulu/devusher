#!/usr/bin/env bash
# Builds the npm packages locally and packs them into dist/npm. It never publishes.
set -euo pipefail

cd "$(dirname "$0")/.."
root="$PWD"

if [[ "$(uname -s)" != "Darwin" || "$(uname -m)" != "arm64" ]]; then
  echo "build-npm: only runs on macOS arm64 (this is $(uname -s) $(uname -m))" >&2
  exit 1
fi

main_dir="npm/devusher"
platform_pkg="devusher-darwin-arm64"
platform_dir="npm/$platform_pkg"
dest="dist/npm"

version="$(awk '/^\[/ { in_package = ($0 == "[package]") }
  in_package && /^version *=/ { gsub(/^version *= *"|".*$/, ""); print; exit }' Cargo.toml)"
if [[ -z "$version" ]]; then
  echo "build-npm: no version found in Cargo.toml" >&2
  exit 1
fi

json_field() {
  node -e 'const v = process.argv[2].split(".").reduce((o, k) => (o == null ? o : o[k]), require(process.argv[1])); console.log(v ?? "")' \
    "$root/$1" "$2"
}

mismatch=0
check_version() {
  local label="$1" found="$2"
  if [[ "$found" != "$version" ]]; then
    echo "build-npm: $label is \"$found\", Cargo.toml says \"$version\"" >&2
    mismatch=1
  fi
}
check_version "$main_dir/package.json version" "$(json_field "$main_dir/package.json" version)"
check_version "$platform_dir/package.json version" "$(json_field "$platform_dir/package.json" version)"
check_version "optionalDependencies.$platform_pkg in $main_dir/package.json" \
  "$(json_field "$main_dir/package.json" "optionalDependencies.$platform_pkg")"
if [[ "$mismatch" -ne 0 ]]; then
  exit 1
fi

cargo build --release --locked

mkdir -p "$platform_dir/bin"
cp target/release/devusher "$platform_dir/bin/devusher"
chmod 755 "$platform_dir/bin/devusher"
cp LICENSE "$main_dir/LICENSE"
cp LICENSE "$platform_dir/LICENSE"

mkdir -p "$dest"
main_tgz="$root/$dest/devusher-$version.tgz"
platform_tgz="$root/$dest/$platform_pkg-$version.tgz"
rm -f "$main_tgz" "$platform_tgz"
(cd "$main_dir" && npm pack --silent --pack-destination "$root/$dest" >/dev/null)
(cd "$platform_dir" && npm pack --silent --pack-destination "$root/$dest" >/dev/null)

for tgz in "$main_tgz" "$platform_tgz"; do
  if [[ ! -f "$tgz" ]]; then
    echo "build-npm: npm pack did not write $tgz" >&2
    exit 1
  fi
done

echo
echo "Packed (not published):"
for tgz in "$main_tgz" "$platform_tgz"; do
  printf '  %s  %s bytes\n' "$tgz" "$(stat -f %z "$tgz")"
done

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
tar -xzf "$platform_tgz" -C "$tmp" package/bin/devusher
packed_binary="$tmp/package/bin/devusher"

echo
echo "Packed binary: $("$packed_binary" --version), $(stat -f %z "$packed_binary") bytes, mode $(stat -f %Lp "$packed_binary")"
echo "codesign -dv:"
codesign -dv "$packed_binary" 2>&1 | sed 's/^/  /' || true
if ! codesign --verify "$packed_binary"; then
  echo "build-npm: the packed binary has no valid signature; macOS on Apple Silicon will not run it" >&2
  exit 1
fi
