//! Language Server Protocol client without any I/O. The host feeds received
//! bytes in and drains `outgoing`, so the protocol can be tested on its own.
//!
//! Columns are UTF-8 bytes, as in the editor. Servers that insist on UTF-16
//! are converted with the text of the open document.
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use anyos_std::json::Value;
use super::text_change;

#[path = "lsp/hints.rs"]
mod hints;
#[path = "lsp/names.rs"]
mod names;
#[path = "lsp/python.rs"]
mod python;
#[path = "lsp/relatives.rs"]
pub mod relatives;
#[path = "lsp/uses.rs"]
pub mod uses;

const REPEATS: u32 = 10;
const MAX_MESSAGE: usize = 64 * 1024 * 1024;

/// Splits the byte stream into messages. Launchers may print a line before
/// the server starts, so everything ahead of a header is skipped.
#[derive(Default)]
pub struct Framer {
    buf: Vec<u8>,
}

impl Framer {
    pub fn push(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
    }

    pub fn next(&mut self) -> Option<String> {
        const NAME: &[u8] = b"Content-Length:";
        loop {
            let Some(at) = find(&self.buf, NAME) else {
                // Keep a possibly split header name.
                let keep = self.buf.len().min(NAME.len() - 1);
                self.buf.drain(..self.buf.len() - keep);
                return None;
            };
            self.buf.drain(..at);
            let end = find(&self.buf, b"\r\n\r\n")?;
            let length = self.buf[NAME.len()..end]
                .split(|b| *b == b'\r')
                .next()
                .and_then(|v| core::str::from_utf8(v).ok())
                .and_then(|v| v.trim().parse::<usize>().ok())
                .filter(|n| *n <= MAX_MESSAGE);
            let Some(length) = length else {
                self.buf.drain(..NAME.len());
                continue;
            };
            let body = end + 4;
            if self.buf.len() < body + length {
                return None;
            }
            let text = String::from_utf8_lossy(&self.buf[body..body + length]).into_owned();
            self.buf.drain(..body + length);
            return Some(text);
        }
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Position {
    pub line: u32,
    pub column: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Range {
    pub start: Position,
    pub end: Position,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Location {
    pub path: String,
    pub range: Range,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextEdit {
    pub range: Range,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileEdit {
    pub path: String,
    pub edits: Vec<TextEdit>,
    /// How the columns count. Bytes, unless the text was not known here.
    pub columns: Columns,
}

impl FileEdit {
    /// The text of the file with these edits.
    pub fn apply(&self, text: &str) -> String {
        if self.columns == Columns::Bytes {
            return apply(text, &self.edits);
        }
        let lines: Vec<&str> = text.split('\n').collect();
        let mut edits = self.edits.clone();
        for at in edits.iter_mut().flat_map(|e| [&mut e.range.start, &mut e.range.end]) {
            if let Some(line) = lines.get(at.line as usize) {
                at.column = self.columns.to_bytes(line, at.column);
            }
        }
        apply(text, &edits)
    }
}

#[derive(Clone, Debug)]
pub struct Completion {
    pub label: String,
    /// CompletionItemKind of the protocol
    pub kind: u32,
    pub detail: String,
    pub filter: String,
    pub sort: String,
    pub insert: String,
    /// Replaces this range. Without one the word before the cursor.
    pub range: Option<Range>,
    /// The text has places to fill in, see `snippets`.
    pub snippet: bool,
    /// Further changes, such as a missing import.
    pub extra: Vec<TextEdit>,
}

#[derive(Clone, Debug)]
pub struct Problem {
    pub range: Range,
    /// 1 error, 2 warning, 3 information, 4 hint
    pub severity: u32,
    pub message: String,
    pub code: String,
    pub source: String,
}

#[derive(Clone, Debug)]
pub struct Symbol {
    pub name: String,
    pub kind: u32,
    pub location: Location,
}

#[derive(Clone, Debug)]
pub struct Action {
    pub title: String,
    pub edits: Vec<FileEdit>,
    command: Option<Value>,
    /// Unresolved actions are completed by the server when chosen.
    raw: Option<Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Signature {
    pub label: String,
    /// Where the parameter at the caret stands in the label.
    pub active: Option<(usize, usize)>,
    /// The first line about the parameter, or else about the function.
    pub about: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Completion,
    Hover,
    Definition,
    Implementation,
    References,
    Rename,
    Signature,
    Format,
    Actions,
    /// The action that puts the imports of a file in order.
    Imports,
    ResolveAction,
    WorkspaceSymbols,
    Command,
    /// The problems of a file, for servers that do not tell them unasked.
    Problems,
    /// What the names in a file stand for.
    Names,
    /// Names of parameters and types within the text.
    Hints,
    /// The functions and types of a file, and the places where one is used.
    Outline,
    Uses,
    /// Something of one server only. The context holds what it was.
    Answer,
}

/// What the server of Java says about files without a project.
const NO_PROJECT: &str = "16";

/// The position a request was made for. Late answers are recognised by it.
#[derive(Clone, Debug, PartialEq)]
pub struct Context {
    pub path: String,
    pub version: u32,
    pub position: Position,
}

#[derive(Debug)]
pub enum Event {
    Ready,
    Problems { path: String, problems: Vec<Problem> },
    /// See `TextEditor::set_names`.
    Names(Context, Vec<u32>),
    /// See `TextEditor::set_hints`.
    Hints(Context, Vec<hints::Hint>),
    Completions(Context, Vec<Completion>),
    Hover(Context, String),
    /// The functions that may be called here, and which one fits best.
    Signature(Context, Vec<Signature>, usize),
    Locations(Request, Context, Vec<Location>),
    Edits(Request, Context, Vec<FileEdit>),
    Actions(Context, Vec<Action>),
    Imports(Context, Vec<Action>),
    Symbols(Vec<Symbol>),
    /// What the server is busy with, empty when done.
    /// How often the functions and types of a file are used.
    Uses(Context, Vec<uses::Use>),
    Progress(String),
    Failed(Request, String),
    /// The server wants to change files and waits for the result. `current` is
    /// false if it did not know the latest text.
    Apply { id: Value, edits: Vec<FileEdit>, current: bool },
    /// Only from the host of extensions. It waits for `Client::answer`.
    Asked { id: Value, method: String, params: Value },
    /// The project is loaded, from servers that tell it.
    Settled,
    Answered(Context, Result<Value, String>),
    /// The source of a library, which the server has to be asked for.
    Library(String, Position),
    Told { method: String, params: Value },
}

struct Document {
    path: String,
    version: u32,
    text: String,
    /// The problems of this text were asked for.
    checked: bool,
    /// Its names were asked for.
    named: bool,
    /// Its hints were asked for.
    hinted: bool,
    /// So often it may be asked for them again.
    repeats: u32,
}

struct Pending {
    id: i64,
    request: Option<Request>, // None for initialize
    context: Context,
}

pub struct Client {
    pub outgoing: Vec<u8>,
    /// How the next file to format is indented: columns, and whether by tabs.
    pub indent: (u32, bool),
    framer: Framer,
    /// Prefix of server paths in the native file system.
    mount: String,
    /// What stands before these paths in addresses, such as "/C:".
    drive: &'static str,
    /// Problems have to be asked for.
    asks_problems: bool,
    language: fn(&str) -> &'static str,
    ready: bool,
    columns: Columns,
    /// Whether it takes over single changes of a text.
    takes_parts: bool,
    lazy_actions: bool,
    /// It knows who calls a function, and the family of a type.
    calls: bool,
    families: bool,
    /// It also knows what a function calls itself.
    callees: bool,
    /// Kinds of names in the order of the server, empty if it tells none.
    names: Vec<u32>,
    /// How to ask for hints, and whether somebody wants to see them.
    hints: Option<&'static str>,
    wants_hints: bool,
    /// It can tell where something is used.
    counts: bool,
    counting: Option<uses::Counting>,
    /// Path and version of files that are done, until any text changes.
    counted_files: Vec<(String, u32)>,
    next_id: i64,
    pending: Vec<Pending>,
    documents: Vec<Document>,
    progress: Vec<(String, String)>,
    /// Passes on what is no part of the usual protocol.
    open: bool,
    /// It tells its state in messages of its own.
    tells_state: bool,
    settled: bool,
    focus: Option<(String, Position)>,
    /// Sent as soon as the server is ready.
    settings: Value,
    /// Told when the server asks for it, by the name of the section.
    sections: Value,
}

impl Client {
    /// `root` is a native path below `mount`.
    pub fn new(
        mount: &str,
        root: &str,
        language: fn(&str) -> &'static str,
        options: Value,
    ) -> Self {
        let mut client = Self {
            outgoing: Vec::new(),
            framer: Framer::default(),
            mount: String::from(mount),
            drive: if mount == super::workspace::WINDOWS { "/C:" } else { "" },
            asks_problems: false,
            indent: (4, false),
            language,
            ready: false,
            columns: Columns::Utf16,
            takes_parts: false,
            lazy_actions: false,
            calls: false,
            families: false,
            callees: false,
            names: Vec::new(),
            hints: None,
            wants_hints: false,
            counts: false,
            counting: None,
            counted_files: Vec::new(),
            next_id: 1,
            pending: Vec::new(),
            documents: Vec::new(),
            progress: Vec::new(),
            open: false,
            tells_state: false,
            settled: false,
            focus: None,
            settings: Value::Null,
            sections: Value::Null,
        };
        let uri = client.uri(root);
        let mut params = parse(
            r#"{"processId":null,"clientInfo":{"name":"anyOS Studio"},"capabilities":{
            "general":{"positionEncodings":["utf-8","utf-16"]},"offsetEncoding":["utf-8","utf-16"],
            "window":{"workDoneProgress":true},
            "workspace":{"applyEdit":false,"configuration":true,"workspaceFolders":true,
              "workspaceEdit":{"documentChanges":true},"symbol":{},"semanticTokens":{"refreshSupport":true},
              "inlayHint":{"refreshSupport":true}},
            "textDocument":{
              "synchronization":{"didSave":true},
              "publishDiagnostics":{"versionSupport":true},
              "completion":{"completionItem":{"snippetSupport":true,"insertReplaceSupport":false,
                "documentationFormat":["plaintext"]}},
              "hover":{"contentFormat":["plaintext"]},
              "signatureHelp":{"signatureInformation":{"documentationFormat":["plaintext"],
                "parameterInformation":{"labelOffsetSupport":true},"activeParameterSupport":true}},
              "definition":{"linkSupport":false},"references":{},"documentSymbol":{"hierarchicalDocumentSymbolSupport":true},"callHierarchy":{},"typeHierarchy":{},"formatting":{},
              "rename":{"prepareSupport":false},
              "inlayHint":{},
              "semanticTokens":{"requests":{"full":true},"formats":["relative"],"tokenModifiers":[],"tokenTypes":
                ["namespace","type","class","enum","interface","struct","typeParameter","parameter","variable",
                 "property","enumMember","event","function","method","macro","keyword","modifier","comment",
                 "string","number","regexp","operator","decorator"]},
              "codeAction":{"dataSupport":true,"resolveSupport":{"properties":["edit"]},
                "codeActionLiteralSupport":{"codeActionKind":{"valueSet":
                ["","quickfix","refactor","refactor.extract","refactor.inline","refactor.rewrite",
                 "source","source.organizeImports"]}}}}}}"#,
        );
        params.set("rootUri", uri.as_str().into());
        params.set(
            "workspaceFolders",
            array([object(&[("uri", uri.into()), ("name", name(root).into())])]),
        );
        if !options.is_null() {
            params.set("initializationOptions", options);
        }
        client.call("initialize", params, None, Context::none());
        client
    }

    /// For the host of extensions, which can do more than language servers.
    pub fn open(mut self) -> Self {
        self.open = true;
        self
    }

    /// For servers that read their settings only from this message.
    pub fn with_settings(mut self, settings: Value) -> Self {
        self.settings = settings;
        self
    }

    /// What the server gets to know when it asks for a section.
    pub fn with_sections(mut self, sections: Value) -> Self {
        self.sections = sections;
        self
    }

    /// For the server of Java. Its usual messages about progress are of no use
    /// to anybody else.
    pub fn telling_its_state(mut self) -> Self {
        self.tells_state = true;
        self
    }

    /// Whether the project is loaded, from servers that tell it.
    pub fn settled(&self) -> bool {
        self.settled
    }

    /// Runs a command of the server. `Event::Answered` brings the result.
    pub fn run(&mut self, command: &str, arguments: Vec<Value>) {
        let params = object(&[("command", command.into()), ("arguments", Value::Array(arguments))]);
        let context = Context { path: String::from(command), ..Context::none() };
        self.call("workspace/executeCommand", params, Some(Request::Answer), context);
    }

    /// Asks for the source behind an address of a library.
    pub fn library(&mut self, address: &str, position: Position) {
        let context = Context { path: String::from(address), position, version: 0 };
        self.call("java/classFileContents", object(&[("uri", address.into())]), Some(Request::Answer), context);
    }

    /// A file that is not open was changed.
    pub fn changed(&mut self, path: &str) {
        let change = object(&[("uri", self.uri(path).into()), ("type", 2.into())]);
        self.notify("workspace/didChangeWatchedFiles", object(&[("changes", array([change]))]));
    }

    /// For servers that count whole characters.
    pub fn counting_characters(mut self) -> Self {
        self.columns = Columns::Characters;
        self
    }

    /// For servers that tell problems only when they are asked.
    pub fn asking_for_problems(mut self) -> Self {
        self.asks_problems = true;
        self
    }

    /// Asks for the problems of one file after the other.
    fn ask_problems(&mut self) {
        if !self.asks_problems || self.pending.iter().any(|p| p.request == Some(Request::Problems)) {
            return;
        }
        if let Some(d) = self.documents.iter_mut().find(|d| !d.checked) {
            d.checked = true;
            let path = d.path.clone();
            self.ask("textDocument/diagnostic", Request::Problems, &path, Position::default(), object(&[]));
        }
    }

    /// Something changed that all files depend on.
    fn check_again(&mut self) {
        self.documents.iter_mut().for_each(|d| d.checked = false);
        self.ask_problems();
    }

    pub fn ready(&self) -> bool {
        self.ready
    }

    pub fn answer(&mut self, id: Value, result: Value) {
        self.send(object(&[("jsonrpc", "2.0".into()), ("id", id), ("result", result)]));
    }

    pub fn tell(&mut self, method: &str, params: Value) {
        self.notify(method, params);
    }

    /// Runs a command of an extension.
    pub fn execute(&mut self, command: &str) {
        let params = object(&[("command", command.into())]);
        self.call("workspace/executeCommand", params, Some(Request::Command), Context::none());
    }

    /// The file and place the user looks at.
    pub fn look(&mut self, path: &str, at: Position) {
        if self.is_open(path) && self.focus.as_ref() != Some(&(String::from(path), at)) {
            self.focus = Some((String::from(path), at));
            let selection = self.range_value(path, Range { start: at, end: at });
            let uri = self.uri(path);
            self.notify("anycode/focus", object(&[("uri", uri.into()), ("selection", selection)]));
        }
    }

    /// The file and place of a "window/showDocument".
    pub fn place(&self, params: &Value) -> Option<Location> {
        let path = self.native(params["uri"].as_str()?)?;
        let range = self.range(&path, &params["selection"]);
        Some(Location { path, range })
    }

    /// Whether an answer is outstanding, so the host can look more often.
    pub fn waiting(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn is_open(&self, path: &str) -> bool {
        self.document(path).is_some()
    }

    /// The version of an open document the server knows.
    pub fn version(&self, path: &str) -> Option<u32> {
        self.document(path).map(|d| d.version)
    }

    /// Opens the document or sends its new contents.
    pub fn sync(&mut self, path: &str, version: u32, text: &str) {
        if !self.ready || !under(path, &self.mount) {
            return;
        }
        let uri = self.uri(path);
        match self.documents.iter_mut().find(|d| d.path == path) {
            Some(d) if d.version == version => return,
            Some(d) => {
                d.version = version;
                d.checked = false;
                d.named = false;
                d.hinted = false;
                d.repeats = REPEATS;
                let old = core::mem::replace(&mut d.text, String::from(text));
                self.counted_files.clear();
                // Programs do not agree on where such a line ends.
                let plain = !old.contains('\r') && !text.contains('\r');
                let change = if self.takes_parts && plain {
                    let (start, end, part) = text_change::between(&old, text);
                    let columns = self.columns;
                    let place = |at: usize| {
                        let line = old[..at].bytes().filter(|b| *b == b'\n').count();
                        let begin = old[..at].rfind('\n').map_or(0, |i| i + 1);
                        let column = (at - begin) as u32;
                        let column = columns.from_bytes(&old[begin..], column);
                        object(&[("line", (line as u32).into()), ("character", column.into())])
                    };
                    let range = object(&[("start", place(start)), ("end", place(end))]);
                    object(&[("range", range), ("text", part.into())])
                } else {
                    object(&[("text", text.into())])
                };
                let document = object(&[("uri", uri.into()), ("version", version.into())]);
                self.notify(
                    "textDocument/didChange",
                    object(&[
                        ("textDocument", document),
                        ("contentChanges", array([change])),
                    ]),
                );
            }
            None => {
                self.documents.push(Document {
                    path: String::from(path),
                    version,
                    text: String::from(text),
                    checked: false,
                    named: false,
                    hinted: false,
                    repeats: REPEATS,
                });
                let document = object(&[
                    ("uri", uri.into()),
                    ("languageId", (self.language)(path).into()),
                    ("version", version.into()),
                    ("text", text.into()),
                ]);
                self.notify(
                    "textDocument/didOpen",
                    object(&[("textDocument", document)]),
                );
            }
        }
        self.ask_problems();
        self.ask_names();
        self.ask_hints();
    }

    pub fn saved(&mut self, path: &str) {
        if self.is_open(path) {
            let document = self.identifier(path);
            self.notify(
                "textDocument/didSave",
                object(&[("textDocument", document)]),
            );
            self.check_again();
        }
    }

    /// Closes documents that the editor no longer shows.
    pub fn retain(&mut self, open: impl Fn(&str) -> bool) {
        while let Some(i) = self.documents.iter().position(|d| !open(&d.path)) {
            let document = self.identifier(&self.documents[i].path);
            self.documents.remove(i);
            self.notify(
                "textDocument/didClose",
                object(&[("textDocument", document)]),
            );
        }
    }

    pub fn request(&mut self, request: Request, path: &str, at: Position) -> bool {
        let method = match request {
            Request::Completion => "textDocument/completion",
            Request::Hover => "textDocument/hover",
            Request::Definition => "textDocument/definition",
            Request::Implementation => "textDocument/implementation",
            Request::References => "textDocument/references",
            Request::Signature => "textDocument/signatureHelp",
            Request::Format => "textDocument/formatting",
            _ => return false,
        };
        let mut params = object(&[]);
        match request {
            Request::References => params.set(
                "context",
                object(&[("includeDeclaration", Value::Bool(false))]),
            ),
            Request::Format => params.set(
                "options",
                object(&[
                    ("tabSize", self.indent.0.into()),
                    ("insertSpaces", Value::Bool(!self.indent.1)),
                ]),
            ),
            _ => {}
        }
        self.ask(method, request, path, at, params)
    }

    pub fn rename(&mut self, path: &str, at: Position, new_name: &str) -> bool {
        let params = object(&[("newName", new_name.into())]);
        self.ask(
            "textDocument/rename",
            Request::Rename,
            path,
            at,
            params,
        )
    }

    pub fn actions(&mut self, path: &str, range: Range, problems: &[Problem]) -> bool {
        let list = problems
            .iter()
            .map(|p| {
                let mut v = object(&[
                    ("range", self.range_value(path, p.range)),
                    ("severity", p.severity.into()),
                    ("message", p.message.as_str().into()),
                    ("source", p.source.as_str().into()),
                ]);
                if !p.code.is_empty() {
                    v.set("code", p.code.as_str().into());
                }
                v
            })
            .collect::<Vec<_>>();
        let params = object(&[
            ("range", self.range_value(path, range)),
            ("context", object(&[("diagnostics", Value::Array(list))])),
        ]);
        self.ask(
            "textDocument/codeAction",
            Request::Actions,
            path,
            range.start,
            params,
        )
    }

    pub fn imports(&mut self, path: &str, range: Range) -> bool {
        let only = array(["source.organizeImports".into()]);
        let params = object(&[
            ("range", self.range_value(path, range)),
            ("context", object(&[("diagnostics", array([])), ("only", only)])),
        ]);
        self.ask("textDocument/codeAction", Request::Imports, path, range.start, params)
    }

    /// The edits of a chosen action, now or with a later `Edits` event.
    pub fn choose(&mut self, context: &Context, action: Action) -> Vec<FileEdit> {
        if action.edits.is_empty() {
            if let Some(raw) = action.raw.filter(|_| self.lazy_actions) {
                self.call(
                    "codeAction/resolve",
                    raw,
                    Some(Request::ResolveAction),
                    context.clone(),
                );
            } else if let Some(command) = action.command {
                let mut params = object(&[("command", command["command"].clone())]);
                if !command["arguments"].is_null() {
                    params.set("arguments", command["arguments"].clone());
                }
                self.call("workspace/executeCommand", params, None, context.clone());
            }
        }
        action.edits
    }

    pub fn find_symbols(&mut self, query: &str) -> bool {
        if !self.ready {
            return false;
        }
        self.call(
            "workspace/symbol",
            object(&[("query", query.into())]),
            Some(Request::WorkspaceSymbols),
            Context::none(),
        );
        true
    }

    pub fn shutdown(&mut self) {
        self.call("shutdown", Value::Null, None, Context::none());
        self.notify("exit", Value::Null);
    }

    pub fn feed(&mut self, data: &[u8]) -> Vec<Event> {
        self.framer.push(data);
        let mut events = Vec::new();
        while let Some(text) = self.framer.next() {
            if let Ok(message) = Value::parse(&text) {
                self.receive(&message, &mut events);
            }
        }
        events
    }

    fn receive(&mut self, message: &Value, events: &mut Vec<Event>) {
        match (message["method"].as_str(), message["id"].is_null()) {
            (Some(method), true) => self.notified(method, &message["params"], events),
            (Some(method), false) => {
                let params = &message["params"];
                if method == "workspace/applyEdit" {
                    let edits = self.file_edits(&params["edit"]);
                    // Our extension host names the texts its edit was made for.
                    let current = params["versions"].as_object().map_or(true, |known| {
                        known.iter().all(|(uri, version)| {
                            self.native(uri)
                                .and_then(|path| self.version(&path))
                                .map_or(true, |v| version.as_i64() == Some(v as i64))
                        })
                    });
                    events.push(Event::Apply { id: message["id"].clone(), edits, current });
                    return;
                }
                if self.open {
                    events.push(Event::Asked {
                        id: message["id"].clone(),
                        method: String::from(method),
                        params: params.clone(),
                    });
                    return;
                }
                let result = match method {
                    "workspace/configuration" => Value::Array(
                        items(&params["items"])
                            .iter()
                            .map(|item| self.sections[string(&item["section"]).as_str()].clone())
                            .collect(),
                    ),
                    "workspace/diagnostic/refresh" => {
                        self.check_again();
                        Value::Null
                    }
                    "workspace/semanticTokens/refresh" => {
                        self.documents.iter_mut().for_each(|d| d.named = false);
                        self.ask_names();
                        Value::Null
                    }
                    "workspace/inlayHint/refresh" => {
                        self.hint_again();
                        self.count_again();
                        Value::Null
                    }
                    _ => Value::Null,
                };
                self.send(object(&[
                    ("jsonrpc", "2.0".into()),
                    ("id", message["id"].clone()),
                    ("result", result),
                ]));
            }
            (None, _) => {
                let id = message["id"].as_i64();
                if let Some(i) = self.pending.iter().position(|p| Some(p.id) == id) {
                    let pending = self.pending.remove(i);
                    self.answered(pending, message, events);
                }
            }
        }
    }

    fn notified(&mut self, method: &str, params: &Value, events: &mut Vec<Event>) {
        match method {
            // Before the project is loaded, a file seems to belong to none.
            "textDocument/publishDiagnostics" if self.tells_state && !self.settled => {}
            "textDocument/publishDiagnostics" => {
                let Some(path) = params["uri"].as_str().and_then(|u| self.native(u)) else {
                    return;
                };
                let problems = self.problems(&path, &params["diagnostics"]);
                events.push(Event::Problems { path, problems });
            }
            "language/status" if self.tells_state => match params["type"].as_str() {
                Some("ServiceReady") => {
                    self.settled = true;
                    events.push(Event::Progress(String::new()));
                    events.push(Event::Settled);
                }
                Some("Starting") => events.push(Event::Progress(String::from("Loading the project"))),
                _ => {}
            },
            "$/progress" if self.tells_state => {}
            "$/progress" => {
                let token = params["token"].to_json_string();
                let value = &params["value"];
                let known = self.progress.iter().position(|p| p.0 == token);
                if value["kind"].as_str() == Some("end") {
                    if let Some(i) = known {
                        self.progress.remove(i);
                    }
                } else {
                    let title = match known {
                        Some(i) => self.progress.remove(i).1,
                        None => string(&value["title"]),
                    };
                    let percent = value["percentage"].as_i64();
                    self.progress.push((token, title.clone()));
                    let text = match percent {
                        Some(p) => format!("{} {}%", title, p),
                        None => title,
                    };
                    events.push(Event::Progress(text));
                    return;
                }
                events.push(Event::Progress(
                    self.progress
                        .last()
                        .map(|p| p.1.clone())
                        .unwrap_or_default(),
                ));
            }
            // All that Roslyn said before was without the project.
            "workspace/projectInitializationComplete" => {
                self.check_again();
                self.count_again();
            }
            _ if self.open => events.push(Event::Told {
                method: String::from(method),
                params: params.clone(),
            }),
            _ => {}
        }
    }

    fn problems(&self, path: &str, list: &Value) -> Vec<Problem> {
        items(list)
        .iter()
        // "This file belongs to no project" is no problem of the file.
        .filter(|d| !self.tells_state || d["code"].as_str() != Some(NO_PROJECT))
        .map(|d| Problem {
            range: self.problem_range(path, d),
            severity: d["severity"].as_i64().unwrap_or(1) as u32,
            message: string(&d["message"]),
            code: match &d["code"] {
                Value::Number(_) => {
                    format!("{}", d["code"].as_i64().unwrap_or(0))
                }
                other => string(other),
            },
            source: string(&d["source"]),
        })
        .collect()
    }

    fn problem_range(&self, path: &str, problem: &Value) -> Range {
        let range = &problem["range"];
        let mut place = self.range(path, range);
        if self.columns == Columns::Characters && problem["source"].as_str() == Some("pyflakes") {
            let column = |end: &str| range[end]["character"].as_i64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
            let message = problem["message"].as_str().unwrap_or("");
            let exact = self.line(path, place.start.line).and_then(|l| python::place(l, column("start"), column("end"), message));
            if let Some((start, end)) = exact {
                (place.start.column, place.end.column) = (start, end);
            }
        }
        place
    }

    /// The server had news of its own while it was working on an answer. It
    /// does not say when it is done with them.
    fn repeat_if_disturbed(&mut self, request: Request, context: &Context, error: &Value) {
        if !matches!(error["code"].as_i64(), Some(-32801 | -32802)) {
            return;
        }
        let same = |d: &&mut Document| d.path == context.path && d.version == context.version && d.repeats > 0;
        if let Some(d) = self.documents.iter_mut().find(same) {
            d.repeats -= 1;
            match request {
                Request::Names => d.named = false,
                _ => d.hinted = false,
            }
        }
    }

    fn answered(&mut self, pending: Pending, message: &Value, events: &mut Vec<Event>) {
        let Some(request) = pending.request else {
            if !self.ready && !message["result"]["capabilities"].is_null() {
                self.initialized(&message["result"]);
                events.push(Event::Ready);
            }
            return;
        };
        let error = &message["error"];
        if request == Request::Problems {
            let result = &message["result"];
            if result["kind"].as_str() == Some("full") {
                let path = pending.context.path;
                let problems = self.problems(&path, &result["items"]);
                events.push(Event::Problems { path, problems });
            }
            self.ask_problems();
            return;
        }
        if matches!(request, Request::Names | Request::Hints) {
            self.repeat_if_disturbed(request, &pending.context, error);
        }
        if request == Request::Names {
            // Without an answer the words keep their usual colours.
            if let Some(names) = self.names(&pending.context, &message["result"]).filter(|_| error.is_null()) {
                events.push(Event::Names(pending.context, names));
            }
            self.ask_names();
            return;
        }
        if request == Request::Hints {
            if let Some(hints) = self.hints(&pending.context, &message["result"]).filter(|_| error.is_null()) {
                events.push(Event::Hints(pending.context, hints));
            }
            self.ask_hints();
            return;
        }
        if matches!(request, Request::Outline | Request::Uses) {
            self.counted(request, pending.context, &message["result"], events);
            return;
        }
        if request == Request::Answer {
            let result = if error.is_null() { Ok(message["result"].clone()) } else { Err(string(&error["message"])) };
            events.push(Event::Answered(pending.context, result));
            return;
        }
        if !error.is_null() {
            events.push(Event::Failed(request, string(&error["message"])));
            return;
        }
        let result = &message["result"];
        let context = pending.context;
        let path = context.path.clone();
        events.push(match request {
            Request::Completion => {
                let list = if result.is_array() {
                    items(result)
                } else {
                    items(&result["items"])
                };
                let mut found: Vec<Completion> =
                    list.iter().map(|i| self.completion(&path, i)).collect();
                found.sort_by(|a, b| a.sort.cmp(&b.sort));
                Event::Completions(context, found)
            }
            Request::Hover => Event::Hover(context, markup(&result["contents"])),
            Request::Signature => {
                let active = result["activeSignature"].as_i64().unwrap_or(0).max(0) as usize;
                let number = result["activeParameter"].as_i64().unwrap_or(0);
                let list = items(&result["signatures"]).iter().map(|s| signature(s, number)).collect();
                Event::Signature(context, list, active)
            }
            Request::Definition | Request::Implementation | Request::References => {
                let first = if result.is_array() { &result[0] } else { result };
                if let Some(address) = first["uri"].as_str().filter(|a| request == Request::Definition && a.starts_with("jdt:")) {
                    let at = self.position("", &first["range"]["start"]);
                    events.push(Event::Library(String::from(address), at));
                    return;
                }
                let list = match result {
                    Value::Array(list) => list.iter().filter_map(|l| self.location(l)).collect(),
                    _ => self.location(result).into_iter().collect(),
                };
                Event::Locations(request, context, list)
            }
            Request::Rename => Event::Edits(request, context, self.file_edits(result)),
            Request::ResolveAction => {
                let edits = self.file_edits(&result["edit"]);
                Event::Edits(request, context, edits)
            }
            Request::Format => {
                let edits = self.text_edits(&path, result);
                let files = if edits.is_empty() {
                    Vec::new()
                } else {
                    Vec::from([FileEdit { path, edits, columns: Columns::Bytes }])
                };
                Event::Edits(request, context, files)
            }
            Request::Actions | Request::Imports => {
                let list = items(result)
                    .iter()
                    .filter(|a| a["disabled"].is_null())
                    .map(|a| {
                        // A bare command has its name where actions have an object.
                        let command = if a["command"].as_str().is_some() {
                            Some(a.clone())
                        } else {
                            Some(a["command"].clone()).filter(|c| !c.is_null())
                        };
                        Action {
                            title: string(&a["title"]),
                            edits: self.file_edits(&a["edit"]),
                            raw: (!a["data"].is_null()).then(|| a.clone()),
                            command,
                        }
                    })
                    .collect();
                if request == Request::Imports {
                    Event::Imports(context, list)
                } else {
                    Event::Actions(context, list)
                }
            }
            Request::WorkspaceSymbols => Event::Symbols(
                items(result)
                    .iter()
                    .filter_map(|s| {
                        Some(Symbol {
                            name: string(&s["name"]),
                            kind: s["kind"].as_i64().unwrap_or(0) as u32,
                            location: self.location(&s["location"])?,
                        })
                    })
                    .collect(),
            ),
            Request::Command | Request::Problems | Request::Names | Request::Hints | Request::Answer | Request::Outline
            | Request::Uses => return,
        });
    }

    fn initialized(&mut self, result: &Value) {
        let capabilities = &result["capabilities"];
        // clangd announces its choice in an older extension field.
        if capabilities["positionEncoding"].as_str() == Some("utf-8") || result["offsetEncoding"].as_str() == Some("utf-8") {
            self.columns = Columns::Bytes;
        }
        self.lazy_actions =
            capabilities["codeActionProvider"]["resolveProvider"].as_bool() == Some(true);
        let sync = &capabilities["textDocumentSync"];
        self.takes_parts = sync.as_i64().or(sync["change"].as_i64()) == Some(2);
        let offers = |name: &str| !matches!(capabilities[name], Value::Null | Value::Bool(false));
        self.calls = offers("callHierarchyProvider");
        self.families = offers("typeHierarchyProvider");
        self.counts = offers("documentSymbolProvider") && offers("referencesProvider");
        self.learn_names(&capabilities["semanticTokensProvider"]);
        // clangd had them before they became a part of the protocol.
        self.hints = [("inlayHintProvider", "textDocument/inlayHint"), ("clangdInlayHintsProvider", "clangd/inlayHints")]
            .into_iter()
            .find(|(offer, _)| offers(offer))
            .map(|(_, method)| method);
        self.callees = self.calls && relatives::tells_callees(&result["serverInfo"]);
        self.ready = true;
        self.notify("initialized", object(&[]));
        let settings = core::mem::replace(&mut self.settings, Value::Null);
        if !settings.is_null() {
            self.notify("workspace/didChangeConfiguration", object(&[("settings", settings)]));
        }
    }

    fn completion(&self, path: &str, item: &Value) -> Completion {
        let label = String::from(string(&item["label"]).trim());
        let or_label = |v: &Value| v.as_str().map_or_else(|| label.clone(), String::from);
        let edit = &item["textEdit"];
        let (insert, range) = if edit.is_null() {
            (or_label(&item["insertText"]), None)
        } else {
            let range = if edit["range"].is_null() {
                &edit["insert"]
            } else {
                &edit["range"]
            };
            (string(&edit["newText"]), Some(self.range(path, range)))
        };
        let mut detail = string(&item["detail"]);
        if detail.is_empty() {
            detail = string(&item["labelDetails"]["description"]);
        }
        Completion {
            kind: item["kind"].as_i64().unwrap_or(0) as u32,
            filter: or_label(&item["filterText"]),
            sort: or_label(&item["sortText"]),
            detail,
            insert,
            range,
            snippet: item["insertTextFormat"].as_i64() == Some(2),
            extra: self.text_edits(path, &item["additionalTextEdits"]),
            label,
        }
    }

    fn location(&self, value: &Value) -> Option<Location> {
        // LocationLink and Location
        let (uri, range) = if value["targetUri"].is_null() {
            (&value["uri"], &value["range"])
        } else {
            (&value["targetUri"], &value["targetSelectionRange"])
        };
        let path = self.native(uri.as_str()?)?;
        let range = self.range(&path, range);
        Some(Location { path, range })
    }

    fn text_edits(&self, path: &str, value: &Value) -> Vec<TextEdit> {
        items(value)
            .iter()
            .map(|e| TextEdit {
                range: self.range(path, &e["range"]),
                text: string(&e["newText"]),
            })
            .collect()
    }

    fn file_edits(&self, value: &Value) -> Vec<FileEdit> {
        let mut out = Vec::new();
        for change in items(&value["documentChanges"]) {
            let uri = change["textDocument"]["uri"].as_str();
            if let Some(path) = uri.and_then(|u| self.native(u)) {
                let edits = self.text_edits(&path, &change["edits"]);
                let columns = if self.is_open(&path) { Columns::Bytes } else { self.columns };
                out.push(FileEdit { path, edits, columns });
            }
        }
        if let Some(changes) = value["changes"].as_object().filter(|_| out.is_empty()) {
            for (uri, edits) in changes.iter() {
                if let Some(path) = self.native(uri) {
                    let edits = self.text_edits(&path, edits);
                    let columns = if self.is_open(&path) { Columns::Bytes } else { self.columns };
                    out.push(FileEdit { path, edits, columns });
                }
            }
        }
        out
    }

    fn ask(
        &mut self,
        method: &str,
        request: Request,
        path: &str,
        at: Position,
        mut params: Value,
    ) -> bool {
        let Some(version) = self.document(path).map(|d| d.version) else {
            return false;
        };
        // Only the latest question of a kind matters.
        while let Some(i) = self
            .pending
            .iter()
            .position(|p| p.request == Some(request))
        {
            let old = self.pending.remove(i);
            self.notify("$/cancelRequest", object(&[("id", old.id.into())]));
        }
        params.set("textDocument", self.identifier(path));
        if !matches!(request, Request::Format | Request::Actions | Request::Imports | Request::Problems | Request::Names | Request::Hints) {
            params.set("position", self.position_value(path, at));
        }
        let context = Context {
            path: String::from(path),
            version,
            position: at,
        };
        self.call(method, params, Some(request), context);
        true
    }

    fn call(&mut self, method: &str, params: Value, request: Option<Request>, context: Context) {
        let id = self.next_id;
        self.next_id += 1;
        self.pending.push(Pending {
            id,
            request,
            context,
        });
        let mut message = object(&[
            ("jsonrpc", "2.0".into()),
            ("id", id.into()),
            ("method", method.into()),
        ]);
        if !params.is_null() {
            message.set("params", params);
        }
        self.send(message);
    }

    fn notify(&mut self, method: &str, params: Value) {
        let mut message = object(&[("jsonrpc", "2.0".into()), ("method", method.into())]);
        if !params.is_null() {
            message.set("params", params);
        }
        self.send(message);
    }

    fn send(&mut self, message: Value) {
        let body = message.to_json_string();
        self.outgoing
            .extend_from_slice(format!("Content-Length: {}\r\n\r\n", body.len()).as_bytes());
        self.outgoing.extend_from_slice(body.as_bytes());
    }

    fn document(&self, path: &str) -> Option<&Document> {
        self.documents.iter().find(|d| d.path == path)
    }

    fn identifier(&self, path: &str) -> Value {
        object(&[("uri", self.uri(path).into())])
    }

    pub fn uri(&self, path: &str) -> String {
        let mut out = format!("file://{}", self.drive);
        for b in path.strip_prefix(&self.mount).unwrap_or(path).bytes() {
            if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
                out.push(b as char);
            } else {
                out.push_str(&format!("%{:02X}", b));
            }
        }
        out
    }

    pub fn native(&self, uri: &str) -> Option<String> {
        let path = uri.strip_prefix("file://")?;
        let mut bytes = Vec::new();
        let mut rest = path.as_bytes();
        while let Some((&b, tail)) = rest.split_first() {
            let code = (b == b'%')
                .then(|| tail.get(..2))
                .flatten()
                .and_then(|h| core::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok());
            bytes.push(code.unwrap_or(b));
            rest = if code.is_some() { &tail[2..] } else { tail };
        }
        let path = String::from_utf8(bytes).ok()?;
        // Windows does not care about the case of the letter.
        let drive = path.get(..self.drive.len())?;
        let rest = drive.eq_ignore_ascii_case(self.drive).then(|| &path[drive.len()..])?;
        Some(format!("{}{rest}", self.mount))
    }

    fn line<'a>(&'a self, path: &str, line: u32) -> Option<&'a str> {
        self.document(path)?.text.split('\n').nth(line as usize)
    }

    fn range(&self, path: &str, value: &Value) -> Range {
        Range {
            start: self.position(path, &value["start"]),
            end: self.position(path, &value["end"]),
        }
    }

    fn position(&self, path: &str, value: &Value) -> Position {
        let number = |v: &Value| v.as_i64().unwrap_or(0).clamp(0, u32::MAX as i64) as u32;
        let line = number(&value["line"]);
        let mut column = number(&value["character"]);
        if self.columns != Columns::Bytes {
            if let Some(text) = self.line(path, line) {
                column = self.columns.to_bytes(text, column);
            }
        }
        Position { line, column }
    }

    fn position_value(&self, path: &str, at: Position) -> Value {
        let mut column = at.column;
        if self.columns != Columns::Bytes {
            if let Some(text) = self.line(path, at.line) {
                column = self.columns.from_bytes(text, column);
            }
        }
        object(&[("line", at.line.into()), ("character", column.into())])
    }

    fn range_value(&self, path: &str, range: Range) -> Value {
        object(&[
            ("start", self.position_value(path, range.start)),
            ("end", self.position_value(path, range.end)),
        ])
    }
}

impl Context {
    fn none() -> Self {
        Self {
            path: String::new(),
            version: 0,
            position: Position::default(),
        }
    }
}

/// Applies edits that all refer to the original text.
pub fn apply(text: &str, edits: &[TextEdit]) -> String {
    let mut starts = Vec::from([0usize]);
    starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
    let offset = |p: Position| {
        let Some(&start) = starts.get(p.line as usize) else {
            return text.len();
        };
        let end = starts.get(p.line as usize + 1).map_or(text.len(), |e| e - 1);
        let mut at = (start + p.column as usize).min(end);
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        at
    };
    // The sort is stable, so insertions at one place keep their order.
    let mut order: Vec<(usize, usize, &str)> = edits
        .iter()
        .map(|e| (offset(e.range.start), offset(e.range.end), e.text.as_str()))
        .collect();
    order.sort_by_key(|e| (e.0, e.1));
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (start, end, new) in order {
        if start < at || end < start {
            continue; // overlapping edits are not allowed
        }
        out.push_str(&text[at..start]);
        out.push_str(new);
        at = end;
    }
    out.push_str(&text[at..]);
    out
}

/// What the columns of a server count.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Columns {
    Bytes,
    /// Units of UTF-16, as the protocol has it.
    Utf16,
    /// Whole characters, against the protocol. The server of Python does so.
    Characters,
}

impl Columns {
    fn size(self, c: char) -> u32 {
        match self {
            Self::Bytes => c.len_utf8() as u32,
            Self::Utf16 => c.len_utf16() as u32,
            Self::Characters => 1,
        }
    }

    fn to_bytes(self, text: &str, column: u32) -> u32 {
        let mut units = 0;
        for (i, c) in text.char_indices() {
            if units >= column {
                return i as u32;
            }
            units += self.size(c);
        }
        text.len() as u32
    }

    fn from_bytes(self, text: &str, column: u32) -> u32 {
        text.char_indices().take_while(|(i, _)| *i < column as usize).map(|(_, c)| self.size(c)).sum()
    }
}

/// MarkupContent, MarkedString or a list of those, as plain text.
fn markup(value: &Value) -> String {
    if let Some(list) = value.as_array() {
        let parts: Vec<String> = list.iter().map(markup).filter(|p| !p.is_empty()).collect();
        return parts.join("\n");
    }
    let text = value
        .as_str()
        .unwrap_or_else(|| value["value"].as_str().unwrap_or(""));
    let marked = value["kind"].as_str() == Some("markdown") || value.as_str().is_some();
    let mut code = value["language"].as_str().is_some();
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            code = !code;
        } else if line != "---" {
            lines.push(if marked && !code { without_marks(line) } else { String::from(line) });
        }
    }
    without_links(lines.join("\n").trim())
}

/// Whether the next star closes what one opened. That of `char *p` does not.
fn ends_stress(letters: impl Iterator<Item = char>) -> bool {
    let mut last = ' ';
    for c in letters {
        if c == '*' {
            return !last.is_whitespace();
        }
        last = c;
    }
    false
}

/// A line of Markdown as someone would read it aloud. A hint has one font.
fn without_marks(line: &str) -> String {
    let inner = line.trim_start();
    let indent = &line[..line.len() - inner.len()];
    let heading = inner.trim_start_matches('#');
    let (bullet, rest) = match inner.strip_prefix("* ").or(inner.strip_prefix("- ")) {
        Some(rest) => ("\u{2022} ", rest.trim_start()),
        None if heading.len() < inner.len() && heading.starts_with(' ') => ("", heading.trim_start()),
        None => ("", inner),
    };
    let mut out = String::from(indent) + bullet;
    let mut letters = rest.chars().peekable();
    let (mut code, mut stressed) = (false, false);
    while let Some(c) = letters.next() {
        match c {
            '`' => code = !code,
            '*' if !code && letters.peek() == Some(&'*') => {
                letters.next();
            }
            '*' if !code && stressed => stressed = false,
            '*' if !code
                && !out.ends_with(char::is_alphanumeric)
                && letters.peek().is_some_and(|n| n.is_alphanumeric())
                && ends_stress(letters.clone()) =>
            {
                stressed = true
            }
            '\\' if !code && letters.peek().is_some_and(|n| n.is_ascii_punctuation()) => out.extend(letters.next()),
            _ => out.push(c),
        }
    }
    out
}

/// Nobody can follow "[List](jdt://...)" from a hint.
fn without_links(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = ["](jdt:", "](file:"].iter().filter_map(|start| rest.find(start)).min() {
        let Some(end) = rest[at..].find(')') else { break };
        match rest[..at].rfind('[') {
            Some(open) => {
                out.push_str(&rest[..open]);
                out.push_str(&rest[open + 1..at]);
            }
            None => out.push_str(&rest[..at]),
        }
        rest = &rest[at + end + 1..];
    }
    out.push_str(rest);
    out
}

fn under(path: &str, mount: &str) -> bool {
    path.strip_prefix(mount).is_some_and(|p| p.starts_with('/'))
}

fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn signature(value: &Value, number: i64) -> Signature {
    let label = string(&value["label"]).replace('\n', " ");
    let number = value["activeParameter"].as_i64().unwrap_or(number);
    let list = items(&value["parameters"]);
    // Bytes from UTF-16, as the protocol counts.
    let byte = |units: i64| {
        let mut seen = 0;
        let found = label.char_indices().find(|(_, c)| {
            let here = seen >= units;
            seen += c.len_utf16() as i64;
            here
        });
        found.map_or(label.len(), |c| c.0)
    };
    let mut end = label.find('(').map_or(0, |at| at + 1);
    let mut active = None;
    for (index, parameter) in list.iter().enumerate() {
        let range = match parameter["label"].as_str() {
            // Equal types follow each other, so each is looked for behind the last.
            Some(text) => label[end..].find(text).map(|at| (end + at, end + at + text.len())),
            None => {
                let at = |i: usize| parameter["label"][i].as_i64().map(byte);
                at(0).zip(at(1)).filter(|r| r.0 <= r.1)
            }
        };
        end = range.map_or(end, |r| r.1);
        if index as i64 == number {
            active = range.filter(|r| r.0 < r.1);
        }
    }
    let about = |value: &Value| markup(&value["documentation"]).lines().next().map(String::from).unwrap_or_default();
    let of_parameter = usize::try_from(number).ok().and_then(|n| list.get(n)).map(about).filter(|t| !t.is_empty());
    let about = of_parameter.unwrap_or_else(|| about(value));
    Signature { label, active, about }
}

fn string(value: &Value) -> String {
    value.as_str().map(String::from).unwrap_or_default()
}

fn items(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], |v| v.as_slice())
}

fn array<const N: usize>(values: [Value; N]) -> Value {
    Value::Array(Vec::from(values))
}

pub fn object(fields: &[(&str, Value)]) -> Value {
    let mut out = Value::new_object();
    for (key, value) in fields {
        out.set(key, value.clone());
    }
    out
}

fn parse(text: &str) -> Value {
    Value::parse(text).unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parameter_at_the_caret_is_marked() {
        let of = |text: &str, n| signature(&parse(text), n);
        let c = of(r#"{"label":"add(int a, int b) -> int","parameters":[{"label":[4,9]},{"label":[11,16],"documentation":"The other\nMore"}],"documentation":"Adds"}"#, 1);
        assert_eq!(c.active.map(|r| &c.label[r.0..r.1]), Some("int b"));
        assert_eq!(c.about, "The other");
        let same = of(r#"{"label":"int(int, int)","parameters":[{"label":"int"},{"label":"int"}],"documentation":"Adds"}"#, 1);
        assert_eq!((same.active, same.about.as_str()), (Some((9, 12)), "Adds"));
        let wide = of(r#"{"label":"f(ü, b)","parameters":[{"label":[2,3]},{"label":[5,6]}],"activeParameter":1}"#, 0);
        assert_eq!(wide.active.map(|r| &wide.label[r.0..r.1]), Some("b"));
        assert_eq!(of(r#"{"label":"f()"}"#, 0).active, None);
    }


    const MOUNT: &str = "/System/var/lxe/rootfs";
    const FILE: &str = "/System/var/lxe/rootfs/home/a b/main.c";

    fn frame(body: &str) -> Vec<u8> {
        format!("Content-Length: {}\r\n\r\n{}", body.len(), body).into_bytes()
    }

    fn sent(client: &mut Client) -> Vec<Value> {
        let mut framer = Framer::default();
        framer.push(&core::mem::take(&mut client.outgoing));
        core::iter::from_fn(|| framer.next()).map(|t| parse(&t)).collect()
    }

    fn started(encoding: &str) -> Client {
        let mut c = Client::new(MOUNT, "/System/var/lxe/rootfs/home/a b", |_| "c", Value::Null);
        assert_eq!(sent(&mut c)[0]["params"]["rootUri"].as_str(), Some("file:///home/a%20b"));
        let events = c.feed(&frame(&format!(
            r#"{{"id":1,"result":{{"capabilities":{{"positionEncoding":"{encoding}"}}}}}}"#
        )));
        assert!(matches!(events[..], [Event::Ready]));
        c.sync(FILE, 1, "int ä𝄞x;\nint y;\n");
        sent(&mut c);
        c
    }

    #[test]
    fn framing_survives_noise_and_any_split() {
        let mut stream = b"lxe run: PT_INTERP ok\nContent-Length: x\r\n\r\n".to_vec();
        stream.extend(frame("{\"a\":\"\u{e4}\"}"));
        stream.extend(b"Content-Type: x\r\nContent-Length: 2\r\nX: y\r\n\r\n{}");
        for step in 1..stream.len() {
            let mut f = Framer::default();
            let mut got = Vec::new();
            for part in stream.chunks(step) {
                f.push(part);
                got.extend(core::iter::from_fn(|| f.next()));
            }
            assert_eq!(got, ["{\"a\":\"\u{e4}\"}", "{}"], "step {step}");
        }
    }

    #[test]
    fn a_server_that_can_gets_only_what_changed() {
        for (encoding, column) in [("utf-16", 7), ("utf-8", 10)] {
            let mut c = started(encoding);
            c.takes_parts = true;
            c.sync(FILE, 2, "int ä𝄞xy;\nint y;\n");
            let change = sent(&mut c).remove(0)["params"]["contentChanges"][0].clone();
            assert_eq!(change["text"].as_str(), Some("y"));
            for end in ["start", "end"] {
                assert_eq!(change["range"][end]["line"].as_i64(), Some(0));
                assert_eq!(change["range"][end]["character"].as_i64(), Some(column + 1));
            }
            c.sync(FILE, 3, "int ä𝄞xy;\ny;\n");
            let change = sent(&mut c).remove(0)["params"]["contentChanges"][0].clone();
            assert_eq!((change["range"]["start"]["line"].as_i64(), change["range"]["end"]["character"].as_i64()), (Some(1), Some(4)));
        }
    }

    #[test]
    fn python_gets_columns_in_characters() {
        let mut c = started("utf-16").counting_characters();
        c.takes_parts = true;
        c.sync(FILE, 2, "int ä𝄞xy;\nint y;\n");
        let change = sent(&mut c).remove(0)["params"]["contentChanges"][0].clone();
        assert_eq!(change["range"]["start"]["character"].as_i64(), Some(7));
        assert_eq!(c.position(FILE, &parse(r#"{"line":0,"character":6}"#)).column, 10);
    }

    #[test]
    fn a_text_with_carriage_returns_is_sent_whole() {
        let mut c = started("utf-8");
        c.takes_parts = true;
        c.sync(FILE, 2, "int x;\r\nint y;\n");
        let change = sent(&mut c).remove(0)["params"]["contentChanges"][0].clone();
        assert_eq!((change["text"].as_str(), change["range"].is_null()), (Some("int x;\r\nint y;\n"), true));
    }

    #[test]
    fn columns_are_bytes_for_both_encodings() {
        for (encoding, wire) in [("utf-16", 7), ("utf-8", 10)] {
            let mut c = started(encoding);
            assert!(c.request(Request::Hover, FILE, Position { line: 0, column: 10 }));
            let asked = &sent(&mut c)[0];
            assert_eq!(asked["params"]["position"]["character"].as_i64(), Some(wire));
            let id = asked["id"].as_i64().unwrap();
            c.request(Request::Definition, FILE, Position::default());
            let id2 = sent(&mut c)[0]["id"].as_i64().unwrap();
            let events = c.feed(&frame(&format!(
                r#"{{"id":{id2},"result":[{{"uri":"file:///home/a%20b/main.c","range":
                {{"start":{{"line":0,"character":{wire}}},"end":{{"line":0,"character":{}}}}}}}]}}"#,
                wire + 1
            )));
            let [Event::Locations(_, _, list)] = &events[..] else { panic!() };
            assert_eq!(list[0].path, FILE);
            assert_eq!((list[0].range.start.column, list[0].range.end.column), (10, 11));
            let events = c.feed(&frame(&format!(
                r#"{{"id":{id},"result":{{"contents":{{"kind":"markdown","value":"```c\nint x\n```"}}}}}}"#
            )));
            assert!(matches!(&events[..], [Event::Hover(_, t)] if t == "int x"));
        }
    }

    #[test]
    fn newer_question_cancels_the_older() {
        let mut c = started("utf-8");
        c.request(Request::Completion, FILE, Position::default());
        let first = sent(&mut c)[0]["id"].as_i64().unwrap();
        c.request(Request::Completion, FILE, Position { line: 1, column: 0 });
        let messages = sent(&mut c);
        assert_eq!(messages[0]["method"].as_str(), Some("$/cancelRequest"));
        assert_eq!(messages[0]["params"]["id"].as_i64(), Some(first));
        let late = c.feed(&frame(&format!(r#"{{"id":{first},"result":[]}}"#)));
        assert!(late.is_empty());
        assert!(c.waiting());
    }

    #[test]
    fn unopened_files_are_not_asked_about() {
        let mut c = started("utf-8");
        assert!(!c.request(Request::Hover, "/Users/x.c", Position::default()));
        c.sync("/Users/x.c", 1, "");
        assert!(!c.is_open("/Users/x.c"));
        c.retain(|_| false);
        assert_eq!(sent(&mut c)[0]["method"].as_str(), Some("textDocument/didClose"));
    }

    #[test]
    fn server_requests_get_answers() {
        let mut c = started("utf-8");
        c.feed(&frame(
            r#"{"id":"cfg","method":"workspace/configuration","params":{"items":[{},{}]}}"#,
        ));
        let reply = &sent(&mut c)[0];
        assert_eq!(reply["id"].as_str(), Some("cfg"));
        assert_eq!(reply["result"].as_array().map(|a| a.len()), Some(2));
    }

    #[test]
    fn rename_reads_both_edit_forms() {
        let edit = r#"[{"range":{"start":{"line":1,"character":4},"end":{"line":1,"character":5}},"newText":"z"}]"#;
        for result in [
            format!(r#"{{"changes":{{"file:///home/a%20b/main.c":{edit}}}}}"#),
            format!(
                r#"{{"documentChanges":[{{"textDocument":{{"uri":"file:///home/a%20b/main.c"}},"edits":{edit}}}]}}"#
            ),
        ] {
            let mut c = started("utf-8");
            c.rename(FILE, Position { line: 1, column: 4 }, "z");
            let id = sent(&mut c)[0]["id"].as_i64().unwrap();
            let events = c.feed(&frame(&format!(r#"{{"id":{id},"result":{result}}}"#)));
            let [Event::Edits(Request::Rename, _, files)] = &events[..] else { panic!() };
            assert_eq!(files[0].path, FILE);
            assert_eq!(apply("int x;\nint y;\n", &files[0].edits), "int x;\nint z;\n");
        }
    }

    #[test]
    fn edits_apply_to_the_original_text() {
        let at = |l, a, b, t: &str| TextEdit {
            range: Range {
                start: Position { line: l, column: a },
                end: Position { line: l, column: b },
            },
            text: t.into(),
        };
        assert_eq!(apply("ab\ncd", &[at(1, 0, 1, "X"), at(0, 1, 1, "1"), at(0, 1, 1, "2")]), "a12b\nXd");
        assert_eq!(apply("ab", &[at(9, 0, 0, "!"), at(0, 0, 99, "c")]), "c!");
        assert_eq!(apply("abc", &[at(0, 0, 2, "x"), at(0, 1, 3, "y")]), "xc");
    }

    #[test]
    fn windows_paths_have_a_drive() {
        const ROOT: &str = "/System/var/wxe/drive_c/Projects/a b";
        let mut c = Client::new(super::super::workspace::WINDOWS, ROOT, |_| "csharp", Value::Null);
        assert_eq!(sent(&mut c)[0]["params"]["rootUri"].as_str(), Some("file:///C:/Projects/a%20b"));
        for uri in ["file:///C:/Projects/a%20b", "file:///c%3A/Projects/a b"] {
            assert_eq!(c.native(uri).as_deref(), Some(ROOT));
        }
        assert_eq!(c.native("file:///d:/x"), None);
        assert_eq!(c.native("file:///"), None);
    }

    #[test]
    fn problems_are_asked_for_one_by_one() {
        const OTHER: &str = "/System/var/lxe/rootfs/home/a b/other.c";
        let mut c = started("utf-8").asking_for_problems();
        c.sync(OTHER, 1, "x");
        let id = |messages: &[Value]| {
            let asked: Vec<_> = messages.iter().filter(|m| m["method"].as_str() == Some("textDocument/diagnostic")).collect();
            let [one] = asked[..] else { panic!("{asked:?}") };
            assert!(one["params"]["position"].is_null());
            one["id"].as_i64().unwrap()
        };
        let first = id(&sent(&mut c));
        // The text changes while the server still thinks.
        c.sync(FILE, 2, "int z;");
        sent(&mut c);
        let answer = |id: i64, result: &str| frame(&format!(r#"{{"id":{id},"result":{result}}}"#));
        let events = c.feed(&answer(
            first,
            r#"{"kind":"full","items":[{"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":1}},"severity":1,"code":"CS1002","message":"; expected"}]}"#,
        ));
        let [Event::Problems { path, problems }] = &events[..] else { panic!() };
        assert_eq!((path.as_str(), problems[0].code.as_str()), (FILE, "CS1002"));
        let second = id(&sent(&mut c));
        assert!(c.feed(&answer(second, r#"{"kind":"unchanged"}"#)).is_empty());
        let third = id(&sent(&mut c));
        assert!(c.feed(&answer(third, r#"{"kind":"full","items":[]}"#)).len() == 1 && sent(&mut c).is_empty());
        c.feed(&frame(r#"{"method":"workspace/projectInitializationComplete"}"#));
        id(&sent(&mut c));
    }

    #[test]
    fn names_are_told_by_line() {
        let mut c = Client::new(MOUNT, "/System/var/lxe/rootfs/home/a b", |_| "c", Value::Null);
        c.feed(&frame(r#"{"id":1,"result":{"capabilities":{"semanticTokensProvider":{"full":true,"legend":{"tokenTypes":["string","class","function"]}}}}}"#));
        c.sync(FILE, 1, "int \u{e4}\u{1d11e}x;\n\nf(A);");
        let asked = |c: &mut Client| {
            let all = sent(c);
            all.iter().find(|m| m["method"].as_str() == Some("textDocument/semanticTokens/full")).map(|m| m["id"].as_i64().unwrap())
        };
        let id = asked(&mut c).unwrap();
        // Columns count UTF-16 here: the name in the first line has four units.
        let answer = |id: i64| frame(&format!(r#"{{"id":{id},"result":{{"data":[0,4,4,1,0, 2,0,1,2,0, 0,2,1,1,0, 0,1,1,0,0, 9,0,1,1,0]}}}}"#));
        let events = c.feed(&answer(id));
        let [Event::Names(context, names)] = &events[..] else { panic!() };
        assert_eq!((context.path.as_str(), &names[..]), (FILE, &[1, 4, 11, 2, 0, 2, 0, 1, 3, 2, 3, 2][..]));
        assert_eq!(asked(&mut c), None);
        // An answer for an old text is dropped, and the new one asked for.
        c.sync(FILE, 2, "a");
        let id = asked(&mut c).unwrap();
        c.sync(FILE, 3, "b");
        assert_eq!(asked(&mut c), None);
        assert!(c.feed(&answer(id)).is_empty());
        assert!(asked(&mut c).is_some());
    }

    #[test]
    fn hints_within_the_text() {
        let mut c = Client::new(MOUNT, "/System/var/lxe/rootfs/home/a b", |_| "c", Value::Null);
        c.feed(&frame(r#"{"id":1,"result":{"capabilities":{"inlayHintProvider":true}}}"#));
        c.sync(FILE, 1, "a\n\u{e4}\u{1d11e}x(5);");
        let asked = |c: &mut Client| {
            let all = sent(c);
            all.iter().find(|m| m["method"].as_str() == Some("textDocument/inlayHint")).cloned()
        };
        // Nobody wanted them so far.
        assert!(asked(&mut c).is_none());
        c.show_hints(true);
        let question = asked(&mut c).unwrap();
        let end = &question["params"]["range"]["end"];
        assert_eq!((end["line"].as_i64(), end["character"].as_i64()), (Some(1), Some(8)));
        let answer = |id: i64| frame(&format!(
            r#"{{"id":{id},"result":[{{"position":{{"line":1,"character":5}},"label":[{{"value":"by"}},{{"value":":"}}]}},
                {{"position":{{"line":9,"character":0}},"label":"x"}},{{"position":{{"line":0,"character":1}},"label":" "}},
                {{"position":{{"line":0,"character":1}},"label":"{}"}}]}}"#, "n".repeat(50)));
        let events = c.feed(&answer(question["id"].as_i64().unwrap()));
        let [Event::Hints(context, hints)] = &events[..] else { panic!() };
        assert_eq!((context.path.as_str(), hints[0].clone()), (FILE, (1, 8, "by:".into())));
        assert_eq!((hints.len(), hints[1].2.chars().count()), (2, 32));
        // The server knows more by now.
        c.feed(&frame(r#"{"id":"r","method":"workspace/inlayHint/refresh"}"#));
        let id = asked(&mut c).unwrap()["id"].as_i64().unwrap();
        c.sync(FILE, 2, "b");
        assert!(c.feed(&answer(id)).is_empty());
        // Disturbed by its own work it is asked again, but not for ever.
        let mut times = 0;
        while let Some(question) = asked(&mut c) {
            let id = question["id"].as_i64().unwrap();
            c.feed(&frame(&format!(r#"{{"id":{id},"error":{{"code":-32801,"message":"content modified"}}}}"#)));
            times += 1;
        }
        assert_eq!(times, 11);
    }

    #[test]
    fn counts_where_names_are_used() {
        let mut c = Client::new(MOUNT, "/System/var/lxe/rootfs/home/a b", |_| "c", Value::Null);
        c.feed(&frame(r#"{"id":1,"result":{"capabilities":{"documentSymbolProvider":true,"referencesProvider":{}}}}"#));
        c.sync(FILE, 1, "from os import path\nclass \u{1d11e}A:\n  def run(self):\n    x = 1\n");
        let asked = |c: &mut Client, what: &str| sent(c).iter().find(|m| m["method"].as_str() == Some(what)).cloned();
        c.count_uses(FILE);
        let id = asked(&mut c, "textDocument/documentSymbol").unwrap()["id"].as_i64().unwrap();
        let at = |a: u32, b: u32| format!(r#"{{"start":{{"line":{a},"character":{b}}},"end":{{"line":{a},"character":{b}}}}}"#);
        // One server tells a tree, another one a list without the names' places.
        let answer = format!(r#"{{"id":{id},"result":[
            {{"name":"path","kind":5,"location":{{"uri":"","range":{}}}}},
            {{"name":"\ud834\udd1eA","kind":5,"selectionRange":{},"children":[{{"name":"run(self)","kind":6,"location":{{"uri":"","range":{}}}}}]}},
            {{"name":"x","kind":13,"selectionRange":{}}}]}}"#, at(0, 0), at(1, 6), at(2, 2), at(3, 4));
        c.feed(&frame(&answer));
        let uri = c.uri(FILE);
        let place = |a, b| format!(r#"{{"uri":"{uri}","range":{}}}"#, at(a, b));
        for (line, column, places) in [(1, 6, format!("{},{}", place(1, 6), place(3, 0))), (2, 6, String::new())] {
            let question = asked(&mut c, "textDocument/references").unwrap();
            let position = &question["params"]["position"];
            assert_eq!((position["line"].as_i64(), position["character"].as_i64()), (Some(line), Some(column)));
            let events = c.feed(&frame(&format!(r#"{{"id":{},"result":[{places}]}}"#, question["id"].as_i64().unwrap())));
            assert_eq!(events.len(), (line == 2) as usize);
            if let Some(Event::Uses(context, all)) = events.first() {
                let use_of = |line, column, count| uses::Use { at: Position { line, column }, count };
                assert_eq!((context.version, &all[..]), (1, &[use_of(1, 6, 1), use_of(2, 6, 0)][..]));
            }
        }
        // Two files at once wait for each other.
        let other = FILE.replace(".c", "2.c");
        assert_ne!(other, FILE);
        c.sync(&other, 1, "b");
        c.count_uses(&other);
        c.count_uses(FILE);
        let question = asked(&mut c, "textDocument/documentSymbol").unwrap();
        c.count_uses(FILE);
        let events = c.feed(&frame(&format!(r#"{{"id":{},"result":[]}}"#, question["id"].as_i64().unwrap())));
        assert!(matches!(&events[..], [Event::Uses(context, all)] if context.path == other && all.is_empty()));
        // Once for each text, and not while the project is loaded.
        c.count_uses(FILE);
        assert!(asked(&mut c, "textDocument/documentSymbol").is_none());
        c.sync(FILE, 2, "a");
        c.feed(&frame(r#"{"method":"$/progress","params":{"token":"t","value":{"kind":"begin","title":"Loading"}}}"#));
        c.count_uses(FILE);
        assert!(asked(&mut c, "textDocument/documentSymbol").is_none());
        c.feed(&frame(r#"{"method":"$/progress","params":{"token":"t","value":{"kind":"end"}}}"#));
        c.count_uses(FILE);
        let id = asked(&mut c, "textDocument/documentSymbol").unwrap()["id"].as_i64().unwrap();
        // What Roslyn said before was without the project.
        c.feed(&frame(&format!(r#"{{"id":{id},"result":[]}}"#)));
        c.count_uses(FILE);
        assert!(asked(&mut c, "textDocument/documentSymbol").is_none());
        c.feed(&frame(r#"{"method":"workspace/projectInitializationComplete","params":{}}"#));
        c.count_uses(FILE);
        let id = asked(&mut c, "textDocument/documentSymbol").unwrap()["id"].as_i64().unwrap();
        // An answer for an old text ends it.
        c.sync(FILE, 3, "b");
        assert!(c.feed(&frame(&format!(r#"{{"id":{id},"result":[]}}"#))).is_empty());
        assert!(asked(&mut c, "textDocument/references").is_none());
    }

    #[test]
    fn a_server_asks_for_its_settings() {
        let mut c = Client::new(MOUNT, "/System/var/lxe/rootfs/home/a b", |_| "c", Value::Null).with_sections(parse(r#"{"one":{"two":3}}"#));
        c.feed(&frame(r#"{"id":1,"result":{"capabilities":{}}}"#));
        sent(&mut c);
        c.feed(&frame(r#"{"id":7,"method":"workspace/configuration","params":{"items":[{"section":"other"},{"section":"one"},{}]}}"#));
        let answer = &sent(&mut c)[0]["result"];
        assert!(answer[0].is_null() && answer[2].is_null());
        assert_eq!(answer[1]["two"].as_i64(), Some(3));
    }

    #[test]
    fn hints_show_no_marks_of_markdown() {
        let hint = |kind: &str, text: &str| {
            let mut value = Value::new_object();
            value.set("kind", kind.into());
            value.set("value", text.into());
            markup(&value)
        };
        assert_eq!(hint("markdown", "## Title\n * **Parameters:**\n   * **by** how `a ** b` far\\_x"), "Title\n \u{2022} Parameters:\n   \u{2022} by how a ** b far_x");
        assert_eq!(hint("markdown", "```c\nchar **list; // `x`\n```\n---\nA *list*"), "char **list; // `x`\nA list");
        assert_eq!(hint("plaintext", "int **p"), "int **p");
        assert_eq!(hint("markdown", "#include"), "#include");
        assert_eq!(hint("markdown", "2 * 3, char *p, Source: *Java 25 (module: java.base)*"), "2 * 3, char *p, Source: Java 25 (module: java.base)");
    }

    #[test]
    fn progress_ends_empty() {
        let mut c = started("utf-8");
        let mut last = String::new();
        for value in [
            r#"{"kind":"begin","title":"Indexing"}"#,
            r#"{"kind":"report","percentage":40}"#,
            r#"{"kind":"end"}"#,
        ] {
            let events = c.feed(&frame(&format!(
                r#"{{"method":"$/progress","params":{{"token":"t","value":{value}}}}}"#
            )));
            let [Event::Progress(text)] = &events[..] else { panic!() };
            last.push_str(text);
            last.push('|');
        }
        assert_eq!(last, "Indexing|Indexing 40%||");
    }
}
