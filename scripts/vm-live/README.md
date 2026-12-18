# Live test desktops

Start the read-only dashboard before launching the guests from the same
checkout and user account.

```sh
python3 scripts/vm-live/server.py
```

Open [the local dashboard](http://127.0.0.1:8792/). For a local network,
set `--bind` to the private interface address and `--allow` to its subnet.
Everyone on the allowed subnet can see published screenshots. The viewer
has no login. Set `ANYOS_VM_PREVIEW=0` for tests with private screen content
and for performance runs that must avoid capture overhead.

The compatibility harness starts publishing at login. Standalone QEMU
launchers can publish without changing their existing monitor or input
automation. Import `vm_preview` from `tests/compat`, pass the final argument
list before spawning QEMU and point the callback at the test log under
`build/<group>/<run>/`.

```python
attach = vm_preview.standalone_monitor(command)
process = subprocess.Popen(command)
attach(process, serial_log)
```

Only the test process connects to the additional private monitor. The
web service reads status files and images. Screenshots are taken while a
viewer polls the dashboard. Normal exit removes the preview immediately.
After an interrupted publisher the dashboard marks the guest stopped after
six seconds and removes stale files after two minutes on its next refresh.
