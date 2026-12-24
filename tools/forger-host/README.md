# forger-host

Draws the world of Forger on Linux with the world, mesher and renderer of
`apps/forger` and the CPU backend of `libs/libgl`. No guest is involved.

```sh
./build.sh --out /tmp/forger.png --yaw 0.6 --day 0.14
ANYOS_HOST_CPUS=4 ./build.sh --size 400,300 --frames 60
./check-target.sh
```

`--day` is the position in the day: 0 sunrise, 0.25 noon, 0.5 sunset and
0.75 midnight. `--frames N` redraws the view N times and prints the median.
`ANYOS_HOST_CPUS` imitates a machine with fewer cores. libgl starts one
worker less than that, up to seven.

The numbers belong to the CPU backend on this host. They show whether a
change is faster, not how fast the game runs on another machine or through
a graphics driver. `check-target.sh` compiles the game and its libraries
for anyOS.
