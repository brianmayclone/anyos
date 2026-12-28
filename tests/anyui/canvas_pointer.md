# Canvas wheel and button delivery (#2568)

An offline anyOS 0.6.7900 guest (`22acbee0c433`, 1024 × 768, 100%) ran the
same native probe with the original library and with the change based on
`9a313ca064`. Only the library changed between runs. The compositor stayed
on the guest version.

## Reproduction

Place two 260 × 200 canvases side by side. Log local coordinates and
button state in each down and up callback. On the left canvas only,
register `on_wheel` and log the signed delta and `get_mouse()`. Check
`get_mouse()` again after the callbacks finish. To queue several events,
pause the app in a key callback for 2.5 seconds and send the indicated
events during the pause. Use a free pointer and keep the wheel away from
scrollable parent controls.

| Input | Observed after the change |
| --- | --- |
| Wheel up on the left | One wheel callback, delta +1, button 0 |
| Left click at (93, 85) | Down 1 then up 0 at the same point |
| Wheel down on the right | One legacy down with button 2 |
| Queue a press, release and two opposite wheel steps on the left | Down 1 at (88, 80), up 0 at (104, 91), wheel −1 at (108, 104), wheel +1 at (127, 115). Button 0 after release and at rest |
| Queue wheel down then up on the right | Down 2 at (116, 90), down 3 at (126, 110) |
| Hold the pointer at (88, 80) on the left, move the canvas 8 pixels right and down, then scroll down | Wheel −1 at (80, 72) |
| Replace that canvas at its original position without moving the pointer, then scroll up | Wheel +1 at (88, 80) |

The original run delivered 17 callbacks. Each subscribed wheel step also
sent a press. In the first queued sequence every press and release saw
button 3 at (127, 115) and both wheel steps reported +1. The updated run
matched all 12 expected callbacks in order.

Four separate host checks exercised the callback dispatcher with a
stand-in for the canvas and window state. They covered nested captured
input, captured input inside a normal callback, removal during dispatch
and a batch followed by motion with no handler. Pointer lock was only
tested in that model. Browser button policy is separate (#2570).
