#!/usr/bin/env bash
# Run from the repository root on Debian/Ubuntu x86-64. Use an XZ-capable
# AppImage Type 2 runtime, e.g. the one built by Morse Skimmer.
set -euo pipefail
runtime=${APPIMAGE_RUNTIME:-/usr/local/bin/appimage-runtime}
test -f "$runtime" || { echo 'Set APPIMAGE_RUNTIME to a Type 2 runtime' >&2; exit 1; }
cargo build --release
exe=target/release/SimpSDRdrv
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
app=$stage/AppDir
mkdir -p "$app/usr/"{lib,bin,licenses} target/dist
cp "$exe" "$app/usr/bin/"
# Keep the host's graphics stack and C runtime together. Include the
# non-desktop SDR and wx dependencies plus the corresponding notices.
while read -r name path; do
    cp -L "$path" "$app/usr/lib/$name"
    pkg=$(dpkg-query -S "$(realpath "$path")" | head -1 | cut -d: -f1)
    cp -L "/usr/share/doc/$pkg/copyright" "$app/usr/licenses/$name.txt"
done < <(ldd "$exe" | awk '/lib(wx_|hidapi-|fftw3f|portaudio|jack|db-5|pcre2-32)/ && $2=="=>" {print $1,$3}')
cp engines/COPYING engines/vendor/cty.LICENSE engines/vendor/README.md "$app/usr/licenses/"
find engines/vendor -name LICENSE -o -name COPYING | xargs cp --parents -t "$app/usr/licenses/"
cat > "$app/AppRun" <<'RUN'
#!/bin/sh
export LD_LIBRARY_PATH="$APPDIR/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
exec "$APPDIR/usr/bin/SimpSDRdrv" "$@"
RUN
chmod 755 "$app/AppRun"
cat > "$app/SimpSDRdrv.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=SimpSDRdrv
Exec=SimpSDRdrv
Icon=SimpSDRdrv
Categories=HamRadio;Network;
Terminal=false
DESKTOP
cat > "$app/SimpSDRdrv.svg" <<'SVG'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
<rect width="64" height="64" rx="12" fill="#131f30"/>
<path d="M4 45H14L20 32L25 45L33 11L40 45L47 27L52 45H60" fill="none" stroke="#64e4c2" stroke-width="4"/>
</svg>
SVG
mksquashfs "$app" "$stage/fs" -noappend -all-root -no-exports -no-xattrs -comp xz -b 1M -Xbcj x86 -no-progress -quiet
cat "$runtime" "$stage/fs" > "$stage/SimpSDRdrv"
chmod 755 "$stage/SimpSDRdrv"
(cd "$stage" && ./SimpSDRdrv --appimage-extract usr/bin/SimpSDRdrv)
cmp "$stage/squashfs-root/usr/bin/SimpSDRdrv" "$exe"
mv "$stage/SimpSDRdrv" target/dist/SimpSDRdrv
