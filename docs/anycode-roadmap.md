# anyOS Studio: status and stages

Goal: anyOS Studio covers the daily work of a professional native IDE. It builds
anyOS apps, drivers and the kernel on anyOS itself. The tools run in LXE.

The reference is what Visual Studio 2026 documents publicly for native code,
drivers and the kernel. Sources, read on 2026-12-22:
[debugger](https://learn.microsoft.com/en-us/visualstudio/debugger/debugger-feature-tour),
[profiling](https://learn.microsoft.com/en-us/visualstudio/profiling/profiling-feature-tour),
[release notes](https://learn.microsoft.com/en-us/visualstudio/releases/2026/release-notes) (in part),
[driver development](https://learn.microsoft.com/en-us/windows-hardware/drivers/develop/) and
[editions](https://visualstudio.microsoft.com/vs/compare/). The edition table
could not be read reliably, so this list does not claim which edition has a
feature.

Status: **works** was operated in a guest. **partly** works with the gap named.
**missing** has no usable implementation. **unchecked** exists in the source but
was not operated for this list.

| Area | Feature | Status | Notes |
|---|---|---|---|
| Editing | Problems while typing, C and C++ | works | clangd in LXE |
| Editing | Suggestions with types and symbols | works | C, clangd |
| Editing | Problems and suggestions, Rust | works | rust-analyzer. Build scripts and macros only run after the first build in a session |
| Editing | Description under the pointer | works | |
| Editing | Quick actions | works | tested with the spell checker extension |
| Editing | Format document | works | tested with C++, JavaScript and the Prettier extension. A switch in the settings formats on saving. In C and C++ it asks once whether to create rules, so that the indentation of the project stays |
| Editing | Put imports in order | works | sorts them and removes those nobody uses. Tested with JavaScript |
| Editing | Changed lines | works | marks beside the lines that differ from the last commit, jumps from one to the next, takes one back. The right edge shows where changes, mistakes and matches are in the file |
| Editing | Unsaved text after a crash | works | is there again when the project is opened, also notes that were never saved |
| Tests | Compare the values of a failed test | works | a button opens the expected and the actual value side by side. Rust, GoogleTest, Go with testify, Node.js, pytest and extensions. Tested with Node.js in a VM, the others on the host with their messages |
| Editing | Hints within the code | works | names of parameters and types of variables, from the language servers. They are no part of the text and can be switched off in the View menu. Tested in a VM with Rust, C and TypeScript. Go and Java get them too, not tested yet. Python has none |
| Editing | Uses of functions and types | works | stands behind the first line, counted by the language servers without declarations. A click lists the places. It can be switched off in the View menu. Tested in a VM with C, Rust, Python and C#. In C#, they appear once the project may be loaded, which the first build allows. Go, Java and JavaScript are not tested yet. Functions without a known use show nothing |
| Editing | Code snippets | works | own ones for each language in a window of the Code menu, also made of the selected code. Tab leads through the places to fill in, the same place at several spots changes together. The blocks of language servers and extensions work the same way. Tested in a VM with C, for extensions only on the host |
| Editing | Keyboard shortcuts | works | a window of the Help menu lists the keys of all commands and changes them. Keys that another command has are taken from it after a question; menus, palette and tooltips show the new ones. Tested in a VM. Not for commands of extensions |
| Editing | Pinned tabs, closing several tabs | works | a context menu on the tabs. Pinned ones stand first, stay in view and stay open, also after a restart. Unsaved texts are asked for one by one. Tested in a VM |
| Editing | Block headings stay in view | works | while scrolling, the first lines of the class, function and loop around the text stay at the top. A click goes there, the View menu switches it off. Tested with C++ in a VM |
| Editing | Growing selection, text size, folding everything, reopening closed tabs | works | all in the menus. The size also changes with Ctrl and the mouse wheel |
| Editing | Characters outside ASCII | works | umlauts typed in a guest. Wide characters count as one column |
| Editing | Tabs, indenting selected lines, word moves, undo per word | works | files that indent with tabs keep them |
| Editing | Move, copy, delete and comment out lines | works | Alt+Up, Alt+Down, Ctrl+D, Ctrl+Shift+L, Ctrl+/, for all selected lines, each undone in one step |
| Editing | Marks every place of the name under the text cursor | works | by its spelling, not by its meaning |
| Editing | Several text cursors, column selection | works | Alt+click adds one, Alt+drag selects columns; Alt+Shift with the arrows, the period or the comma adds them above, below, at the next or at all places with the same text. Writing, deleting, copying, pasting and suggestions work at all of them. The commands for whole lines only use the main one. Tested in a VM |
| Editing | The same file twice, side by side | works | both views can be edited and always show the same text. Undo, breakpoints, mistakes, saving and the commands of the menus work in both. Suggestions only come up in the left one, and commands like Go to Definition go on there. Databases and notebooks only show their text on the right. Tested in a VM |
| Editing | Find and replace in the open file | works | upper and lower case, whole words, regular expressions with `$1` in the new text. A match stays within a line |
| Editing | Find and replace in all files | works | in the background, with unsaved text. Leaves out files that tools have made. Regular expressions as in the open file. No undo for files that are not open |
| Navigation | Go to definition, across files | works | |
| Navigation | Go to implementation | works | Alt+F12. Tested with Java |
| Navigation | Back and forward between places | works | Alt+Left, Alt+Right and two buttons above the text |
| Editor | Word wrap, visible spaces and tabs | works | View menu. The rest of a long line stands below its text |
| Editor | `.editorconfig` | works | indentation, line endings, spaces at the end of lines and the last line. The rules for saving do not apply to automatic saving |
| Editor | Bookmarks and open tasks | works | bookmarks stay with their text and belong to a project. "Show Open Tasks" finds TODO, FIXME, HACK and XXX |
| Editor | Colours by meaning | works | types, functions and constants as the language server knows them. Tested with C++ and Java in a VM |
| Editor | Definition inside the text | works | "Show Definition Here" opens a card below the line, read only |
| Editor | Parameters of a function while typing | works | the parameter at the caret is highlighted, functions of the same name are counted and a click on the number shows the next one. Ctrl+Shift+Space opens it, Escape closes it. Needs a language server. Only in the left editor of a split view. Tested with C and Java in a VM |
| Navigation | Callers of a function, family of a class | works | Alt+Shift+F12 shows who calls the function at the caret, step by step, and also what it calls. Several calls in one function are visited one after the other. "Show Type Hierarchy" shows derived and base types, with classes of Java libraries. It depends on the language server: for C and C++ only callers and types, because clangd of Debian 12 does not know the other direction. Tested with C++ and Java in a VM |
| Navigation | Find all references | works | results use the search panel |
| Navigation | Find a symbol in the project | works | Ctrl+T. Needs an open source file, whose language service knows the symbols |
| Refactoring | Rename across files | works | open files stay undoable, others are written |
| Projects | Build a Cargo project in LXE | works | saves changed files first |
| Projects | CMake, Make and single C files in LXE | works | CMake sets itself up. Debug and Release apply to CMake, Cargo, single files and the templates for apps, drivers and kernels. Any other Makefile decides itself |
| Projects | Node.js app with windows of anyOS | works | runs with the Node.js that comes with anyOS, nothing has to be installed. No debugger, as this Node.js has none |
| Projects | Node.js in LXE | works | anyOS Studio installs Node.js, `npm install` and scripts run |
| Projects | Packages of Rust and Node.js projects | works | search crates.io and npm, add, update and remove. The rest of a Cargo.toml stays as it is. Choosing the member of a workspace is unchecked |
| Projects | Choose the program to run and its arguments | works | the same for running and debugging, kept for the next start |
| Projects | New anyOS app from a template | works | a window with a form. Run builds the app and starts it, a click on a control of the form leads to its code. Node.js apps are unchecked. Build > Install App on This Computer builds the app and puts it beside the others, replaces an older version of it and never another app. Settings removes it. Only for Rust; an account without the right to change `/Applications` and a full disk are untested |
| Projects | Create, rename and delete files in the explorer | works | open files follow a new name. Deleted files are not kept anywhere |
| Projects | New program in C, C++ or Rust | works | a small program for the Linux environment with a test. C and C++ use CMake. When tools are missing, anyOS Studio offers them and builds the new project once they are there |
| Projects | New driver | works | Run builds the driver, starts it in a small virtual machine and shows its output. The template drives a PCI training device there: registers, interrupt and memory transfers. Stop unloads it and reports what is left. Loading into the running system is offered only where the host of a virtual machine allows it |
| Projects | Install an own driver | works | Build > Drivers on This Computer. An administrator allows it, the driver starts with the next start. After a crash the next start leaves it out. Tested in virtual machines, not yet on a real computer. See [own drivers](externe-treiber.md) |
| Projects | New anyOS kernel | works | the first build loads the sources of the running kernel, about 3 minutes in a virtual machine. Run starts the own kernel in a small virtual machine and shows its output. There is no command that installs it |
| Extensions | Find, install and remove | works | from Open VSX or a `.vsix` file. The file dialog is unchecked. See [extensions](anycode-extensions.md) |
| Extensions | Languages, formatters, checks, commands, messages, settings, snippets | works | seven extensions tested on a host, Prettier, Pyrefly and Code Spell Checker in anyOS Studio |
| Extensions | Colour themes and grammars | works | tested with Dracula and the JavaScript grammar. Colours only, no italic or bold text |
| Extensions | Debuggers | works | tested with Python Debugger and JavaScript Debugger. The program of a Python session runs in the terminal and takes input |
| Extensions | Side views | works | tested with Code Spell Checker. No tooltips, no drag and drop |
| Extensions | Terminals | works | tested with an own extension and Python Debugger |
| Extensions | Tests | works | tested with an own extension: list, runs, stopping, messages, coverage. Debugging through an extension and extensions of the catalogue are untested |
| Extensions | Web views | works | tested with Git Graph, VS Code Pets and an own extension, as tabs, beside the text and in the side bar. Pages have no access to the network. Markdown Preview Enhanced follows the text while typing; formulas are set wrongly and Mermaid diagrams fail, both wait for the web engine |
| Extensions | Custom editors | works | tested with Hex Editor and an own extension: opening, changes, undo, saving, another name, restoring after a crash |
| Extensions | Comparing texts | works | tested with an own extension that proposes a change and has it accepted. At most 5000 rows are shown |
| Extensions | Settings | works | a form with search, checks and a way back to the default, tested with Markdown Preview Enhanced (90 settings). Only the settings of the user, those of a project are edited as a file |
| Extensions | Assistants | partly | Claude Code and Codex install, start and open the page of their maker to sign in. Signing in and working with them are untested |
| Terminal | Shells of anyOS and LXE | works | several at once, colours, history, copy and paste. Ctrl+C ends the running program, Ctrl+Z pauses it in Linux. Full-screen programs and the light theme are unchecked |
| Tool setup | See which tools exist | works | |
| Forms | Visual designer for anyOS apps in Rust and Node.js | yes | real controls, anchoring, guides, several controls at once, alignment, toolbox, properties and events, trying the form out; see [anycode-designer.md](anycode-designer.md). Tested in a VM with a Rust app; the Node.js form only with host tests |
| Forms | Designer for GTK 4 windows in C, C++ and Rust | works | GtkBuilder files, widgets by dragging, properties, events with a jump to the function, opening the window with GTK; see [anycode-designer.md](anycode-designer.md). Building, running and a breakpoint in a function tested in a VM |
| Forms | Designer for Windows Forms in C# | works | reads and changes the `.Designer.cs` files of existing projects, template for new ones; see [anycode-designer.md](anycode-designer.md). Building with the .NET SDK in WXE tested in a VM. The programs cannot be started yet, WXE lacks the text functions of GDI+ |
| Tool setup | Install tools from anyOS Studio | partly | building or debugging offers what is missing. C and C++ as well as Rust installed as administrator, a download cancelled. A missing network is named at once, a full disk and a refused permission as well; a complete installation as a standard account is untested. On a clean exFAT guest as root, Studio installed LXE, GCC and `libc6-dev` and built an anyOS App twice ([#2795](https://github.com/brianmayclone/anyos/issues/2795)). |
| Tool setup | Sources matching the running system | partly | the kernel names its commit (`/System/bin/uname -v`). A driver project gets the interface that anyOS brings along for its kernel, so it needs neither network nor Git, and own kernels work too. Without that file the first build fetches exactly this commit and says so when it is not published. An app project loads the libraries of the same commit, about 2 MB, a kernel project the kernel with its drivers |
| Debugger | Breakpoints with conditions, stepping, pause, restart | works | C, C++ and Rust in LXE. Breakpoints belong to a project and are kept |
| Debugger | Call stack, threads, variables, change values, watches | works | strings and lists of C++ and Rust are readable |
| Debugger | Registers, instructions, memory, GDB console | works | |
| Debugger | 32-bit programs | works | tested with GDB through `dbgserver`, not from the window of anyOS Studio |
| Debugger | Attach to a running program of the project, value under the pointer | works | detaching lets the program run on |
| Debugger | Values behind the lines | works | simple values of the shown function, from its head to the line where it stopped. A line that is edited loses its values. Tested with C and Java in a VM |
| Debugger | Breakpoints that count or write a message | works | "Edit Breakpoint..." in the Debug menu or at the breakpoint. It stops from a chosen pass on, or writes a message with values in braces to the output and goes on. Tested in a VM with C, Python, Java and Node.js; C#, drivers and the kernel are unchecked. In Java one breakpoint cannot both count and write a message. If a debugger lacks this, the list says so |
| Debugger | Stop at a function, go on at another line | works | "Break at Function..." takes the name of a function. "Continue from Cursor Line" skips or repeats lines of the same function. Tested in a VM with C++; stopping at functions of Java and Python only on a PC |
| Debugger | Stop when a variable changes | works | "Stop When It Changes" in the menu of a variable, up to four at once. C and C++ stop behind the change and show both values, Java stops right before it and only for fields. Tested with C++ and Java in a VM, with Rust only on a PC. Node.js has nothing like it |
| Debugger | Stop at every exception | works | also at those the program catches. A switch in the list of breakpoints, tested with C++, Java and Node.js in a VM |
| Debugger | Crash dumps | works | for drivers and kernels. The test machine keeps its state in a crash, Debug > Examine Last Crash shows variables, callers and memory as they were. Not yet for programs. Tested on AMD-V |
| Debugger | Native anyOS programs | works | apps made from the template: breakpoints, steps, variables. Functions inside the system libraries have no names |
| Debugger | Drivers in a test VM | works | breakpoints from the first line of the driver, steps, variables, names of kernel functions, stop at the faulty line of a crash. Tested on AMD-V |
| Debugger | Kernel in a test VM | works | breakpoints, steps, variables, watches and the call stack down to the first instruction. After a panic it shows the line that caused it. Breakpoints with conditions, also in Release builds. Where the compiler left no code for a line, the list says at which line the breakpoint stops; a condition with a variable that is already gone cannot be checked, and the stop says so. Tested on AMD-V |
| Debugger | Node.js in LXE | works | own debugger, nothing has to be installed for it. It follows the scripts of npm and all programs they start. Breakpoints with conditions, steps, variables, expressions and uncaught exceptions. TypeScript that was translated with source maps is only tested on the host. After an exception at the top level of an ES module it stops just before the end, with the place and the callers, but without variables. Without a script in package.json the open file is started. Worker threads appear as threads of their own |
| Profiling | Processor time, memory, system calls | works | records one program from its start: functions with their own time and with calls, a call tree, a chart of the load whose parts can be examined, count and duration of the system calls. The timeline has a row for every thread and one below it for its system calls. Calls that never returned are red. When a program makes very many short calls, they are kept together, so the long ones are not lost. Tested with C in LXE and a native app. Release builds of Cargo and CMake projects may show incomplete call chains. x86-64 only. Memory has a row on the time axis, looked at every 10 ms. Recordings can be saved with the names of their functions and opened without the project. Time in the shared libraries of anyOS is shown per library, without the functions inside. |
| Profiling | Memory by function | works | Debug > Record Memory counts every request of a Linux program: how much each line has asked for, how often, who called it and what was never freed. A double click goes to the line. Stopping the program keeps the numbers. Tested with C++ and Rust in LXE. Needs a program that uses the memory functions of the C library, so not Go. Not yet for native apps |
| Profiling | Drivers and the kernel | works | the test machine records from outside, so the driver runs unchanged: functions and call tree of the driver and the kernel, and every register access, interrupt, message and mistake with its time and source line, also on the timeline with one row for every processor. Samples are one millisecond apart. Events cover the training device only. |
| Testing | Test list and run | works | Rust tests with modules, documentation examples and CTest. One test, a folder, all or only the failed ones, also in the debugger. Workspaces with several members are untested |
| Testing | Tests of Node.js | works | tests that use `node:test` appear by themselves, with suites and tests within tests. All, one or only some of them run, also in the debugger. Other runners need their extension. Tests in TypeScript run without being translated |
| Testing | Coverage | works | marks reached and missed lines in the editor, share of every file. Rust needs `lxe toolchain install coverage`, C and C++ use `gcov`. Node.js needs nothing else |
| .NET | C# programs in LXE | works | anyOS Studio installs the .NET SDK, the language server and a debugger. Template, suggestions, explanations, definitions, problems while typing, build, run and clean. The debugger has breakpoints, steps, variables, expressions, pause and uncaught exceptions. Tested in a VM with a small program. No tests in the test view, large solutions are unchecked |
| .NET | C# programs for Windows | works | built with a .NET SDK installed in WXE. Errors of the compiler appear under Problems and in the editor. No suggestions, no debugger |
| Python | Programs in LXE | works | anyOS Studio installs Python, a language server, a debugger and pytest from Debian. Templates for a program and a web service with Flask. Suggestions, mistakes while typing, formatting, run, breakpoints, steps, variables, tests one by one or together, also in the debugger. Packages of `requirements.txt` or `pyproject.toml` go into `.venv` of the project, after a question if the project was only opened. No coverage |
| Python | Notebooks | works | opens and saves `.ipynb` files of format 4. Cells run in Python in LXE and show text, tables, charts and errors. Questions of a program, stop, restart, suggestions from the running values, text cells in Markdown. The tools, with pandas and Matplotlib, come from Debian. Template with a table and a chart. No interactive widgets, no debugger and no undo for deleted cells. Tested in a VM with small notebooks |
| Python | Machine learning | works | scikit-learn from Debian. The template trains a model that reads digits, checks and saves it, and a program uses the saved model. Runs on the processor only, no graphics card. Tested in a VM |
| Data | SQLite databases | works | a database opens like any other file: its tables and columns, the rows in pages of 200, sorted by a click on a title. Values are changed in the table, rows added and deleted, and every change is saved at once. Queries with several statements, a running one can be stopped, mistakes mark their line. Tables and results are exported as CSV. Template for a Python program with a database and a test. The file has to lie in the Linux environment. No PostgreSQL, MariaDB or other servers yet. Tested in a VM |
| Python | MCP servers | works | template for a server that offers functions to AI assistants as tools, with the official Python SDK. Run opens a window in place of the assistant: it lists the tools, asks for their values, shows answers, errors and the log, and restarts the server after a change. Only servers that talk over their input and output, only tools, no resources or prompts |
| Go | Programs in LXE | works | anyOS Studio installs Go and builds its language server gopls, which takes about three minutes. Templates for a program and a web service. Suggestions, mistakes while typing, formatting, build, run, several programs in one module, modules from the internet, breakpoints, steps, variables, a stop at a panic. Tests with parts, one by one or together, also in the debugger, and coverage in the source. Debugging uses GDB, because Delve needs `ptrace`, which LXE does not have; goroutines that wait are not listed. Tested in a VM |
| Java | Programs in LXE | works | anyOS Studio installs Java 25, Maven or Gradle, the Eclipse language server and its debugger. Templates for a program and a web service. Suggestions, mistakes while typing, formatting, jumps into the sources of Java itself, build, run, breakpoints, steps, variables and watched expressions. Tests with nested classes and repeated tests, one by one or together, also in the debugger, and coverage in the source. Until a project is built for the first time, nothing of it runs and only mistakes in the syntax are found. The first build and the first test load parts of Maven or Gradle from the internet. Gradle projects may use Groovy or Kotlin for their build files and have several modules; anyOS Studio does not change their files. A Gradle wrapper is used from version 9.1 on, for older ones the installed Gradle 9.9.4 steps in, because they cannot run on Java 25. Missing: projects for Android, programs in Kotlin, and projects that ask for an older Java. Maven projects with several modules were checked outside anyOS only. Tested in a VM |
| Android | Apps in Java | partly | anyOS Studio installs Google's Android SDK after the user has read and accepted its license, and Gradle. Template for a small app with a test. Suggestions, mistakes while typing, build and unit tests work in a VM. Studio does not start the app: copy the APK to an Android device. Not there: debugging, coverage, Kotlin templates, a designer for layouts, signing of a release |
| Web | Web sites | works | template with a page, a style and a script. Run opens the page in Surf. Suggestions for elements, attributes, values and properties, and mistakes in styles, in HTML and CSS files |
| Web | Services with Node.js | works | template with a server, a page and tests. anyOS Studio installs Node.js 24 with npm, asks before it installs packages, and opens the page of a running program in Surf. Suggestions and mistakes in JavaScript come from TypeScript 7; files in TypeScript use the same service, but are unchecked. Run, breakpoints, also while it runs, and tests were checked in a VM |
| Git | Status, commit, history | works | asks once for name and email address. Projects in LXE use the Git there. Single files can be compared, staged, unstaged and discarded. Pull and push also work with servers that want a name and a password or token. anyOS Studio asks for them, keeps them in the keyring if wanted, and gives them only to that server. Signing in is tested in a VM with an own small server, not with GitHub or GitLab. "Clone Repository" copies a repository with its submodules, shows the progress and opens it. That is also tested with a public repository on GitHub. A window shows both versions of a file with conflicts side by side and the result below them, which can be edited. Keys for SSH have to be set up by hand. Open files that Git changes are loaded again unless they hold unsaved text |
| Git | Branches | works | list, switch, create. The first push of a new branch creates it on the other side. Git refuses to switch when changes would be lost, and anyOS Studio says why. Only for projects in LXE |
| Git | Comparing commits | works | a window lists the last 1000 commits of all branches with a search. It names the files that differ from the commit before, from any other commit or branch, or from the files as they are now, and shows them side by side. Only for projects in LXE. Tested in a VM |
| Git | Worktrees and submodules | works | a branch can be opened in a folder of its own beside the project, so that work on two branches goes on at the same time. Worktrees are created, opened and removed, those with changes only after a question. Submodules are loaded with one command and opened from the list of changes. Only for projects in LXE. Tested in a VM, a branch from another repository only on the host |
| Git | Who changed a line | works | stands above the text for the line of the cursor, a click opens the commit. Lines that were written since have none. Not for files with a space in their path, and only for projects in LXE. Tested in a VM |
| Git | Staging a single change | works | takes the change at the cursor into the next commit, or out of it again. The file itself stays as it is. Files that no commit has yet can only be staged whole. |
| Git | Changing the last commit, setting changes aside | works | a commit that is already published stays as it is. Set aside includes new files. Bringing changes back that conflict is unchecked. Only for projects in LXE. Tested in a VM |
| Git | Merge conflicts | works | a pull opens the first conflict. A bar above the editor keeps mine, theirs or both, then marks the file as resolved. A window shows both versions side by side with the result below them. The common older version is not shown |
| Git | Merge a branch, apply or revert a commit | works | the menu of the Git view merges a branch. The list of commits applies one to the current branch, reverts it, also a merge, or starts a branch from it. While something waits for the user, the Git view says so and offers the state before. Staged changes alone can be set aside. Tested in a VM with own repositories. Not there: staging single lines, rebasing, tags |

## Stages

1. **Language servers.** Problems, suggestions, navigation, rename.
2. **Tool setup.** Workloads for C/C++, Rust, anyOS apps, drivers and the
   kernel. anyOS Studio shows what is missing and its size, asks once and installs in
   LXE. Opening a project never installs or runs anything.
3. **Matching SDK.** A build records its commit. anyOS Studio loads exactly these
   sources, headers and symbols and verifies them. If they are not available it
   says so and does not use others.
4. **Driver path.** New project, build, load, output, unload, in a test VM.
5. **Debugger.** GDB as the front end over its remote protocol: a debug server
   for anyOS processes, then a debug port in AVM for drivers and the kernel.
6. **Tracing and profiling.** Nothing is slowed down without a recording.
7. **Daily work.** Tests with coverage, merge view, symbol search, input of all
   characters, window layout.

## Loading and unloading driver modules (stage 4)

New C drivers use `drivers/module/include/anyos_module.h`. The interface is not
stable between builds: a driver is compiled for one kernel. Modules have no
package or signature yet, so the template is for development only.

- **Closed by default.** A system call loads and unloads by name from
  `/System/Drivers/modules`. It needs UID 0, `CAP_DEVICE` and a fw_cfg entry
  that only the host of a virtual machine can set. Without it, and so on every
  real computer, it does nothing.
- **Matching kernel.** The header puts the commit into the module. The kernel
  reads the file once, checks and loads the same bytes, and refuses another
  commit. Modules from `modules.conf` stay as they are.
- **Optional `anyos_module_exit`.** Without it a module stays loaded.
- **Nothing may point into removed code.** Callbacks are recognised by their
  address in the module image: threads from registration until the kernel has
  returned from them, interrupts including a handler still running on another
  processor, devices, open files, mappings, late closes, calls in progress,
  backlight and power. New opens are refused before exit runs.
- **Leftovers.** If exit fails or something remains, the module is reported as
  defective, stays loaded and its name cannot be loaded again. Memory and
  semaphores that were not released are reported as leaks.
- **Memory.** Unmap, flush all processors, then free the frames. Addresses are
  never reused.
- **Start.** `window::prepare()` has to run when only this is switched on.
  Unloading waits for `anyos_module_init`; a failed init can be unloaded.
- **Output.** Log lines carry the module name, without a lock, because
  interrupts log too.

The kernel part is done. `tests/drivers/module_boot.py --test live` uses the QEMU
device `edu`: 30 rounds under interrupt load, an open file, a mapping, a left
thread, interrupt or DMA, leaks, failed init and exit, and a wrong or missing
commit. `--test closed` checks a system without the host's consent.

Where drivers can be loaded at any time, the lowest page of memory is not
mapped. A driver that uses a null pointer stops there, and the crash report says
so (`--test null`). Elsewhere the kernel still maps this page.

After a crash without a debugger, `avm driver` writes the call stack and the
addresses of the driver's sections. anyOS Studio finds the source lines
(`logic/names.rs`, shared with recordings) and shows the crash under Problems.
`avm kernel` does the same for kernel projects. A panic is shown with its reason
at the first line of the project, not inside Rust's libraries.
**Start Kernel (4 Processors)** starts, debugs or records a kernel with several
processors, and the debugger lists them. They take turns, so mistakes that need
two processors at the same instant do not show.

New driver projects bring `test/test.c`, a program that uses the driver's file
below `/dev`. **Run Test Program** builds both and starts them in the test
system. Failed checks appear under Problems with their line. Breakpoints in the
driver stop while the program uses it, and the program itself can be debugged in
the same session. If it crashes without a debugger, the line appears under
Problems, also when a library function failed or an `assert` did not hold.
The tests of the program, `TEST(name)` in `test/*.c`, stand in the test view,
which runs and debugs them together or one by one. `module_boot.py --test program`
runs the driver and program of the template on the real kernel.

The anyOS Studio part works in a QEMU guest: new project, sources, suggestions from
`anyos_module.h`, build, load, load again after a change, unload. Testing and
debugging start a small virtual machine with AVM (`avm driver`), so that the
computer never loads the driver itself. Nested in a QEMU guest this works.
On real hardware it has not been tried yet.
