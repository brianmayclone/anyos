# Sharing text and files with a guest

## Clipboard

Copied text goes from anyOS to the guest and back. **Share the clipboard** in the settings of a machine turns this on. New Linux machines have it from the start, existing and Windows machines do not. In a profile the key is `clipboard=yes`.

The guest needs a program that knows its clipboard:

- Linux: `spice-vdagent`. Fedora Workstation brings it along and starts it by itself. Elsewhere install the package of that name.
- Windows: the SPICE guest tools. Not tested yet.

anyOS and the guest exchange text only, up to 1 MB. AVM removes control characters from text of the guest, except tabs and line ends, so that pasted text cannot give orders to a terminal.

A machine takes part only while its picture has the focus. It then learns that there is new text, and gets the text itself when the agent in the guest asks for it. The agent may ask at once, so do not share the clipboard with a guest that you do not trust.

### How it works

The machine gets a virtio console (PCI slot 11, `bin/avm/src/vm/virtio/console.rs`) with one port named `com.redhat.spice.0`. `bin/avm/src/vm/agent.rs` speaks the protocol of the SPICE agent there. Everything from the guest has a limit, and the tests feed both parts broken messages. AVM and its manager pass the text through two slots behind the picture in their shared memory (`bin/avm/src/clipboard.rs`).

## Files

Drag files from Finder onto the picture of the machine, or use the button in the window header. After a confirmation the guest finds copies of them on a DVD with the name AVM FILES. This needs no program in the guest. Up to 10 files with 128 MB in total fit. The guest cannot change the originals.

A DVD that the guest still uses is not replaced. Eject it in the guest first.

## Checks

26 December 2026, anyOS 0.5 in a virtual machine:

| Guest | Clipboard | Files |
| --- | --- | --- |
| Fedora 45 Workstation (Wayland, spice-vdagent 0.23.0) | Single lines and 5000 lines (24 kB) in both directions, checksum equal | The desktop mounts the DVD by itself, content right |
| Windows Server 2022 Evaluation | Not tested | Explorer shows the DVD, Notepad opens the file |
