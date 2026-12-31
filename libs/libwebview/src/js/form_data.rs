//! `FormData` (XMLHttpRequest, 5): the entries of a form, texts and files, and
//! their way over the network as `multipart/form-data`.

use super::*;

/// Slot for the entries: `[[name, value], ...]`, a value is a string or a `File`.
const ENTRIES: &str = "\0formEntries";

type Entries = Vec<(String, JsValue)>;

/// The entry list of a form (HTML, 4.10.22.4).
fn form_entries(vm: &mut Vm, form: Option<&JsValue>, submitter: Option<&JsValue>) -> Entries {
    let mut out = Vec::new();
    let Some(form) = form.filter(|form| form.is_object()) else { return out };
    let JsValue::Array(controls) = vm.get_property_invoking_getter(form, "elements") else { return out };
    let controls = controls.borrow().to_dense_vec();
    for control in controls {
        let text = |vm: &mut Vm, name: &str| match vm.get_property_invoking_getter(&control, name) {
            JsValue::Undefined | JsValue::Null => String::new(),
            value => value.to_js_string(),
        };
        let name = text(vm, "name");
        if name.is_empty() || vm.get_property_invoking_getter(&control, "disabled").to_boolean() {
            continue;
        }
        let kind = text(vm, "type").to_ascii_lowercase();
        let tag = text(vm, "tagName");
        let pushed = match kind.as_str() {
            "checkbox" | "radio" => vm.get_property_invoking_getter(&control, "checked").to_boolean(),
            "submit" | "image" | "button" | "reset" => submitter.is_some_and(|s| s.strict_eq(&control)),
            _ => matches!(tag.as_str(), "INPUT" | "TEXTAREA"),
        };
        if tag == "SELECT" {
            if let JsValue::Array(options) = vm.get_property_invoking_getter(&control, "selectedOptions") {
                let options = options.borrow().to_dense_vec();
                for option in options {
                    out.push((name.clone(), vm.get_property_invoking_getter(&option, "value")));
                }
            }
        } else if pushed && kind == "file" {
            out.extend(files_of(vm, &control).into_iter().map(|file| (name.clone(), file)));
        } else if pushed {
            let value = text(vm, "value");
            out.push((name, JsValue::String(value.into())));
        }
    }
    out
}

fn file(vm: &mut Vm, bytes: Vec<u8>, mime: &str, name: &str) -> Option<JsValue> {
    let blob = window::make_blob_object(vm, bytes, mime.into());
    file_of(vm, &blob, name)
}

/// `new File([blob], name)` with the type of the blob.
fn file_of(vm: &mut Vm, blob: &JsValue, name: &str) -> Option<JsValue> {
    let window = vm.get_global("window");
    let class = vm.get_property_invoking_getter(&window, "File");
    let options = JsValue::new_object();
    for key in ["type", "lastModified"] {
        let value = blob.get_property(key);
        if !value.is_undefined() {
            options.set_property(key.into(), value);
        }
    }
    let parts = JsValue::new_array(vec![blob.clone()]);
    vm.construct_value(&class, &[parts, JsValue::String(name.into()), options], &class)
}

/// Pages find out with a wrong submitter whether the browser knows this
/// argument at all. Without the error they add the button a second time.
fn check(vm: &mut Vm, form: Option<&JsValue>, submitter: Option<&JsValue>) -> bool {
    let tag = |vm: &mut Vm, node: &JsValue| match element::extract_node_id(node) {
        -9999 => String::new(),
        id => read_tag_name(vm, id),
    };
    let Some(form) = form.filter(|form| !form.is_undefined()) else { return true };
    if tag(vm, form) != "FORM" {
        vm.throw_native(vm.make_type_error("FormData takes a form element"));
        return false;
    }
    let Some(submitter) = submitter.filter(|node| !node.is_undefined() && !node.is_null()) else { return true };
    let kind = vm.get_property_invoking_getter(submitter, "type").to_js_string();
    if !matches!((tag(vm, submitter).as_str(), kind.as_str()), ("BUTTON", "submit") | ("INPUT", "submit" | "image")) {
        vm.throw_native(vm.make_type_error("The submitter is not a submit button"));
        return false;
    }
    if !vm.get_property_invoking_getter(submitter, "form").strict_eq(form) {
        window::exception::throw(vm, "NotFoundError", "The submitter belongs to another form");
        return false;
    }
    true
}

/// `new FormData()` or `new FormData(form, submitter)`.
pub(super) fn construct(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if !check(vm, args.first(), args.get(1)) {
        return JsValue::Undefined;
    }
    let form = JsValue::new_object();
    let entries = form_entries(vm, args.first(), args.get(1));
    write(&form, entries);
    let Some(methods) = shared_methods(vm, &form, "FormData", "append") else { return form };
    let list: [(&str, NativeMethod); 7] = [
        ("append", append), ("set", set), ("get", get), ("getAll", get_all),
        ("has", has), ("delete", delete), ("forEach", for_each),
    ];
    for (name, method) in list {
        methods.set_hidden_property(name.into(), native_fn(name, method));
    }
    install_pair_iterators(&methods, entries_of, keys, values);
    methods.set_hidden_property("keys".into(), native_fn("keys", keys));
    methods.set_hidden_property("values".into(), native_fn("values", values));
    form
}

/// The entries of a `FormData` object, `None` for everything else.
fn read(form: &JsValue) -> Option<Entries> {
    let JsValue::Object(object) = form else { return None };
    let object = object.borrow();
    let JsValue::Array(list) = &object.properties.get(ENTRIES)?.value else { return None };
    let pairs = list.borrow().to_dense_vec();
    Some(pairs.iter().filter_map(|pair| match pair {
        JsValue::Array(pair) => Some((pair.borrow().get(0).to_js_string(), pair.borrow().get(1))),
        _ => None,
    }).collect())
}

fn own(vm: &Vm) -> Entries {
    read(&vm.current_this).unwrap_or_default()
}

fn write(form: &JsValue, entries: Entries) {
    let pairs = entries.into_iter()
        .map(|(name, value)| JsValue::new_array(vec![JsValue::String(name.into()), value]))
        .collect();
    form.set_hidden_property(ENTRIES.into(), JsValue::new_array(pairs));
}

/// Name and value of `append` and `set`. A blob becomes a file.
fn entry(vm: &mut Vm, args: &[JsValue]) -> Option<(String, JsValue)> {
    if args.len() < 2 {
        vm.throw_native(vm.make_type_error("FormData needs a name and a value"));
        return None;
    }
    let name = vm.string_of(&args[0])?;
    let value = &args[1];
    let filename = args.get(2).filter(|name| !name.is_undefined());
    if window::blob_data(value).is_none() {
        if filename.is_some() {
            vm.throw_native(vm.make_type_error("Only a Blob can have a file name"));
            return None;
        }
        return Some((name, JsValue::String(vm.string_of(value)?.into())));
    }
    let is_file = !value.get_property("lastModified").is_undefined();
    let value = match filename {
        Some(filename) => {
            let filename = vm.string_of(filename)?;
            file_of(vm, value, &filename)?
        }
        None if is_file => value.clone(),
        None => file_of(vm, value, "blob")?,
    };
    Some((name, value))
}

fn append(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let Some(entry) = entry(vm, args) {
        let mut entries = own(vm);
        entries.push(entry);
        write(&vm.current_this, entries);
    }
    JsValue::Undefined
}

/// The first entry of this name gets the value, the others go.
fn set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let Some((name, value)) = entry(vm, args) else { return JsValue::Undefined };
    let mut entries = own(vm);
    let first = entries.iter().position(|(key, _)| *key == name);
    let mut index = 0;
    entries.retain(|(key, _)| {
        index += 1;
        *key != name || Some(index - 1) == first
    });
    match first {
        Some(first) => entries[first].1 = value,
        None => entries.push((name, value)),
    }
    write(&vm.current_this, entries);
    JsValue::Undefined
}

fn get(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0);
    own(vm).into_iter().find(|(key, _)| *key == name).map_or(JsValue::Null, |(_, value)| value)
}

fn get_all(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0);
    JsValue::new_array(own(vm).into_iter().filter(|(key, _)| *key == name).map(|(_, value)| value).collect())
}

fn has(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0);
    JsValue::Bool(own(vm).iter().any(|(key, _)| *key == name))
}

fn delete(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0);
    let mut entries = own(vm);
    entries.retain(|(key, _)| *key != name);
    write(&vm.current_this, entries);
    JsValue::Undefined
}

fn for_each(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
    let (form, entries) = (vm.current_this.clone(), own(vm));
    each_pair(vm, entries, &callback, args.get(1), &form)
}

// Web IDL pair iterators read the current entry list on every step.
// A snapshot would lose appends and keep deleted values alive.
fn iterator(vm: &Vm, kind: &str) -> JsValue {
    let mut iter = JsObject::with_tag("FormData Iterator");
    iter.prototype = Some(vm.iterator_proto.clone());
    iter.set_hidden("__form".into(), vm.current_this.clone());
    iter.set_hidden("__index".into(), JsValue::Number(0.0));
    iter.set_hidden("__kind".into(), JsValue::String(kind.into()));
    iter.set_hidden("next".into(), native_fn("next", next));
    JsValue::Object(Rc::new(RefCell::new(iter)))
}

fn next(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let iter = &vm.current_this;
    if !matches!(iter, JsValue::Object(o) if o.borrow().internal_tag.as_deref() == Some("FormData Iterator")) {
        let error = vm.make_type_error("Invalid FormData iterator receiver");
        vm.throw_native(error);
        return JsValue::Undefined;
    }
    let index = iter.get_property("__index").to_number() as usize;
    let pair = match iter.get_property("__form").get_property(ENTRIES) {
        JsValue::Array(list) => list.borrow().get(index),
        _ => JsValue::Undefined,
    };
    let result = JsValue::new_object();
    if let JsValue::Array(pair) = pair {
        let pair = pair.borrow();
        let value = match iter.get_property("__kind").to_js_string().as_str() {
            "keys" => pair.get(0),
            "values" => pair.get(1),
            _ => JsValue::new_array(vec![pair.get(0), pair.get(1)]),
        };
        iter.set_hidden_property("__index".into(), JsValue::Number(index as f64 + 1.0));
        result.set_property("value".into(), value);
        result.set_property("done".into(), JsValue::Bool(false));
    } else {
        iter.set_hidden_property("__form".into(), JsValue::Undefined);
        result.set_property("value".into(), JsValue::Undefined);
        result.set_property("done".into(), JsValue::Bool(true));
    }
    result
}

fn entries_of(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    iterator(vm, "entries")
}

fn keys(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    iterator(vm, "keys")
}

fn values(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    iterator(vm, "values")
}

// ── multipart/form-data (HTML, 4.10.22.7) ──

/// Line breaks travel as CR LF.
fn with_crlf(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n").replace('\n', "\r\n")
}

fn escaped(name: &str) -> String {
    name.replace('\r', "%0D").replace('\n', "%0A").replace('"', "%22")
}

/// Bytes and content type of a `FormData` object, `None` for everything else.
pub(super) fn body(value: &JsValue) -> Option<(Vec<u8>, String)> {
    read(value).map(encode)
}

/// The files an `<input type="file">` holds, one without a name if it has none.
pub(crate) fn files_of(vm: &mut Vm, field: &JsValue) -> Vec<JsValue> {
    let files = vm.get_property_invoking_getter(field, "files");
    let count = files.get_property("length").to_number() as usize;
    if count == 0 {
        return file(vm, Vec::new(), "application/octet-stream", "").into_iter().collect();
    }
    (0..count).map(|index| files.get_property(&alloc::format!("{index}"))).collect()
}

/// Give an `<input type="file">` the files the user chose, with their types.
pub(crate) fn set_files(vm: &mut Vm, field: &JsValue, chosen: Vec<(&str, crate::file_input::ChosenFile)>) {
    let window = vm.get_global("window");
    let class = vm.get_property_invoking_getter(&window, "FileList");
    let Some(list) = vm.construct_value(&class, &[], &class) else { return };
    let mut count = 0;
    for (mime, chosen) in chosen {
        let blob = window::make_blob_object(vm, chosen.data, mime.into());
        if let Some(modified) = chosen.modified {
            blob.set_property("lastModified".into(), JsValue::Number(modified));
        }
        if let Some(file) = file_of(vm, &blob, &chosen.name) {
            list.set_property(alloc::format!("{count}"), file);
            count += 1;
        }
    }
    vm.set_property_or_throw(&list, "length", JsValue::Number(count.into()));
    vm.set_property_or_throw(field, "files", list);
}

/// `multipart/form-data` for these entries, and its content type.
pub(crate) fn encode(entries: Vec<(String, JsValue)>) -> (Vec<u8>, String) {
    let mut random = [0u8; 12];
    window::fill_random(&mut random);
    let mut boundary = String::from("----SurfFormBoundary");
    for byte in random {
        boundary.push_str(&alloc::format!("{byte:02x}"));
    }
    let mut bytes = Vec::new();
    for (name, value) in entries {
        let name = escaped(&with_crlf(&name));
        bytes.extend_from_slice(
            alloc::format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"").as_bytes());
        if let Some(data) = window::blob_data(&value) {
            let filename = escaped(&value.get_property("name").to_js_string());
            let mime = value.get_property("type").to_js_string();
            let mime = if mime.is_empty() { "application/octet-stream" } else { &mime };
            bytes.extend_from_slice(
                alloc::format!("; filename=\"{filename}\"\r\nContent-Type: {mime}\r\n\r\n").as_bytes());
            bytes.extend_from_slice(&data.borrow());
        } else {
            bytes.extend_from_slice(b"\r\n\r\n");
            bytes.extend_from_slice(with_crlf(&value.to_js_string()).as_bytes());
        }
        bytes.extend_from_slice(b"\r\n");
    }
    bytes.extend_from_slice(alloc::format!("--{boundary}--\r\n").as_bytes());
    (bytes, alloc::format!("multipart/form-data; boundary={boundary}"))
}

fn find(bytes: &[u8], wanted: &[u8]) -> Option<usize> {
    bytes.windows(wanted.len()).position(|part| part == wanted)
}

/// The value of `key="..."` or `key=...` in a header.
fn parameter(header: &str, key: &str) -> Option<String> {
    header.split(';').skip(1).find_map(|part| {
        let (name, value) = part.split_once('=')?;
        name.trim().eq_ignore_ascii_case(key).then(|| value.trim().trim_matches('"').into())
    })
}

fn unescaped(name: &str) -> String {
    name.replace("%0D", "\r").replace("%0A", "\n").replace("%22", "\"")
}

/// The answer of `formData()`: a body in one of the two forms of a form.
pub(super) fn parse(vm: &mut Vm, bytes: &[u8], mime: &str) -> Option<JsValue> {
    let kind = mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    let mut entries = Vec::new();
    match kind.as_str() {
        "application/x-www-form-urlencoded" => {
            let text = String::from_utf8_lossy(bytes).into_owned();
            entries.extend(window::parse_search_params(vm, text).into_iter()
                .map(|(name, value)| (name, JsValue::String(value.into()))));
        }
        "multipart/form-data" => {
            let line = alloc::format!("--{}", parameter(mime, "boundary")?);
            let separator = alloc::format!("\r\n{line}");
            let mut rest = &bytes[find(bytes, line.as_bytes())? + line.len()..];
            while let Some(part) = rest.strip_prefix(b"\r\n") {
                let head = find(part, b"\r\n\r\n")?;
                let content = &part[head + 4..];
                let end = find(content, separator.as_bytes())?;
                let headers = String::from_utf8_lossy(&part[..head]).into_owned();
                let header = |wanted: &str| headers.split("\r\n").find(|line| {
                    line.split(':').next().is_some_and(|name| name.trim().eq_ignore_ascii_case(wanted))
                });
                let place = header("content-disposition")?;
                let name = unescaped(&parameter(place, "name")?);
                let value = match parameter(place, "filename") {
                    Some(filename) => {
                        let mime = header("content-type").and_then(|line| line.split_once(':')).map_or("text/plain", |(_, mime)| mime.trim());
                        file(vm, content[..end].to_vec(), mime, &unescaped(&filename))?
                    }
                    None => JsValue::String(String::from_utf8_lossy(&content[..end]).into_owned().into()),
                };
                entries.push((name, value));
                rest = &content[end + separator.len()..];
            }
            if !rest.starts_with(b"--") {
                return None;
            }
        }
        _ => return None,
    }
    let form = construct(vm, &[]);
    write(&form, entries);
    Some(form)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(script: &str) -> String {
        let mut page = crate::WebView::new(400, 300);
        page.set_url("https://site.test/");
        page.set_html_no_js("<form id=f><input name=a value=1><input type=file name=up><input type=checkbox name=c checked></form>");
        page.execute_js(&[script.into()]);
        for step in 1..6 {
            page.tick(step * 20);
        }
        page.js_console().join("\n")
    }

    #[test]
    fn files_keep_their_names_and_bytes() {
        let out = run(r#"
            const form = new FormData(), blob = new Blob(['x'], { type: 'image/png' });
            form.append('a', 1); form.append('b', blob); form.append('b', blob, 'p.png');
            form.append('c', new File(['yz'], 'c.txt', { type: 'text/plain', lastModified: 7 }));
            const [first, second] = form.getAll('b'), c = form.get('c');
            console.log(form.get('a') === '1', first instanceof File, first.name, second.name, second.type, c.name, c.size, c.lastModified);
            form.set('b', 'text'); console.log([...form.keys()].join(), form.get('b'));
            for (const wrong of [() => form.append('a'), () => form.append('a', 'b', 'c')])
                try { wrong(); console.log('no error'); } catch (error) { console.log(error.name); }
            const own = new FormData(f); console.log([...own.keys()].join(), own.get('up').name === '', own.get('up').size, own.get('c'));
        "#);
        assert_eq!(out, "true true blob p.png image/png c.txt 2 7\na,b,c text\nTypeError\nTypeError\na,up,c true 0 on");
    }

    #[test]
    fn the_submitter_must_be_a_submit_button_of_the_form() {
        let out = run(r#"
            const make = (tag, type) => { const node = document.createElement(tag); if (type) node.type = type; node.name = 'n'; node.value = 'v'; return node; };
            const form = make('form'), own = make('button'), plain = make('button', 'button'), other = make('button');
            form.append(own, plain);
            for (const args of [[], [undefined], [form], [form, null], [form, own], [form, 0], [form, plain], [form, other], [form, form], [null], [own]])
                try { console.log(new FormData(...args).get('n')); } catch (error) { console.log(error.name); }
        "#);
        assert_eq!(out, "null\nnull\nnull\nnull\nv\nTypeError\nTypeError\nNotFoundError\nTypeError\nTypeError\nTypeError");
    }

    #[test]
    fn a_form_travels_as_multipart_and_comes_back() {
        let out = run(r#"
            const form = new FormData();
            form.append('te"xt', 'Grüße\nzwei'); form.append('file', new Blob([new Uint8Array([0, 13, 10, 255])]), 'ä.bin');
            const request = new Request('https://site.test/up', { method: 'POST', body: form });
            const type = request.headers.get('content-type');
            (async () => {
                console.log(/^multipart\/form-data; boundary=----\w+$/.test(type));
                const text = await request.clone().text(), boundary = type.split('=')[1];
                console.log(text.startsWith('--' + boundary + '\r\nContent-Disposition: form-data; name="te%22xt"\r\n\r\nGrüße\r\nzwei\r\n--' + boundary),
                    text.includes('; filename="ä.bin"\r\nContent-Type: application/octet-stream\r\n\r\n'), text.endsWith('\r\n--' + boundary + '--\r\n'));
                const back = await new Response(form).formData(), file = back.get('file');
                console.log(JSON.stringify(back.get('te"xt')), file.name, new Uint8Array(await file.arrayBuffer()).join());
                const query = await new Response(new URLSearchParams('a=1&b=x+y')).formData();
                console.log([...query].join('|'));
                await new Response('x').formData().catch(error => console.log(error.name));
            })();
        "#);
        assert_eq!(out, "true\ntrue true true\n\"Grüße\\r\\nzwei\" ä.bin 0,13,10,255\na,1|b,x y\nTypeError");
    }
}
