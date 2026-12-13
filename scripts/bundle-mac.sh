#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
packaging_dir="$repo_root/packaging/macos"
icon_svg="$repo_root/crates/ui-app/ui/assets/source/app.svg"
binary="$repo_root/target/release/magic-island"
app="$repo_root/target/release/bundle/Magic Island.app"
contents="$app/Contents"

version="$(awk '/^\[/ { section = $0 } section == "[workspace.package]" && /^version = / { gsub(/"/, "", $3); print $3; exit }' "$repo_root/Cargo.toml")"
if [[ -z "$version" ]]; then
    echo "workspace version not found in Cargo.toml" >&2
    exit 1
fi

cargo build --release -p magic-island --manifest-path "$repo_root/Cargo.toml"

work_dir="$(mktemp -d)"
trap 'rm -rf "$work_dir"' EXIT
iconset="$work_dir/AppIcon.iconset"
mkdir -p "$iconset"
for entry in \
    icon_16x16.png:16 icon_16x16@2x.png:32 \
    icon_32x32.png:32 icon_32x32@2x.png:64 \
    icon_128x128.png:128 icon_128x128@2x.png:256 \
    icon_256x256.png:256 icon_256x256@2x.png:512 \
    icon_512x512.png:512 icon_512x512@2x.png:1024
do
    name="${entry%%:*}"
    px="${entry##*:}"
    rsvg-convert -w "$px" -h "$px" "$icon_svg" -o "$iconset/$name"
done

rm -rf "$app"
mkdir -p "$contents/MacOS" "$contents/Resources"
cp "$binary" "$contents/MacOS/magic-island"
sed "s/__VERSION__/$version/g" "$packaging_dir/Info.plist.template" > "$contents/Info.plist"
iconutil -c icns "$iconset" -o "$contents/Resources/AppIcon.icns"

codesign --force --deep --sign - "$app"
dsym="$repo_root/target/release/magic-island.dSYM"
uuid="$(dwarfdump --uuid "$contents/MacOS/magic-island" | awk '{ print $2; exit }')"
archive="$repo_root/target/dsym/$version-$uuid.dSYM"
mkdir -p "$repo_root/target/dsym"
rm -rf "$archive"
cp -RL "$dsym" "$archive"
archived_uuid="$(dwarfdump --uuid "$archive" | awk '{ print $2; exit }')"
if [ "$archived_uuid" != "$uuid" ]; then
  echo "dSYM UUID '$archived_uuid' does not match the binary UUID '$uuid'" >&2
  exit 1
fi
echo "$app"
echo "$archive"
