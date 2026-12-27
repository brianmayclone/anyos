//! Message ports that travel to the page of another origin. The port itself
//! stays where it is: it hands its messages on as text, and the other side
//! gets a channel of its own whose far end does the same.
//! https://html.spec.whatwg.org/multipage/web-messaging.html#message-ports
use super::messages::{self, Post, To};
use crate::js::window::messages as channel;
use alloc::{format, string::String, vec::Vec};
use libjs::{
    vm::{native_fn, native_json::json_parse},
    JsValue, Vm,
};

/// The ports of this page with an end elsewhere, by frame and number.
const RELAYS: &str = "\0relayedPorts";
const NUMBER: &str = "\0relayNumber";
/// The frame at the other end, or nothing for the page around this one.
const FRAME: &str = "\0relayFrame";

fn relays(vm: &mut Vm) -> JsValue {
    let window = vm.get_global("window");
    let found = window.get_property(RELAYS);
    if found.is_object() {
        return found;
    }
    let made = JsValue::new_object();
    window.set_hidden_property(RELAYS.into(), made.clone());
    made
}

fn key(frame: Option<usize>, number: u32) -> String {
    match frame {
        Some(frame) => format!("{frame}:{number}"),
        None => format!(":{number}"),
    }
}

/// Send what arrives at `port` to the other side from now on.
fn relay(vm: &mut Vm, port: &JsValue, frame: Option<usize>, number: u32) {
    relays(vm).set_property(key(frame, number).into(), port.clone());
    port.set_hidden_property(NUMBER.into(), JsValue::Number(number.into()));
    port.set_hidden_property(FRAME.into(), frame.map_or(JsValue::Undefined, |id| JsValue::Number(id as f64)));
    port.set_hidden_property("__deliver".into(), native_fn("relay", |vm, args| {
        let port = vm.current_this.clone();
        let frame = match port.get_property(FRAME) {
            JsValue::Number(id) => Some(id as usize),
            _ => None,
        };
        let number = port.get_property(NUMBER).to_number() as u32;
        if let Some(data) = messages::text(vm, args.first()) {
            messages::send(vm, frame, Post { to: To::Port(number), data, ports: Vec::new() });
        }
        JsValue::Undefined
    }));
    channel::start(vm, port);
}

/// The numbers under which the ports of a transfer list go to the other side.
pub(super) fn hand_over(vm: &mut Vm, transfer: &JsValue, frame: Option<usize>) -> Vec<u32> {
    let JsValue::Array(list) = transfer else { return Vec::new() };
    let ports = list.borrow().values_vec();
    let mut numbers = Vec::new();
    for port in ports.iter().filter(|port| channel::is_message_port(port)) {
        let known = relays(vm);
        // Each side counts for itself: the page around with even numbers.
        let next = known.get_property("next").to_number();
        let number = if next > 0.0 { next as u32 } else { 1 + u32::from(frame.is_some()) };
        known.set_property("next".into(), JsValue::Number((number + 2).into()));
        relay(vm, port, frame, number);
        numbers.push(number);
    }
    numbers
}

/// The ports a message from the other side brings along.
pub(super) fn take_over(vm: &mut Vm, numbers: &JsValue, frame: Option<usize>) -> Vec<JsValue> {
    let JsValue::Array(list) = numbers else { return Vec::new() };
    let numbers = list.borrow().values_vec();
    numbers.iter().filter_map(|number| {
        let [near, far] = channel::pair(vm)?;
        relay(vm, &far, frame, number.to_number() as u32);
        Some(near)
    }).collect()
}

/// A message from the other side for one of the ports here.
pub(super) fn deliver(vm: &mut Vm, frame: Option<usize>, number: u32, data: JsValue) {
    let port = relays(vm).get_property(&key(frame, number));
    if channel::is_message_port(&port) {
        let data = json_parse(vm, &[data]);
        channel::post(vm, &port, data);
    }
}
