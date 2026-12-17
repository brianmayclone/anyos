#!/usr/bin/env python3
"""Install Vulkan on fresh LXE and verify unprivileged compute and X11 presentation."""
import re
import subprocess
import time

from linux_gui import HERE, boot, check, parser, stage


def compile_tests(output, opt, anyos_compute):
    variants = [("linux_vulkan", "vktest", [])]
    if anyos_compute:
        variants.append(("linux_grid", "gridtest", ["-DTEST_GRID"]))
        variants.append(("lxe_vk_icd", "paramtest", ["-DTEST_PARAMS"]))
        variants.append(("linux_vulkan", "vkperf", ["-DTEST_PERF"]))
    for name, program, flags in variants:
        subprocess.run(["glslangValidator", "-V", HERE / f"{name}.comp", "--vn", "shader",
                        "-o", output / f"{name}_spv.h"], check=True)
        subprocess.run(["cc", "-O2", "-Wall", "-Wextra", "-I", output, *flags,
                        HERE / "linux_vulkan.c", "-lvulkan", "-o", opt / program], check=True)


def setup(args):
    def prepare(root, opt):
        compile_tests(args.output, opt, args.anyos_compute)

    disk = stage(args, prepare)
    with boot(args, disk, install=True) as guest:
        # Start directly from the Linux base shipped with anyOS.
        install = guest.command("lxe vulkan --setup", 1200)
        check(b"lxe vulkan: runtime installed" in install, "Vulkan setup failed")
    return disk


def verify(guest):
    info = guest.command("lxe vulkan", 120)
    check(b"lxe vulkan: installing" not in info, "unexpected reinstallation")
    check(b"XDG_RUNTIME_DIR is invalid" not in info, "missing private runtime directory")
    check(b"Vulkan Instance Version" in info and b"deviceName" in info,
          "missing vulkaninfo device summary")
    result = guest.command("lxe run --user /opt/vktest", 120)
    devices = re.findall(rb"LXE_VK_DEVICE type=(\d+) name=([^\r\n]+)", result)
    check(devices and f"LXE_VK_OK devices={len(devices)} words=4096".encode() in result,
          "incomplete Vulkan dispatch or readback")
    for kind, name in devices:
        check(name in info, "compute device missing from vulkaninfo")
        label = "CPU software" if kind == b"4" else f"VkPhysicalDeviceType {int(kind)}"
        print(f"PASS Vulkan compute and readback on {name.decode()} ({label})")


def verify_anyos(guest):
    native = guest.command("gpuinfo --grid", 120)
    check(b"Grid test passed words=524352 guard=ok" in native, "native grid readback failed")
    print("PASS native anyOS compute and multi-chunk readback")
    name = b"anyOS Compute (experimental)"
    info = guest.command("lxe vulkan --compute", 120)
    check(name in info and b"llvmpipe" not in info, "unexpected compute ICD")
    virtual = b"GPU backend=virgl" in native
    kind = b"3" if virtual else b"0"
    if virtual:
        check(b"PHYSICAL_DEVICE_TYPE_VIRTUAL_GPU" in info and b"0x1af4" in info,
              "missing virtual device identity")
    for test in ("vktest", "gridtest", "paramtest", "vkperf"):
        result = guest.command(f"lxe vulkan --compute /opt/{test}", 120)
        check(b"LXE_VK_DEVICE type=" + kind + b" name=" + name in result and
              b"LXE_VK_OK devices=1 words=4096" in result, "bad anyOS Vulkan dispatch")
        if test == "vkperf":
            timing = re.search(rb"LXE_VK_PERF samples=7 repeats=64 words=4096 median_ns=([1-9]\d*)", result)
            check(timing, "missing warm submission timing")
            print(f"Median latency for 4096 words: {int(timing[1]) / 1000:g} us")
        print(f"PASS anyOS Vulkan compute and readback on {test}")


def verify_unavailable(guest):
    check(b"Compute grid-u32=false" in guest.command("gpuinfo"), "unexpected grid capability")
    guest.enter("lxe vulkan --compute /opt/vktest")
    output = guest.wait(guest.done.replace(b"code=0 ", rb"code=\d+ "), 30)
    check(output.endswith(b"code=1 ") and b"no verified anyOS compute device" in output
          and b"LXE_VK_DEVICE" not in output,
          "compute selection silently fell back to another device")
    time.sleep(.65)
    print("PASS unavailable grid device reported without software fallback")


def verify_cube(guest):
    # Debian's vkcube clears the background to 20% gray (linear or sRGB).
    # Its visible area changes as the textured cube rotates. Check two frames
    # on the actual desktop, then close the application through X11.
    frame = guest.log.with_suffix(".ppm")

    def background():
        guest.send(f'screendump "{frame}"')
        data = frame.read_bytes()
        return data.count(b"\x33" * 3) + data.count(b"\x7c" * 3)

    try:
        before = background()
        guest.enter("lxe vulkan --cube")
        previous = None
        for _ in range(120):
            time.sleep(.25)
            area = background() - before
            if area > 50000:
                if previous is not None and abs(area - previous) > 500:
                    guest.screenshot("vkcube")
                    break
                previous = area
        else:
            guest.screenshot("vkcube-failed")
            raise TimeoutError(f"Vulkan swapchain did not animate, see {guest.log}")
    finally:
        frame.unlink(missing_ok=True)
    guest.key("esc")
    log = guest.wait(guest.done, 30)
    check(b"Selected GPU" in log and b"[ERROR]" not in log, "vkcube failed")
    print("PASS Vulkan swapchain on the LXE desktop")


def main():
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--compute-only", action="store_true", help="skip the X11 swapchain check")
    mode = cli.add_mutually_exclusive_group()
    mode.add_argument("--anyos-compute", action="store_true",
                      help="also require native grid dispatch and all opt-in LXE ICD tests")
    mode.add_argument("--no-anyos-compute", action="store_true",
                      help="require an explicit failure on a device without grid support")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    disk = args.image or setup(args)
    with boot(args, disk) as guest:
        if args.anyos_compute:
            verify_anyos(guest)
        elif args.no_anyos_compute:
            verify_unavailable(guest)
        # Verify the default loader again after using the per-process override.
        verify(guest)
        if not args.compute_only:
            verify_cube(guest)


if __name__ == "__main__":
    main()
