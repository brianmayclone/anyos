# SPDX-License-Identifier: MIT
"""Check both Android graphics APIs in one run of the Vulkan probe (#2323)."""
import re

from run import check


def verify(output, *, broken, spawned):
    """The model offers a Windows driver, or fails to load it before the probe."""
    drivers = re.findall(rb'AXE Vulkan driver (\w+)', output)
    expected = b"lavapipe" if broken else b"venus"
    check(drivers == [expected], f"Android: expected {expected!r}, got {drivers!r}")
    renderer = re.findall(rb'GLES renderer "([^"\r\n]+)"', output)
    device = re.findall(rb'PROBE device "([^"\r\n]+)"', output)
    check(len(renderer) == len(device) == 1, "Android: missing or repeated graphics device")
    check(b"ANGLE" in renderer[0] and b"Vulkan" in renderer[0], "Android: GLES without ANGLE Vulkan")
    check(device[0] in renderer[0], "Android: GLES and Vulkan reported different devices")
    if broken:
        check(b"llvmpipe" in device[0] and re.search(rb'PROBE device "[^"\r\n]+" Vulkan [0-9.]+ type 4\b', output),
              "Android: expected a local CPU device")
    for name in (renderer[0], device[0]):
        check((b"Venus" in name) != broken, f"Android: unexpected renderer {name!r}")
    check(re.findall(rb'GLES (PASS|FAIL)\b', output) == [b"PASS"], "Android: GLES pixel check failed")
    check(re.findall(rb'PROBE (\d+) rounds,', output) == [b"20"], "Android: incomplete Vulkan run")
    check(re.findall(rb'PROBE (PASS|FAIL)\b', output) == [b"PASS"], "Android: Vulkan check failed")
    check(re.findall(rb'AXE_WINDOW_CLOSED (\d+)\s', output) == [b"0"], "Android: did not close cleanly")
    check(spawned == 0 if broken else spawned > 0, f"Android: unexpected worker count {spawned}")
    return renderer[0].decode(), device[0].decode()
