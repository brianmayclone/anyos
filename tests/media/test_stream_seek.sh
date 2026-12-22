#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
# Requires the anyOS FFmpeg archive build plus a host ffmpeg with libx264.
set -euo pipefail
cd "$(dirname "$0")/../.."
d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
v=${ANYOS_VIDEO_BUILD:-build/video}
flags=(-t 8 -movflags empty_moov+default_base_moof+frag_keyframe -frag_duration 2000000)
ffmpeg -v error -f lavfi -i testsrc2=s=320x180:r=25 -c:v libx264 -bf 0 -g 50 "${flags[@]}" "$d/video.mp4"
ffmpeg -v error -f lavfi -i sine=sample_rate=48000 -c:a aac "${flags[@]}" "$d/audio.mp4"
cc -Ilibs/libvideo -I"$v/objects" -I"$v/ffmpeg-8.1.4" tests/media/stream_seek.c libs/libvideo/ffmpeg.c \
    "$v"/objects/{libavformat/libavformat,libavcodec/libavcodec,libswscale/libswscale,libswresample/libswresample,libavutil/libavutil}.a -lm -o "$d/stream_seek"
"$d/stream_seek" "$d/video.mp4" "$d/audio.mp4"
