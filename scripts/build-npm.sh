#!/usr/bin/env bash
# Builds the npm packages for one target and packs them into dist/npm. It never publishes.
#
#   scripts/build-npm.sh [aarch64-apple-darwin | x86_64-apple-darwin | x86_64-unknown-linux-gnu | x86_64-pc-windows-msvc]
#
# Without an argument it builds for the current machine. The macOS targets build on macOS only
# (codesign), the Linux target on Linux only, the Windows target on Windows only, in Git Bash.
set -euo pipefail

cd "$(dirname "$0")/.."
root="$PWD"

usage() {
  echo "usage: scripts/build-npm.sh [aarch64-apple-darwin | x86_64-apple-darwin | x86_64-unknown-linux-gnu | x86_64-pc-windows-msvc]" >&2
  exit 1
}

host_arch="$(uname -m)"
case "$(uname -s)" in
  Darwin) host="macos" ;;
  Linux) host="linux" ;;
  MINGW* | MSYS*) host="windows" ;;
  *)
    echo "build-npm: only runs on macOS, on Linux, or on Windows in Git Bash (this is $(uname -s) $host_arch)" >&2
    exit 1
    ;;
esac

if [[ $# -gt 1 ]]; then
  usage
fi
if [[ $# -eq 1 ]]; then
  target="$1"
elif [[ "$host" == "windows" ]]; then
  target="x86_64-pc-windows-msvc"
elif [[ "$host" == "linux" ]]; then
  case "$host_arch" in
    x86_64) target="x86_64-unknown-linux-gnu" ;;
    *)
      echo "build-npm: no default target for $host_arch; pass one" >&2
      usage
      ;;
  esac
else
  case "$host_arch" in
    arm64) target="aarch64-apple-darwin" ;;
    x86_64) target="x86_64-apple-darwin" ;;
    *)
      echo "build-npm: no default target for $host_arch; pass one" >&2
      usage
      ;;
  esac
fi

exe=""
case "$target" in
  aarch64-apple-darwin)
    platform_pkg="@devusher/darwin-arm64"
    platform_slug="devusher-darwin-arm64"
    target_arch="arm64"
    target_host="macos"
    ;;
  x86_64-apple-darwin)
    platform_pkg="@devusher/darwin-x64"
    platform_slug="devusher-darwin-x64"
    target_arch="x86_64"
    target_host="macos"
    ;;
  x86_64-unknown-linux-gnu)
    platform_pkg="@devusher/linux-x64"
    platform_slug="devusher-linux-x64"
    target_arch="x86_64"
    target_host="linux"
    ;;
  x86_64-pc-windows-msvc)
    platform_pkg="@devusher/win32-x64"
    platform_slug="devusher-win32-x64"
    target_arch="x86_64"
    target_host="windows"
    exe=".exe"
    ;;
  *)
    echo "build-npm: unsupported target \"$target\"" >&2
    usage
    ;;
esac
if [[ "$target_host" != "$host" ]]; then
  echo "build-npm: $target is built on $target_host only (this is $(uname -s) $host_arch)" >&2
  exit 1
fi

# npm names the tarball of @devusher/<p>-<a> devusher-<p>-<a>-<version>.tgz; the package directory
# and the release artifact share that devusher-<p>-<a> name.
main_dir="npm/devusher"
platform_dir="npm/$platform_slug"
dest="dist/npm"

# The sub() drops a CR: a Windows checkout can turn Cargo.toml into CRLF.
version="$(awk '{ sub(/\r$/, "") } /^\[/ { in_package = ($0 == "[package]") }
  in_package && /^version *=/ { gsub(/^version *= *"|".*$/, ""); print; exit }' Cargo.toml)"
if [[ -z "$version" ]]; then
  echo "build-npm: no version found in Cargo.toml" >&2
  exit 1
fi

json_field() {
  node -e 'const v = process.argv[2].split(".").reduce((o, k) => (o == null ? o : o[k]), require(process.argv[1])); console.log(v ?? "")' \
    "$root/$1" "$2"
}

# node instead of stat: BSD and GNU stat take different flags.
file_size() {
  node -p 'require("fs").statSync(process.argv[1]).size' "$1"
}

file_mode() {
  node -p '(require("fs").statSync(process.argv[1]).mode & 0o777).toString(8)' "$1"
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
platform_name="$(json_field "$platform_dir/package.json" name)"
if [[ "$platform_name" != "$platform_pkg" ]]; then
  echo "build-npm: $platform_dir/package.json name is \"$platform_name\", expected \"$platform_pkg\"" >&2
  mismatch=1
fi
platform_access="$(json_field "$platform_dir/package.json" publishConfig.access)"
if [[ "$platform_access" != "public" ]]; then
  echo "build-npm: $platform_dir/package.json publishConfig.access is \"$platform_access\", expected \"public\" (a scoped package is private by default)" >&2
  mismatch=1
fi
if [[ "$mismatch" -ne 0 ]]; then
  exit 1
fi

# The packed README is the root README with its relative links pointing at this commit.
if ! command -v git >/dev/null 2>&1; then
  echo "build-npm: git is not available; it is needed for the commit the README links point at" >&2
  exit 1
fi
if ! sha="$(git rev-parse --verify HEAD 2>/dev/null)"; then
  echo "build-npm: git rev-parse HEAD failed; run this from a git checkout with at least one commit" >&2
  exit 1
fi
if [[ -n "$(git status --porcelain -- README.md)" ]]; then
  echo "build-npm: warning: README.md has uncommitted changes; the packed README links point at commit $sha, not at the working tree" >&2
fi
node scripts/npm-readme.js "$sha"

if command -v rustup >/dev/null 2>&1; then
  installed_targets="$(rustup target list --installed)"
  if ! grep -qx "$target" <<<"$installed_targets"; then
    echo "build-npm: the Rust target $target is not installed; run: rustup target add $target" >&2
    exit 1
  fi
fi

cargo build --release --locked --target "$target"

mkdir -p "$platform_dir/bin"
cp "target/$target/release/devusher$exe" "$platform_dir/bin/devusher$exe"
chmod 755 "$platform_dir/bin/devusher$exe"
cp LICENSE "$main_dir/LICENSE"
cp LICENSE "$platform_dir/LICENSE"

mkdir -p "$dest"
main_tgz="$root/$dest/devusher-$version.tgz"
platform_tgz="$root/$dest/$platform_slug-$version.tgz"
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
echo "Packed devusher and $platform_pkg for $target (not published):"
for tgz in "$main_tgz" "$platform_tgz"; do
  printf '  %s  %s bytes\n' "$tgz" "$(file_size "$tgz")"
done

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
tar -xzf "$platform_tgz" -C "$tmp" "package/bin/devusher$exe"
packed_binary="$tmp/package/bin/devusher$exe"

if [[ "$host" == "windows" ]]; then
  packed_version="$("$packed_binary" --version)"
  packed_version="${packed_version%$'\r'}"
  echo
  echo "Packed binary: $packed_version, $(file_size "$packed_binary") bytes"
  if command -v file >/dev/null 2>&1; then
    echo "file: $(file -b "$packed_binary")"
  fi
  if [[ "$packed_version" != "devusher $version" ]]; then
    echo "build-npm: --version of the packed binary printed \"$packed_version\", expected \"devusher $version\"" >&2
    exit 1
  fi

  echo "--check of a config whose only service has no check (expect exit 0):"
  printf '{"services":[{"name":"No check","url":"http://127.0.0.1:9","check":"none"}]}\n' \
    >"$tmp/devusher.json"
  code=0
  "$packed_binary" --check "$tmp/devusher.json" || code=$?
  if [[ "$code" -ne 0 ]]; then
    echo "build-npm: --check of the packed binary exited with $code, expected 0" >&2
    exit 1
  fi
  exit 0
fi

if [[ "$host" == "linux" ]]; then
  echo
  echo "file: $(file -b "$packed_binary")"
  # ldd first: a missing library would make --version fail without naming it here.
  echo "ldd:"
  code=0
  libraries="$(LC_ALL=C ldd "$packed_binary" 2>&1)" || code=$?
  echo "$libraries"
  if grep -q "not found" <<<"$libraries"; then
    echo "build-npm: ldd found a missing library for the packed binary" >&2
    exit 1
  fi
  if [[ "$code" -ne 0 ]]; then
    echo "build-npm: ldd of the packed binary exited with $code" >&2
    exit 1
  fi

  packed_version="$("$packed_binary" --version)"
  echo
  echo "Packed binary: $packed_version, $(file_size "$packed_binary") bytes, mode $(file_mode "$packed_binary")"
  if [[ "$packed_version" != "devusher $version" ]]; then
    echo "build-npm: --version of the packed binary printed \"$packed_version\", expected \"devusher $version\"" >&2
    exit 1
  fi

  echo "--check of a config whose only service has no check (expect exit 0):"
  printf '{"services":[{"name":"No check","url":"http://127.0.0.1:9","check":"none"}]}\n' \
    >"$tmp/devusher.json"
  code=0
  "$packed_binary" --check "$tmp/devusher.json" || code=$?
  if [[ "$code" -ne 0 ]]; then
    echo "build-npm: --check of the packed binary exited with $code, expected 0" >&2
    exit 1
  fi
  exit 0
fi

if [[ "$target_arch" == "$host_arch" ]]; then
  packed_version="$("$packed_binary" --version)"
elif arch -"$target_arch" /usr/bin/true 2>/dev/null; then
  packed_version="$(arch -"$target_arch" "$packed_binary" --version) (run with arch -$target_arch)"
else
  packed_version="not run, this $host_arch machine cannot run $target_arch binaries"
fi

echo
echo "Packed binary: $packed_version, $(file_size "$packed_binary") bytes, mode $(file_mode "$packed_binary")"
echo "file: $(file -b "$packed_binary")"
echo "codesign -dv:"
codesign -dv "$packed_binary" 2>&1 | sed 's/^/  /' || true
if [[ "$target_arch" == "arm64" ]]; then
  if ! codesign --verify "$packed_binary"; then
    echo "build-npm: the packed binary has no valid signature; macOS on Apple Silicon will not run it" >&2
    exit 1
  fi
elif ! codesign --verify "$packed_binary" 2>/dev/null; then
  echo "build-npm: the packed binary is not signed (Intel Macs and Rosetta run unsigned x86_64 binaries)"
fi
