# SPDX-License-Identifier: MIT
"""Check both Android graphics APIs in one run of the Vulkan probe (#2323)."""
import re

from run import check


def verify_startup(log, *, broken):
    """A missing WXE entry point can also cause fallback before the driver is tried."""
    check(b"no export WxeGraphicsWorker" not in log, "Android: WXE lacks the graphics worker")
    started = re.search(rb"Graphics service: starts with the Windows driver C:\\anyos-test\\driver\.json\r?\n", log)
    check(started is not None, "Android: expected the test driver description")
    if broken:
        failed = log.find(b"graphics service: cannot load the driver")
        check(started.end() <= failed < log.find(b"the Windows driver does not work"),
              "Android: no driver load failure before fallback")


def verify(output, *, broken, spawned):
    """The model offers a Windows driver, or fails to load it before the probe."""
    drivers = re.findall(rb'AXE Vulkan driver (\w+)', output)
    expected = b"lavapipe" if broken else b"venus"
    check(drivers == [expected], f"Android: expected {expected!r}, got {drivers!r}")
    renderer = re.findall(rb'GLES renderer "([^"\r\n]+)"', output)
    device = re.findall(rb'PROBE device "([^"\r\n]+)"', output)
    check(len(renderer) == len(device) == 1, "Android: missing or repeated graphics device")
    check(b"ANGLE" in renderer[0] and b"Vulkan" in renderer[0], "Android: GLES without ANGLE Vulkan")
    # ANGLE removes commas inside the Vulkan name to separate renderer fields.
    check(device[0] in renderer[0] or device[0].replace(b",", b"") in renderer[0],
          "Android: GLES and Vulkan reported different devices")
    if broken:
        check(b"llvmpipe" in device[0] and re.search(rb'PROBE device "[^"\r\n]+" Vulkan [0-9.]+ type 4\b', output),
              "Android: expected a local CPU device")
    else:
        check(re.search(rb'PROBE device "[^"\r\n]+" Vulkan [0-9.]+ type 2\b', output),
              "Android: expected the model's discrete device")
    for name in (renderer[0], device[0]):
        check((b"Venus" in name) != broken, f"Android: unexpected renderer {name!r}")
    check(re.findall(rb'GLES (PASS|FAIL)\b', output) == [b"PASS"], "Android: GLES pixel check failed")
    check(re.findall(rb'PROBE (\d+) rounds,', output) == [b"20"], "Android: incomplete Vulkan run")
    check(re.findall(rb'PROBE (PASS|FAIL)\b', output) == [b"PASS"], "Android: Vulkan check failed")
    check(re.findall(rb'AXE_WINDOW_CLOSED (\d+)\s', output) == [b"0"], "Android: did not close cleanly")
    check(spawned == 0 if broken else spawned > 0, f"Android: unexpected worker count {spawned}")
    return renderer[0].decode(), device[0].decode()
