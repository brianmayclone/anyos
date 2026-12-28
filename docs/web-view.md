# Web pages inside programs of other systems

Android and Mac programs show web pages in their own windows. The service
`webview` draws those pages with the browser core that Surf uses
(`libs/libwebview`). **Work in progress (#2483): no program uses it yet,
so the image only has it with `-DANYOS_WEB_VIEW=ON`.**

| Part | Task |
|---|---|
| `libs/libwebwire` | The messages, without any input or output. `include/webwire.h` has the numbers for C |
| `libs/libwebpage` | The pages of one connection: takes messages, draws, answers |
| `system/webview` | The program: socket, shared memory, clock |

## Course of a connection

1. Whoever starts the program also starts `webview SOCKET`. A name with `@` in
   front is an abstract one, without a file. Only programs with the same starter
   may connect. The service ends with its last connection.
2. The program sends `Hello` with its version and gets `Welcome`.
3. `Open` makes a view with a size, `LoadText` gives it a page and the address
   that relative links start from.
4. The service makes the memory for the pictures. After `Memory` comes one zero
   byte with the descriptor. The memory cannot change its size. After `Resize`
   there is another one.
5. `Picture` names a finished picture and what changed in it. The service does
   not touch it until the program sends `PictureRead`.
6. `State` tells address, title, place and length of the page without being asked.

A message has a header of 16 bytes: length, kind and flags, view, task. An answer
has the task of its question. Unknown kinds are skipped, wrong contents end the
connection.

## Not there yet

Pages from the network, external scripts, text fields, dialogs and scales other
than 1000 (one pixel for each CSS pixel). A view is at most 64 MiB for its two
pictures, enough for 3840 x 2160.

## Tests

`cargo test -p libwebwire` checks the messages, `tests/browser/web_page.rs` the
pages. `tests/compat/web_view.py DISK OUTPUT` starts anyOS, with the service in its
image, and shows a page from a Linux program.
