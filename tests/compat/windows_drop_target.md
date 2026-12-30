# Finder to Windows file drops

Build two independent Windows targets with
`bash tests/compat/build-pe-drop-target.sh drop.exe ole.exe`.
Set MINGW_CC for a different MinGW compiler. The first program uses
DragAcceptFiles and WM_DROPFILES. The second registers only IDropTarget
and accepts a copy offered as CF_HDROP in an HGLOBAL. Check for the
“(OLE)” suffix before dragging. Registration failure exits with code 5.

Use a separate fresh offline overlay per program. Put the executable on
drive C and a synthetic file named `Bär Test.txt` in /Users/root/Documents.
Check that C:\drop-proof.txt is absent. Run `wxe setup` then
`wxe run /System/var/wxe/drive_c/drop.exe` or the corresponding ole.exe.
Open Documents in Finder, move its window below the target, then drag
the file with the left button held to an unobstructed part of the target.
Save screenshots before releasing and afterwards. Close with Alt+F4,
check the program exit and run sync from a focused terminal.

After stopping the guest, compare the entire proof on drive C with
`C:\Users\root\Documents\Bär Test.txt` followed by CRLF in UTF-16LE
without a BOM. Also check that the source is unchanged. The target only
records paths. It never opens the source. An exit of zero alone proves
only that the message loop ended normally. For a cancellation control,
press Escape while holding the mouse button on a fresh run and check that
the proof remains absent.
