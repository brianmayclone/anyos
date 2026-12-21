# Java 25 on LXE

The x86-64 LXE tests run the [Microsoft build of OpenJDK](https://learn.microsoft.com/en-us/java/openjdk/download/)
25.0.5.1 under an unprivileged Linux user. The JDK runs from a private
`/opt/jdk` directory. Debian's default Java installation stays in place.
The image contains the unpacked runtime, compiler and configuration from
the Linux x64 archive. The repository ships neither the JDK nor any JARs.

## What the tests cover

* The runtime checks that its security configuration is readable and
  initializes the default TLS context. This probe makes no network requests.
* The JVM starts a virtual thread and a platform thread, exercises a
  direct buffer and catches a null dereference after JIT warm-up.
* The runtime writes a ZIP file, maps its header, reads the entry back
  and compares the bytes. A TCP socket exchanges 8 KiB and a length
  acknowledgement on loopback. A Java NIO selector waits for the reply.
* A JNI library creates two successive GLFW contexts and checks pixels
  after each color change. GLFW also detects a Vulkan loader and ICD.
  A software driver can satisfy this check. See the separate
  [Vulkan tests](vulkan.md) for device coverage.
* The optional LWJGL 3.4.1 test loads its own Linux native libraries from
  the class path, allocates memory with jemalloc, compiles shaders and
  checks the triangle and background colors across two frames. OpenAL
  plays a generated tone. The test measures the frequency in a half-second
  sample of the guest's AC’97 output.

These are component tests. Authentication, world loading and frame rates
in [Minecraft Java Edition](minecraft.md) require a separate interactive run.

## Reproduce

Start with an [x86-64 build](../../tests/compat/README.md) on Linux with KVM,
OVMF, a C compiler and development files for GLFW and OpenGL. Check the
download against Microsoft's SHA-256 file before unpacking. The tested
Linux x64 archive `microsoft-jdk-25.0.5.1-1-linux-x64.tar.gz` had SHA-256
`324a459d9263a8d4dfb8984ab951cf85808c3a67cfc26d015ae691dea36980c3`.

~~~sh
python3 tests/compat/java_runtime.py --jdk /path/to/unpacked-jdk \
    --lwjgl --output build/check-java
~~~

The host fetches [pinned LWJGL artifacts](../../tests/compat/lwjgl.sha256)
from Maven Central only when creating an image with `--lwjgl`. The first
boot installs Debian packages. The second boot uses a temporary snapshot
with external networking disabled. Inspect `verify.log` and, with LWJGL,
`playback.wav` in the output directory.

To repeat the same checks with a [shared GPU](glx.md), select an available
render node. Keep `--lwjgl` on both commands or omit it on both.

~~~sh
python3 tests/compat/java_runtime.py --image build/check-java/guest.img \
    --lwjgl --host-gpu nvidia --output build/check-java-gpu
~~~

The test leaves renderer selection to LXE and checks that a shared-GPU
run actually chose VirGL. The standard VGA guest reported llvmpipe and
OpenGL 4.5. The shared NVIDIA guest reported VirGL and OpenGL 4.1.
Both used Mesa 22.3.6. These runs cover the anyOS virtual GPU driver.
Physical GPU initialization requires its own test.
