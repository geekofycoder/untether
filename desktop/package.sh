#!/bin/sh
# Makes the three downloads in dist/ on a Mac with cargo-zigbuild and mingw-w64. scrcpy's official builds are in tools/: scrcpy (Mac), linux, windows.
set -e
cd "$(dirname "$0")"
export RUSTFLAGS="--remap-path-prefix $HOME=/build --remap-path-prefix $PWD=/untether" COPYFILE_DISABLE=1
./package-mac.sh
cargo zigbuild --release --target x86_64-unknown-linux-gnu.2.31
cargo build --release --target x86_64-pc-windows-gnu
rm -rf dist/work dist/*.zip dist/*.tar.gz
for os in linux windows; do
  d=dist/work/$os/Untether; mkdir -p $d
  cp -R tools/$os $d/scrcpy; cp NOTICE.md $d/; cp help/$os.txt $d/START-HERE.txt
done
cp target/x86_64-unknown-linux-gnu/release/untether dist/work/linux/Untether/
cp target/x86_64-pc-windows-gnu/release/untether.exe dist/work/windows/Untether/Untether.exe
chmod +x dist/work/linux/Untether/scrcpy/adb dist/work/linux/Untether/scrcpy/scrcpy
tar --no-xattrs --no-mac-metadata --uid 0 --gid 0 --uname root --gname root -czf dist/Untether-Linux.tar.gz -C dist/work/linux Untether
(cd dist/work/windows && zip -qrX ../../Untether-Windows.zip Untether)
ditto -c -k --norsrc --keepParent dist/Untether.app dist/Untether-Mac.zip
(cd dist && shasum -a 256 *.zip *.tar.gz > SHA256SUMS.txt)
