# Extensions of anyOS Studio

anyOS Studio runs extensions made for VS Code. Not every extension works: some need
parts that anyOS Studio does not have yet, others are bound by their licence to
another editor.

## Use

Open the extensions view (puzzle piece). **Set Up** installs Node.js for LXE
once. Then search, install and remove there. Extensions come from
[Open VSX](https://open-vsx.org) or from a `.vsix` file.
A ring shows how far an installation is, with everything the extension needs:
loading is the first half of each part, unpacking the second. Extensions with
many thousand files take minutes, to install and to remove.

- An extension starts when a file or command needs it.
- Extensions that run programs of a project wait until you trust it. The choice
  is kept for the folder. Building or running a project trusts it until anyOS Studio
  is closed.
- Commands of extensions are in the command palette, their output under
  **Extensions: Show Output**, their settings under **Extensions: Settings**.
- The palette button in the extensions view chooses a colour theme. It changes
  the editor; the rest of the window keeps the look of the system. A grammar for
  a language colours its files more exactly, for example "JavaScript Language
  Basics".
- A debugger of an extension starts with F5, **Run** starts without it. It uses
  the open file, or a profile of `.vscode/launch.json` in a trusted project.
  With several profiles anyOS Studio asks once; **Debug with Extension** in the
  command palette asks again. C, C++, Rust, drivers and the kernel keep the
  built-in debugger.
- Lists and trees of extensions are in the side bar under **Views of
  Extensions**, which appears with the first one. Choose the view at the top.
  Its commands are next to the title, those of a row in its context menu.
- Administrators can forbid new extensions with `config/allow_user_plugins` in
  the system settings of `apps/anycode`.

An extension is a program. It runs as your Linux user and can read and change
the files of that user, also those of your projects. Trust is a question to
the extension, not a barrier against a malicious one.

## How it works

`apps/anycode/extension-host` is our own implementation of the `vscode`
interface in JavaScript. It runs in Node.js in LXE and speaks the Language
Server Protocol with anyOS Studio over a pipe, with a few messages of our own whose
names begin with `anycode/`. anyOS Studio treats it as another language server, so
problems, suggestions and edits of extensions stand beside the built-in ones.

| File | Task |
|---|---|
| `host.js` | loads extensions, answers anyOS Studio |
| `api.js`, `types.js` | the `vscode` module |
| `languages.js`, `documents.js` | providers and open texts |
| `colors.js` | colour themes and grammars |
| `debug.js` | debuggers of extensions |
| `views.js` | side views, their menus and conditions |
| `terminals.js` | terminals |
| `tests.js` | test controllers, runs and coverage |
| `settings.js` | settings and their defaults |
| `catalog.js` | searches, installs and removes |

Files are in `~/.anycode` of the Linux user: `extensions/`, `settings.json` and
the pictures of the catalogue. An edit is refused if the text has changed since
the extension saw it.

Debuggers speak the Debug Adapter Protocol with `debug.js`. It resolves the
profile, starts the adapter and its child sessions, and sends anyOS Studio only what
the debug view shows. In anyOS Studio, `logic/debug_engine.rs` is what the window
needs from a debugger; GDB and the extensions are its two implementations. Each
start has a number, so that a late message never reaches the next session.

`views.js` keeps the entries of a view and sends all visible rows whenever
something changes. It reads only what is open, and nothing while nobody looks.

`terminals.js` keeps the terminals of extensions. anyOS Studio runs their programs
and draws them, see `ui/terminals.rs`; the host only writes a start script with
the folder and the variables, and passes text in both directions for terminals
that an extension fills itself. Terminals marked as hidden appear when they are
first shown. A debugger that asks for a terminal gets one of these.

`tests.js` finds tests only once somebody opens the test view. It sends the whole
list when something in it changes, and results in small batches. Chosen tests
reach the extension as their topmost items. Coverage counts lines, taken from
the statements that an extension reports; branches and functions are not shown.
Continuous runs, tags and the settings of a run profile are missing.

The settings of extensions are a form, see `ui/extension_settings.rs` and
`options.js`. It is built from what the extensions declare; the host checks
what is typed. Values that a form cannot show, such as objects, lead to
`settings.json`. Changes keep the comments in that file, and a file with a
mistake is never written.

Pages (web views) are drawn by libwebview inside anyOS Studio, as a tab or in the
side bar. Each page has an address of its own, `https://page<n>.invalid/`, that
no network can answer: `logic/page_files.rs` gives out files only from the
folders the extension allowed. `ui/web_page.rs` loads styles, fonts and pictures
and passes input on; `logic/page_worker.rs` runs the scripts of a page on a
thread of their own, so that a slow page never stops the window.
`ui/web_page.js` gives the page `acquireVsCodeApi`; what it posts travels to
`webviews.js` in the host, and answers come back as `message` events. Bytes are
packed as base64. The page knows the colours of the current theme as
`--vscode-…`, in the `style` attribute of `<html>` as well, where many pages
look for them. Pages have no access to the network.

An extension can also bring an editor for certain files (`customEditors`). It
is a page that belongs to a file. "Open With..." in the explorer and in the
command palette lists the editors that fit; those with the priority `default`
open on a click, and `workbench.editorAssociations` changes the choice.
`editors.js` in the host keeps the contents: as a document for text, which it
shares with the text tab of the same file, or as steps reported by the
extension for bytes. Undo, redo, saving and the question about unsaved changes
work as in text tabs. Extensions restart only when nothing in such a page is
unsaved. "Save As..." writes to another file and opens it.

`backups.js` copies unsaved changes in such editors to `~/.anycode/backups`
shortly after the last change. If anyOS Studio or the host ends without asking, the
next start with the same project offers to restore them. Text tabs of anyOS Studio
itself have no such copies.

`compare.js` shows two texts side by side (`vscode.diff`). The sides can be
files or come from an extension (`registerFileSystemProvider`,
`registerTextDocumentContentProvider`). Entries of an extension for
`editor/title` that name the scheme of the text are buttons above it, for
example to accept a proposed change.

Programs of anyOS get at most 256 bytes of arguments. For a longer address, such
as that of a sign-in, `links.js` gives the browser a local address that leads
there once. Links from a browser back into an extension (`registerUriHandler`)
do not work.

Grammars run in `vscode-textmate` and `vscode-oniguruma` (MIT licence). They are
loaded with the first extension that needs them, checked against a fixed
SHA-256 and kept in `~/.anycode/engine`. Files over 20000 lines keep the simple
colouring.

## Missing

Italic and bold text of themes, icon themes, semantic colours. In terminals: links and shell integration. In debuggers: function and
data breakpoints, log points, and the choice at which errors to stop. In side views: tooltips, badges, drag and drop, pictures from SVG files. An extension that only offers these installs but
shows nothing. Progress is recorded in
[issue 2219](https://github.com/brianmayclone/anyos/issues/2219).
