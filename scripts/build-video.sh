#!/usr/bin/env bash
# Empty build directory, MSYS2 UCRT64. No downloads.
set -euo pipefail
archive="$1"
digest="$2"
[[ "$digest" =~ ^[a-fA-F0-9]{64}$ ]]
[[ -z "$(ls -A)" ]]
printf '%s  %s\n' "$digest" "$archive" | sha256sum --check -
script=$(cd "$(dirname "$0")" && pwd)
mkdir source
tar -xf "$archive" -C source --strip-components=1
prefix="$PWD/local"
source/configure --prefix="$prefix" --target-os=mingw32 --arch=x86_64 \
  --disable-debug --disable-autodetect --disable-gpl --disable-nonfree --disable-version3 \
  --disable-programs --disable-doc --disable-network --disable-everything \
  --disable-avformat --disable-avdevice --disable-avfilter --disable-swresample \
  --enable-static --disable-shared --enable-decoder=hevc --enable-swscale
make -j2
make install
gcc -O2 -shared -Wl,--no-undefined -static-libgcc -o chak-video-1.dll "$script/video.c" -I"$prefix/include" \
  -L"$prefix/lib" -lavcodec -lswscale -lavutil -lm -lbcrypt -lole32 -luuid -luser32
objdump -p chak-video-1.dll | grep 'DLL Name:'
exports=$(objdump -p chak-video-1.dll)
for symbol in video_open video_feed video_close; do
  grep -Eq "[[:space:]]$symbol$" <<<"$exports"
done
sha256sum chak-video-1.dll
