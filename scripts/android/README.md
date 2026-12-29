# The Android system files of AXE

AXE runs Android apps with the system files of Android 14, compiled from the free sources of
Android (AOSP, `android-14.0.0_r75`). This folder has everything that is needed to make them again.

| File | Contents |
|---|---|
| `projects.tsv` | Every project of Android that is used, with its exact commit and its license files |
| `extras.tsv` | The few sources from other places, with version and license |
| `ffmpeg.py` | Picks the files of FFmpeg that the codec for AAC needs, after a change of its version |
| `changes.patch` | What AXE changes in these sources |
| `device/` | The build files of the product `axe_x86_64` |
| `files.txt` | The files that get into the image |
| `commands.txt` | Names of the commands of Android's shell |

Not used, and hidden while compiling: Google's Android SDK, the AAC codec of Fraunhofer, the DNG SDK
of Adobe. There are no Google apps or services in the result.

## Make them

You need an x86-64 Linux computer with bubblewrap, git, openssl, patch and Python 3.11, 16 GB of memory or
more, and about 170 GB of free space.

```sh
scripts/android/fetch.py /big/android                       # about 60 GB
scripts/android/build.sh /big/android /big/android-out      # several hours

export ANYOS_ANDROID_SOURCE=/big/android
export ANYOS_ANDROID_OUTPUT=/big/android-out/target/product/axe
cmake -B build -G Ninja && ninja -C build
```

`build.sh` signs the system with keys that it makes in `device/anyos/axe/keys` of the sources, not
with the test keys of Android, which are public.

The last step collects the files (`scripts/build_android.py`), compiles the start image, adds what
AXE brings itself (`scripts/build_axe_tree.py`) and packs everything (`scripts/pack_android.py`).
Without the two variables a build of anyOS takes the finished part, see `scripts/prebuilt.py`.

`ANYOS_ANDROID_WITHOUT=aac,aacenc,avc,hevc,amr` leaves out the codecs named there: `aac` plays, `aacenc` records.
Without this setting `avc`, `hevc` and `amr` are left out, as in the finished part that anyOS offers.

## Licenses

Most of Android is under the Apache License 2.0. The build knows the license of every part
(`axe-licenses.tsv`), and `scripts/android_licenses.py` follows that to everything inside the files.
An image has the result in `/System/share/licenses/android`: `android.txt` with the license texts,
`android-sources.txt` with all projects. The build stops if a file has no license, or if something
got in that must not, such as a tool of the build.

The build does not know when a part only includes header files of another project.
`scripts/android/headers.py` finds such projects. They are listed in `scripts/android_licenses.py`.
Run it after a change of the version of Android.

Some parts are under the GPL or LGPL. `scripts/android_sources.py FOLDER` packs their complete
sources, as they were compiled, together with this folder. The archive is offered beside the
finished part, and `android-sources.txt` names it.

## Change something

Edit the sources, compile again with `build.sh` and put the difference into `changes.patch`. The
checksum of this folder is part of the name of the finished part, so an old one is never taken.
