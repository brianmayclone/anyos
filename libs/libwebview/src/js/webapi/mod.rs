//! Web interfaces that are loaded on first use.
//!
//! A page touches only a few of the interfaces below. Each name starts as an
//! accessor. Reading it runs the script that defines the interface, which
//! replaces the accessors with ordinary properties.

use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use libjs::value::{JsObject, Property};
use libjs::{JsValue, Vm};

use super::element::{el_get_attribute, el_remove_attribute, el_set_attribute};
use super::native_fn;
use libjs::vm::accessor_fn;

mod compression;
pub(in crate::js) use compression::native as native_compression;
mod crypto;
pub(in crate::js) use crypto::{integrity_matches, native as native_crypto, sha1};
#[cfg(test)]
pub(super) use crypto::sha256_of;
pub(in crate::js) mod modules;
#[cfg(all(test, feature = "host"))]
mod indexeddb_tests;
pub(in crate::js) mod journal;
pub(in crate::js) mod locks;
#[cfg(all(test, feature = "host"))]
mod locks_tests;
mod wasm;
#[cfg(all(test, feature = "host"))]
mod wasm_tests;
pub(in crate::js) use wasm::native as native_wasm;
#[cfg(all(test, feature = "host"))]
mod tests;

const MAP: &str = "getOrInsert getOrInsertComputed";

/// Members the engine keeps on a shared prototype, by their interface.
const OWN: &[(&str, &str)] = &[
    ("HTMLInputElement", "value type name src alt"), ("HTMLTextAreaElement", "value name"), ("HTMLSelectElement", "name"),
    ("HTMLButtonElement", "value type name"), ("HTMLAnchorElement", "target rel type"), ("HTMLImageElement", "alt name"),
    ("HTMLScriptElement", "type"), ("HTMLLinkElement", "href rel type"), ("HTMLIFrameElement", "name"),
    ("HTMLFormElement", "target name"), ("HTMLMetaElement", "name httpEquiv"),
    ("HTMLElement", "innerText offsetWidth offsetHeight offsetLeft offsetTop offsetParent style dataset title dir lang click focus blur"),
    ("SVGElement", "style dataset focus blur"),
];

/// Script source, then the owners and names it defines.
const MODULES: &[(&str, &[(&str, &str)])] = &[
    (include_str!("events.js"), &[("", "ErrorEvent ProgressEvent SubmitEvent CloseEvent PageTransitionEvent \
        HashChangeEvent StorageEvent PromiseRejectionEvent ClipboardEvent FormDataEvent ToggleEvent BeforeUnloadEvent \
        DragEvent CompositionEvent MediaQueryListEvent SecurityPolicyViolationEvent TrackEvent DataTransfer")]),
    (include_str!("geometry.js"), &[("", "DOMRect DOMRectReadOnly DOMPoint DOMPointReadOnly DOMQuad DOMMatrix \
        DOMMatrixReadOnly WebKitCSSMatrix")]),
    (include_str!("files.js"), &[("", "File FileReader FileList XMLSerializer")]),
    (include_str!("page.js"), &[
        ("", "PerformanceObserver PerformanceObserverEntryList reportError scheduler Audio Option escape unescape \
            isSecureContext origin closed status screenX screenY screenLeft screenTop blur stop locationbar menubar \
            personalbar scrollbars statusbar toolbar clientInformation external Atomics ElementInternals CustomStateSet"),
        ("URL", "canParse parse"),
        ("HTMLElement.prototype", "attachInternals"),
        ("Element.prototype", "checkVisibility getAnimations"),
        ("document", "hasFocus elementFromPoint elementsFromPoint execCommand queryCommandSupported \
            queryCommandEnabled queryCommandState queryCommandValue getAnimations"),
        ("navigator", "maxTouchPoints doNotTrack userActivation"),
        ("history", "scrollRestoration"),
    ]),
    (include_str!("interfaces.js"), &[("", "History Location Screen NamedNodeMap DOMImplementation \
        Selection MediaQueryList MutationRecord IntersectionObserverEntry ResizeObserverEntry \
        StyleSheet StyleSheetList CSSRule CSSRuleList CSSStyleRule CSSMediaRule CSSKeyframesRule CSSKeyframeRule \
        CSSSupportsRule CSSFontFaceRule CSSImportRule CSSGroupingRule CSSConditionRule CSSLayerBlockRule \
        CSSContainerRule CSSPropertyRule HTMLDocument XMLDocument HTMLFormControlsCollection HTMLOptionsCollection \
        RadioNodeList CanvasRenderingContext2D CanvasGradient CanvasPattern \
        PerformancePaintTiming VisualViewport \
        AbstractRange StaticRange DOMStringList DOMRectList TextMetrics MediaList Clipboard Permissions \
        PermissionStatus NetworkInformation StorageManager IdleDeadline SVGAnimatedString"),
        ("SVGElement.prototype", "=className"), ("SVGUseElement.prototype", "href"), ("SVGAElement.prototype", "href target"),
        ("SVGImageElement.prototype", "href")]),
    (include_str!("fonts.js"), &[("", "FontFace FontFaceSet FontFaceSetLoadEvent"), ("Document.prototype", "fonts")]),
    (include_str!("language.js"), &[
        ("Promise", "withResolvers try"), ("Object", "groupBy"), ("Map", "groupBy"), ("Array", "fromAsync"),
        ("Intl", "Collator PluralRules RelativeTimeFormat ListFormat DisplayNames Locale Segmenter \
            getCanonicalLocales supportedValuesOf"),
    ]),
    (include_str!("nodes.js"), &[
        ("CharacterData.prototype", "substringData appendData insertData deleteData replaceData"),
        ("Text.prototype", "splitText wholeText"),
        ("Node.prototype", "normalize lookupNamespaceURI isDefaultNamespace lookupPrefix"),
        ("Element.prototype", "getElementsByTagNameNS getAttributeNodeNS scrollIntoViewIfNeeded getHTML moveBefore"),
        ("HTMLElement.prototype", "outerText tabIndex draggable spellcheck translate"),
        ("Document.prototype", "write writeln open close createAttribute createAttributeNS getElementsByTagNameNS \
            lastModified charset inputEncoding dir designMode prerendering wasDiscarded"),
    ]),
    (include_str!("range.js"), &[("Range.prototype", "commonAncestorContainer setStartBefore setStartAfter setEndBefore \
        setEndAfter detach compareBoundaryPoints comparePoint isPointInRange intersectsNode cloneContents extractContents \
        deleteContents insertNode surroundContents")]),
    (include_str!("builtins.js"), &[
        ("Object.prototype", "__defineGetter__ __defineSetter__ __lookupGetter__ __lookupSetter__"),
        ("Array.prototype", "toLocaleString"), ("String.prototype", "trimRight"), ("Date.prototype", "setYear"),
        ("RegExp", "escape"), ("Error", "isError"), ("Iterator", "concat"),
        ("Math", "sumPrecise f16round"), ("Map.prototype", MAP), ("WeakMap.prototype", MAP),
        ("Uint8Array", "fromBase64 fromHex"), ("Uint8Array.prototype", "toBase64 toHex setFromHex"),
    ]),
    (include_str!("forms.js"), &[
        ("", "ValidityState"),
        ("HTMLFieldSetElement.prototype", "elements"), ("HTMLDataListElement.prototype", "options"),
        ("HTMLMapElement.prototype", "areas"),
        ("HTMLFormElement.prototype", libjs::vm::native_symbol::WELL_KNOWN_ITERATOR),
        ("HTMLSelectElement.prototype", libjs::vm::native_symbol::WELL_KNOWN_ITERATOR),
        ("HTMLFormElement.prototype", "elements length checkValidity reportValidity \0validate action method enctype encoding"),
        ("HTMLInputElement.prototype", "formAction formMethod formEnctype"),
        ("HTMLButtonElement.prototype", "formAction formMethod formEnctype"),
        ("HTMLInputElement.prototype", FIELD), ("HTMLTextAreaElement.prototype", FIELD),
        ("HTMLSelectElement.prototype", FIELD), ("HTMLButtonElement.prototype", FIELD),
        ("HTMLInputElement.prototype", "defaultChecked valueAsNumber valueAsDate stepUp stepDown list files \
            indeterminate"),
        ("HTMLTextAreaElement.prototype", "textLength"),
        ("HTMLSelectElement.prototype", "value selectedIndex selectedOptions length item namedItem add"),
        ("HTMLOptionElement.prototype", "value text selected index form label"),
        ("HTMLLabelElement.prototype", "control form"),
        ("HTMLTableElement.prototype", "rows tBodies tHead tFoot caption insertRow deleteRow createTHead createTBody \
            createTFoot createCaption deleteTHead deleteTFoot deleteCaption"),
        ("HTMLTableSectionElement.prototype", "rows insertRow deleteRow"),
        ("HTMLTableRowElement.prototype", "cells rowIndex sectionRowIndex insertCell deleteCell"),
        ("HTMLTableCellElement.prototype", "cellIndex"),
        ("HTMLAnchorElement.prototype", "origin protocol host hostname port pathname search hash username password relList toString"),
        ("HTMLAreaElement.prototype", "origin protocol host hostname port pathname search hash username password relList toString"),
        ("HTMLLinkElement.prototype", "relList sizes"), ("HTMLIFrameElement.prototype", "sandbox"),
        ("HTMLFormElement.prototype", "relList"), ("HTMLOutputElement.prototype", "htmlFor"),
        ("HTMLImageElement.prototype", "decode width height x y"),
        ("", "__slotChange"), ("HTMLSlotElement.prototype", "assignedNodes assignedElements name"), ("Element.prototype", "assignedSlot"),
        ("HTMLElement.prototype", "isContentEditable contentEditable"),
    ]),
    (include_str!("streams.js"), &[
        ("", "WritableStream WritableStreamDefaultWriter WritableStreamDefaultController TransformStream \
            TransformStreamDefaultController ByteLengthQueuingStrategy CountQueuingStrategy TextEncoderStream \
            TextDecoderStream __streamDrain __streamTee"),
        ("ReadableStream", "from"),
        ("ReadableStream.prototype", "pipeTo pipeThrough tee values __symbol__0_Symbol.asyncIterator"),
    ]),
    (include_str!("compression.js"), &[("", "CompressionStream DecompressionStream")]),
    (include_str!("svg.js"), &[
        ("", "SVGPoint SVGRect SVGMatrix SVGLength SVGTransform SVGTransformList SVGAnimatedLength SVGAnimatedRect \
            SVGAnimatedTransformList"),
        ("SVGElement.prototype", "=ownerSVGElement =viewportElement"),
        ("SVGGraphicsElement.prototype", "getBBox getCTM getScreenCTM getBoundingClientRect =transform"),
        ("SVGGeometryElement.prototype", "getTotalLength getPointAtLength"),
        ("SVGTextContentElement.prototype", "getComputedTextLength getNumberOfChars getSubStringLength \
            getStartPositionOfChar getEndPositionOfChar"),
        ("SVGSVGElement.prototype", "createSVGPoint createSVGMatrix createSVGRect createSVGTransform \
            createSVGTransformFromMatrix getElementById =viewBox =x =y =width =height"),
        ("SVGRectElement.prototype", "=x =y =width =height =rx =ry"), ("SVGImageElement.prototype", "=x =y =width =height"),
        ("SVGUseElement.prototype", "=x =y =width =height"), ("SVGCircleElement.prototype", "=cx =cy =r"),
        ("SVGEllipseElement.prototype", "=cx =cy =rx =ry"), ("SVGLineElement.prototype", "=x1 =y1 =x2 =y2"),
        ("SVGPolylineElement.prototype", "=points"), ("SVGPolygonElement.prototype", "=points"),
    ]),
    (include_str!("canvas.js"), &[("", "Path2D ImageData"), ("HTMLCanvasElement.prototype", "toBlob")]),
    (include_str!("window.js"), &[
        ("", "webkitURL webkitRequestAnimationFrame webkitCancelAnimationFrame focus moveTo moveBy resizeTo resizeBy \
            crossOriginIsolated originAgentCluster Notification"),
        ("Document.prototype", "cloneNode"), ("Element.prototype", "setHTMLUnsafe"), ("ShadowRoot.prototype", "setHTMLUnsafe"),
    ]),
    (include_str!("popover.js"), &[
        ("", "__popoverInput"), ("HTMLElement.prototype", "popover showPopover hidePopover togglePopover"),
        ("HTMLButtonElement.prototype", "popoverTargetElement popoverTargetAction"),
        ("HTMLInputElement.prototype", "popoverTargetElement popoverTargetAction"),
    ]),
    (include_str!("broadcast.js"), &[("", "BroadcastChannel")]),
    (include_str!("locks.js"), &[("", "LockManager Lock"), ("navigator", "locks")]),
    (include_str!("worker.js"), &[("", "Worker __workerCodec")]),
    (include_str!("indexeddb.js"), &[("", "indexedDB IDBFactory IDBDatabase IDBTransaction IDBObjectStore IDBIndex \
        IDBRequest IDBOpenDBRequest IDBKeyRange IDBCursor IDBCursorWithValue IDBVersionChangeEvent")]),
    (include_str!("caches.js"), &[("", "caches Cache CacheStorage")]),
    (include_str!("wasm.js"), &[("", "WebAssembly")]),
    (include_str!("crypto/crypto.js"), &[("", "SubtleCrypto CryptoKey"), ("crypto", "subtle")]),
];

const FIELD: &str = "labels validity validationMessage willValidate checkValidity reportValidity setCustomValidity \
    defaultValue";

/// Interfaces of elements that need nothing but their own identity.
const ELEMENTS: &str = "HTMLBaseElement HTMLDataElement HTMLDataListElement HTMLDetailsElement HTMLDialogElement \
    HTMLDListElement HTMLEmbedElement HTMLFieldSetElement HTMLHRElement HTMLLegendElement HTMLMapElement \
    HTMLMenuElement HTMLMeterElement HTMLModElement HTMLObjectElement HTMLOListElement HTMLOptGroupElement \
    HTMLOutputElement HTMLPreElement HTMLProgressElement HTMLQuoteElement HTMLTableCaptionElement \
    HTMLTableCellElement HTMLTableColElement HTMLTableRowElement HTMLTableSectionElement HTMLTimeElement \
    HTMLTrackElement HTMLFontElement HTMLFrameElement HTMLFrameSetElement HTMLParamElement";

#[derive(Clone, Copy)]
enum Kind {
    /// The attribute text, empty without the attribute.
    Text,
    /// The attribute text or null.
    Optional,
    Flag,
    /// A number with the default of a missing or invalid attribute.
    Number(i32),
}

/// Properties that do nothing but mirror a content attribute.
const REFLECTED: &[(&str, Kind, &str)] = &[
    ("HTMLElement", Kind::Text, "accessKey enterKeyHint inputMode nonce autocapitalize"),
    ("HTMLElement", Kind::Flag, "autofocus inert"),
    ("Element", Kind::Text, "slot"),
    ("Element", Kind::Optional, "ariaLabel ariaHidden ariaExpanded ariaChecked ariaSelected ariaDisabled ariaPressed \
        ariaCurrent ariaLive ariaModal ariaValueNow ariaValueMin ariaValueMax ariaValueText ariaHasPopup ariaBusy \
        ariaAtomic ariaDescription ariaInvalid ariaLevel ariaOrientation ariaPosInSet ariaSetSize ariaRequired \
        ariaReadOnly ariaMultiSelectable ariaMultiLine ariaAutoComplete ariaPlaceholder ariaRoleDescription ariaSort"),
    ("HTMLAnchorElement", Kind::Text, "download hreflang ping referrerPolicy charset coords rev shape"),
    ("HTMLAreaElement", Kind::Text, "coords shape download ping referrerPolicy"),
    ("HTMLImageElement", Kind::Text, "srcset sizes loading referrerPolicy useMap longDesc fetchPriority decoding align"),
    ("HTMLImageElement", Kind::Optional, "crossOrigin"),
    ("HTMLImageElement", Kind::Flag, "isMap"),
    ("HTMLSourceElement", Kind::Text, "src srcset sizes media"),
    ("HTMLIFrameElement", Kind::Text, "allow loading referrerPolicy width height frameBorder scrolling align \
        marginWidth marginHeight"),
    ("HTMLIFrameElement", Kind::Flag, "allowFullscreen credentialless"),
    ("HTMLScriptElement", Kind::Text, "charset integrity referrerPolicy fetchPriority"),
    ("HTMLScriptElement", Kind::Optional, "crossOrigin"),
    ("HTMLScriptElement", Kind::Flag, "defer"),
    ("HTMLLinkElement", Kind::Text, "as media integrity hreflang referrerPolicy imageSrcset imageSizes charset \
        fetchPriority"),
    ("HTMLLinkElement", Kind::Optional, "crossOrigin"),
    ("HTMLStyleElement", Kind::Text, "media"),
    ("HTMLMetaElement", Kind::Text, "media scheme"),
    ("HTMLBaseElement", Kind::Text, "href target"),
    ("HTMLMediaElement", Kind::Flag, "autoplay controls"),
    ("HTMLMediaElement", Kind::Optional, "crossOrigin"),
    ("HTMLVideoElement", Kind::Flag, "playsInline disablePictureInPicture"),
    ("HTMLVideoElement", Kind::Number(0), "width height"),
    ("HTMLFormElement", Kind::Text, "acceptCharset autocomplete"),
    ("HTMLFormElement", Kind::Flag, "noValidate"),
    ("HTMLInputElement", Kind::Text, "accept autocomplete max min pattern step dirName formTarget"),
    ("HTMLInputElement", Kind::Flag, "multiple readOnly required formNoValidate"),
    ("HTMLInputElement", Kind::Number(-1), "maxLength minLength"),
    ("HTMLInputElement", Kind::Number(20), "size"),
    ("HTMLTextAreaElement", Kind::Text, "autocomplete wrap dirName"),
    ("HTMLTextAreaElement", Kind::Flag, "readOnly required"),
    ("HTMLTextAreaElement", Kind::Number(-1), "maxLength minLength"),
    ("HTMLTextAreaElement", Kind::Number(2), "rows"),
    ("HTMLTextAreaElement", Kind::Number(20), "cols"),
    ("HTMLSelectElement", Kind::Text, "autocomplete"),
    ("HTMLSelectElement", Kind::Flag, "multiple required"),
    ("HTMLSelectElement", Kind::Number(0), "size"),
    ("HTMLButtonElement", Kind::Text, "formTarget"),
    ("HTMLButtonElement", Kind::Flag, "formNoValidate"),
    ("HTMLOptionElement", Kind::Flag, "defaultSelected"),
    ("HTMLOptGroupElement", Kind::Text, "label"),
    ("HTMLOptGroupElement", Kind::Flag, "disabled"),
    ("HTMLFieldSetElement", Kind::Flag, "disabled"),
    ("HTMLLabelElement", Kind::Text, "htmlFor"),
    ("HTMLDetailsElement", Kind::Flag, "open"),
    ("HTMLOListElement", Kind::Flag, "reversed"),
    ("HTMLOListElement", Kind::Number(1), "start"),
    ("HTMLTimeElement", Kind::Text, "dateTime"),
    ("HTMLQuoteElement", Kind::Text, "cite"),
    ("HTMLModElement", Kind::Text, "cite dateTime"),
    ("HTMLTrackElement", Kind::Text, "src kind srclang label"),
    ("HTMLTrackElement", Kind::Flag, "default"),
    ("HTMLTableElement", Kind::Text, "align border cellPadding cellSpacing width bgColor summary"),
    ("HTMLTableCellElement", Kind::Text, "headers scope abbr align width height vAlign bgColor"),
    ("HTMLTableCellElement", Kind::Number(1), "colSpan rowSpan"),
    ("HTMLTableColElement", Kind::Number(1), "span"),
    ("HTMLObjectElement", Kind::Text, "data width height"),
    ("HTMLEmbedElement", Kind::Text, "src width height"),
];

/// The interface of a tag that is only defined here.
pub(super) fn interface_of(tag: &str) -> Option<&'static str> {
    Some(match tag {
        "BASE" => "HTMLBaseElement",
        "DATA" => "HTMLDataElement",
        "DATALIST" => "HTMLDataListElement",
        "DETAILS" => "HTMLDetailsElement",
        "DIALOG" => "HTMLDialogElement",
        "DL" => "HTMLDListElement",
        "EMBED" => "HTMLEmbedElement",
        "FIELDSET" => "HTMLFieldSetElement",
        "HR" => "HTMLHRElement",
        "LEGEND" => "HTMLLegendElement",
        "MAP" => "HTMLMapElement",
        "MENU" => "HTMLMenuElement",
        "METER" => "HTMLMeterElement",
        "INS" | "DEL" => "HTMLModElement",
        "OBJECT" => "HTMLObjectElement",
        "OL" => "HTMLOListElement",
        "OPTGROUP" => "HTMLOptGroupElement",
        "OUTPUT" => "HTMLOutputElement",
        "PRE" | "LISTING" | "XMP" => "HTMLPreElement",
        "PROGRESS" => "HTMLProgressElement",
        "BLOCKQUOTE" | "Q" => "HTMLQuoteElement",
        "CAPTION" => "HTMLTableCaptionElement",
        "TD" | "TH" => "HTMLTableCellElement",
        "COL" | "COLGROUP" => "HTMLTableColElement",
        "TR" => "HTMLTableRowElement",
        "TBODY" | "THEAD" | "TFOOT" => "HTMLTableSectionElement",
        "TIME" => "HTMLTimeElement",
        "TRACK" => "HTMLTrackElement",
        "FONT" => "HTMLFontElement",
        "FRAME" => "HTMLFrameElement",
        "FRAMESET" => "HTMLFrameSetElement",
        "PARAM" => "HTMLParamElement",
        _ => return None,
    })
}

/// Install everything of this module on a new window.
pub(super) fn install(vm: &mut Vm, window: &JsValue) {
    modules::install(vm);
    let element = owner(vm, window, "HTMLElement.prototype");
    if let Some(element) = &element {
        for name in ELEMENTS.split_whitespace() {
            let ctor = super::window::make_native_constructor(
                vm, name, super::window::illegal_constructor, Some(element.clone()),
            );
            window.set_property(name.into(), ctor);
        }
    }
    for &(interface, kind, names) in REFLECTED {
        let Some(proto) = owner(vm, window, &alloc::format!("{interface}.prototype")) else { continue };
        let (get, set): (Native, Native) = match kind {
            Kind::Text => (get_text, set_text),
            Kind::Optional => (get_optional, set_optional),
            Kind::Flag => (get_flag, set_flag),
            Kind::Number(_) => (get_number, set_text),
        };
        for name in names.split_whitespace() {
            let get = accessor_fn(name, false, get);
            if let (Kind::Number(default), JsValue::Function(f)) = (kind, &get) {
                f.borrow_mut().bound_args.push(JsValue::Number(default as f64));
            }
            let accessor = Property::accessor(Some(get), Some(accessor_fn(name, true, set)));
            proto.borrow_mut().properties.insert(name.into(), accessor);
        }
    }
    for &(interface, names) in OWN {
        let Some(proto) = owner(vm, window, &alloc::format!("{interface}.prototype")) else { continue };
        for name in names.split_whitespace() {
            // Scripts wrap these setters on the interface that defines them.
            let mut at = proto.borrow().prototype.clone();
            let mut found = None;
            while let (None, Some(object)) = (&found, at) {
                found = object.borrow().properties.get(name).cloned();
                at = object.borrow().prototype.clone();
            }
            if let Some(property) = found.filter(|_| !proto.borrow().properties.contains_key(name)) {
                proto.borrow_mut().properties.insert(name.into(), property);
            }
        }
    }
    for (index, (_, owners)) in MODULES.iter().enumerate() {
        let bind = |f: Native| {
            let f = native_fn("load", f);
            if let JsValue::Function(f) = &f {
                f.borrow_mut().bound_args.push(JsValue::Number(index as f64));
            }
            f
        };
        let mut accessor = Property::accessor(Some(bind(load_get)), Some(bind(load_set)));
        accessor.enumerable = false;
        // Frameworks look for setters to tell properties from attributes.
        let mut fixed = Property::accessor(Some(bind(load_get)), None);
        fixed.enumerable = false;
        for &(path, names) in *owners {
            for name in names.split_whitespace() {
                match name.strip_prefix('=') {
                    Some(name) => define_missing(vm, window, path, name, &fixed),
                    None => define_missing(vm, window, path, name, &accessor),
                }
            }
        }
    }
}

type Native = fn(&mut Vm, &[JsValue]) -> JsValue;

/// Resolve `A` or `A.prototype` on the window, falling back to the engine.
fn holder(vm: &mut Vm, window: &JsValue, path: &str) -> JsValue {
    if path.is_empty() {
        return window.clone();
    }
    let (name, member) = path.split_once('.').unwrap_or((path, ""));
    let mut value = window.get_property(name);
    if value.is_undefined() {
        value = vm.get_global(name);
    }
    if member.is_empty() { value } else { vm.get_property_with_proto(&value, member) }
}

fn owner(vm: &mut Vm, window: &JsValue, path: &str) -> Option<Rc<RefCell<JsObject>>> {
    match holder(vm, window, path) {
        JsValue::Object(object) => Some(object),
        _ => None,
    }
}

fn define_missing(vm: &mut Vm, window: &JsValue, path: &str, name: &str, accessor: &Property) {
    match holder(vm, window, path) {
        JsValue::Object(object) => {
            if path.is_empty() && !vm.get_global(name).is_undefined() {
                return;
            }
            let mut object = object.borrow_mut();
            if !object.properties.contains_key(name) {
                // Scripts also call these through a saved descriptor, so
                // each one knows its property.
                let named = |function: Option<&JsValue>, setter, f| {
                    let named = accessor_fn(name, setter, f);
                    if let (JsValue::Function(named), Some(JsValue::Function(shared))) = (&named, function) {
                        named.borrow_mut().bound_args = shared.borrow().bound_args.clone();
                    }
                    Some(named)
                };
                let mut own = Property::accessor(
                    named(accessor.getter(), false, load_get),
                    accessor.setter().and_then(|set| named(Some(set), true, load_set)));
                own.enumerable = accessor.enumerable;
                object.properties.insert(name.into(), own);
            }
        }
        JsValue::Function(function) => {
            // Functions keep plain values only, so a stand-in calls the module.
            let mut function = function.borrow_mut();
            if function.own_props.get(name).is_none() {
                let stub = native_fn(name, call_static);
                if let (JsValue::Function(stub), Some(JsValue::Function(get))) = (&stub, accessor.getter()) {
                    let mut stub = stub.borrow_mut();
                    stub.bound_args = get.borrow().bound_args.clone();
                    stub.bound_args.push(JsValue::String(name.into()));
                }
                function.own_props.insert(name.into(), stub);
                function.own_props.insert(alloc::format!("__desc_enumerable_{name}"), JsValue::Bool(false));
            }
        }
        _ => {}
    }
}

/// Run a module once per window. Returns false when it already ran.
fn load(vm: &mut Vm, args: &[JsValue]) -> bool {
    let index = args.first().map_or(0, |v| v.to_number() as usize);
    let window = vm.get_global("window");
    let key = alloc::format!("__webapi{index}");
    if window.get_property(&key).to_boolean() {
        return false;
    }
    window.set_hidden_property(key, JsValue::Bool(true));
    let receiver = vm.current_this.clone();
    let name = vm.current_property_name.clone();
    if let Err(error) = libjs::vm::builtins::run_inserted_script(vm, MODULES[index].0) {
        vm.log_engine(&alloc::format!("[webapi] module {index}: {error}"));
    }
    vm.current_this = receiver;
    vm.current_property_name = name;
    true
}

fn load_get(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let receiver = vm.current_this.clone();
    let name = String::from(&*vm.current_property_name);
    if !load(vm, args) {
        return JsValue::Undefined;
    }
    vm.get_property_invoking_getter(&receiver, &name)
}

fn load_set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let receiver = vm.current_this.clone();
    let name = String::from(&*vm.current_property_name);
    let value = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    if receiver.strict_eq(&vm.get_global("window")) {
        // A page may bring its own version. Keep it when the module runs.
        if let JsValue::Object(window) = &receiver {
            let mut window = window.borrow_mut();
            window.delete(&name);
            window.set(name, value);
        }
    } else if load(vm, args) {
        vm.set_for_receiver(&receiver, &name, &value, &receiver);
    }
    JsValue::Undefined
}

fn call_static(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let (Some(module), Some(name)) = (args.first(), args.get(1)) else { return JsValue::Undefined };
    let (module, name) = (module.clone(), name.to_js_string());
    let receiver = vm.current_this.clone();
    if !load(vm, &[module]) {
        return JsValue::Undefined;
    }
    let method = vm.get_property_with_proto(&receiver, &name);
    let result = vm.call_value(&method, &args[2..], receiver);
    if let Some(error) = vm.last_exception.take() {
        vm.throw_native(error);
    }
    result
}

fn attribute(vm: &Vm) -> JsValue {
    let name: &str = &vm.current_property_name;
    let name = match name {
        "htmlFor" => "for".into(),
        "acceptCharset" => "accept-charset".into(),
        _ => match name.strip_prefix("aria") {
            Some(rest) => alloc::format!("aria-{}", rest.to_ascii_lowercase()),
            None => name.to_ascii_lowercase(),
        },
    };
    JsValue::String(name.into())
}

fn get_optional(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let name = attribute(vm);
    el_get_attribute(vm, &[name])
}

fn get_text(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let fallback = match vm.current_property_name.as_str() {
        "loading" | "decoding" | "fetchPriority" => {
            if vm.current_property_name.as_str() == "loading" { "eager" } else { "auto" }
        }
        _ => "",
    };
    match get_optional(vm, args) {
        JsValue::String(text) => JsValue::String(text),
        _ => JsValue::String(fallback.into()),
    }
}

fn get_flag(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    JsValue::Bool(matches!(get_optional(vm, args), JsValue::String(_)))
}

fn get_number(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    match get_optional(vm, &[]) {
        JsValue::String(text) => text.trim().parse::<i32>().ok().filter(|n| *n >= 0)
            .map(|n| JsValue::Number(n as f64)),
        _ => None,
    }
    .unwrap_or_else(|| args.first().cloned().unwrap_or(JsValue::Undefined))
}

fn set_text(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = attribute(vm);
    let value = args.last().cloned().unwrap_or(JsValue::Undefined);
    el_set_attribute(vm, &[name, JsValue::String(value.to_js_string().into())])
}

fn set_optional(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if args.first().map_or(true, |v| v.is_nullish()) {
        let name = attribute(vm);
        return el_remove_attribute(vm, &[name]);
    }
    set_text(vm, args)
}

fn set_flag(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = attribute(vm);
    if args.first().is_some_and(|v| v.to_boolean()) {
        el_set_attribute(vm, &[name, JsValue::String(String::new().into())])
    } else {
        el_remove_attribute(vm, &[name])
    }
}
