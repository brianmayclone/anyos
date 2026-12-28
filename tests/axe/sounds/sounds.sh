#!/bin/sh
# sounds.sh FOLDER: make the files that the test plays, tones and a test picture, with ffmpeg
set -e
cd "$1"
two="-f lavfi -i sine=frequency=440:duration=6 -f lavfi -i sine=frequency=880:duration=6"
ffmpeg -v error -y $two -filter_complex amerge=2 -c:a aac -b:a 128k stereo.m4a
ffmpeg -v error -y $two -filter_complex amerge=2 -c:a aac stereo.aac
# 500 Hz in front on the left, the same half as loud behind on the right
ffmpeg -v error -y -f lavfi -i sine=frequency=500:duration=6 \
    -af "pan=5.1|c0=c0|c1=0*c0|c2=0*c0|c3=0*c0|c4=0*c0|c5=0.5*c0" -c:a aac surround.m4a
ffmpeg -v error -y -f lavfi -i testsrc2=size=640x360:rate=30:duration=6 -f lavfi -i sine=frequency=440:duration=6 \
    -c:v libx264 -pix_fmt yuv420p -c:a aac -shortest phone.mp4
