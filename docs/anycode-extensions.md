# Extensions of anyCode

anyCode runs extensions made for VS Code. Not every extension works: some need
parts that anyCode does not have yet, others are bound by their licence to
another editor.

## Use

Open the extensions view (puzzle piece). **Set Up** installs Node.js for LXE
once. Then search, install and remove there. Extensions come from
[Open VSX](https://open-vsx.org) or from a `.vsix` file.

- An extension starts when a file or command needs it.
- Extensions that run programs of a project wait until you trust it. The choice
  is kept for the folder. Building or running a project trusts it until anyCode
  is closed.
- Commands of extensions are in the command palette, their output under
  **Extensions: Show Output**, their settings under **Extensions: Settings**.
- The palette button in the extensions view chooses a colour theme. It changes
  the editor; the rest of the window keeps the look of the system. A grammar for
  a language colours its files more exactly, for example "JavaScript Language
  Basics".
- Administrators can forbid new extensions with `config/allow_user_plugins` in
  the system settings of `apps/anycode`.

An extension is a program. It runs as your Linux user and can read and change
the files of that user, also those of your projects. Trust is a question to
the extension, not a barrier against a malicious one.

## How it works

`apps/anycode/extension-host` is our own implementation of the `vscode`
interface in JavaScript. It runs in Node.js in LXE and speaks the Language
Server Protocol with anyCode over a pipe, with a few messages of our own whose
names begin with `anycode/`. anyCode treats it as another language server, so
problems, suggestions and edits of extensions stand beside the built-in ones.

| File | Task |
|---|---|
| `host.js` | loads extensions, answers anyCode |
| `api.js`, `types.js` | the `vscode` module |
| `languages.js`, `documents.js` | providers and open texts |
| `colors.js` | colour themes and grammars |
| `settings.js` | settings and their defaults |
| `catalog.js` | searches, installs and removes |

Files are in `~/.anycode` of the Linux user: `extensions/`, `settings.json` and
the pictures of the catalogue. An edit is refused if the text has changed since
the extension saw it.

Grammars run in `vscode-textmate` and `vscode-oniguruma` (MIT licence). They are
loaded with the first extension that needs them, checked against a fixed
SHA-256 and kept in `~/.anycode/engine`. Files over 20000 lines keep the simple
colouring.

## Missing

Italic and bold text of themes, icon themes, semantic colours, debug adapters, side views, terminals, test
controllers and web views. An extension that only offers these installs but
shows nothing. Progress is recorded in
[issue 2219](https://github.com/brianmayclone/anyos/issues/2219).
