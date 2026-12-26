//! Notification-area service for one WXE UI thread. A Windows message-only
//! window has no native drawing surface, so it uses a windowless TrayClient.
use anyos_std::{ipc, news, process, String, Vec};
use core::sync::atomic::Ordering;
use libcompositor_client::{TrayClient, EVT_STATUS_ICON_CLICK};
use libwxeui::{
    Surface, PIXELS, TRAY_PACKET_BYTES, TRAY_RELEASE_WINDOW, WM_LBUTTONDOWN, WM_LBUTTONUP,
};

const NIF_MESSAGE: u32 = 1;
const NIF_ICON: u32 = 2;
const NIF_TIP: u32 = 4;
const NIF_STATE: u32 = 8;
const NIF_INFO: u32 = 16;
const NIF_GUID: u32 = 32;
const NIN_SELECT: u32 = 0x400;

// win32/notify.h converts the four ABI/encoding variants to this format.
// All fields are fixed-width integers. No shared pointer is dereferenced.
#[repr(C)]
struct Packet {
    id: u32,
    flags: u32,
    callback: u32,
    state: u32,
    mask: u32,
    version: u32,
    guid: [u32; 4],
    image: [u32; 256],
    tip: [u16; 128],
    title: [u16; 64],
    info: [u16; 256],
}
const _: () = assert!(core::mem::size_of::<Packet>() == TRAY_PACKET_BYTES);

fn text(data: &[u16]) -> String {
    let n = data.iter().position(|&x| x == 0).unwrap_or(data.len());
    String::from_utf16_lossy(&data[..n])
}

#[derive(Clone)]
struct Icon {
    window: u32,
    id: u32,
    guid: Option<[u32; 4]>,
    native: u32,
    callback: u32,
    version: u32,
    hidden: bool,
    image: Option<[u32; 256]>,
    tip: String,
}

impl Icon {
    fn visible(&self) -> bool {
        !self.hidden && self.image.is_some()
    }

    fn remove(&self, client: &TrayClient) {
        if self.visible() {
            client.remove_icon(self.native);
        }
    }

    fn click(&self, surface: &Surface, x: u32, y: u32) {
        if self.callback == 0 || !self.visible() {
            return;
        }
        let send = |event| {
            let (w, l) = if self.version == 4 {
                ((x & 0xffff) | (y << 16), (self.id << 16) | event)
            } else {
                (self.id, event)
            };
            surface.push_to(self.window, self.callback, w, l);
        };
        send(WM_LBUTTONDOWN);
        send(WM_LBUTTONUP);
        if self.version == 4 {
            send(NIN_SELECT);
        }
    }
}

struct Tray {
    client: TrayClient,
    icons: Vec<Icon>,
    serial: u32,
}

impl Tray {
    fn handle(&mut self, op: u32, window: u32, packet: &Packet) -> Result<(), u32> {
        let flags = packet.flags;
        let guid = (flags & NIF_GUID != 0).then_some(packet.guid);
        if window == 0 || guid == Some([0; 4]) || flags & !255 != 0 {
            return Err(87);
        }
        let index = self.icons.iter().position(|i| {
            window == i.window && guid == i.guid && (guid.is_some() || packet.id == i.id)
        });
        if op == 1 && index.is_some() {
            return Err(183);
        }
        if op != 1 && index.is_none() {
            return Err(1168);
        }
        if let Some(i) = index {
            match op {
                2 => {}
                3 => {
                    self.icons.swap_remove(i).remove(&self.client);
                    return Ok(());
                }
                5 if matches!(packet.version, 0 | 3 | 4) => {
                    self.icons[i].version = packet.version;
                    return Ok(());
                }
                _ => return Err(50),
            }
        }
        if flags & NIF_MESSAGE != 0 && !(0x400..=0xffff).contains(&packet.callback) {
            return Err(87);
        }
        let mut item = if let Some(i) = index {
            self.icons[i].clone()
        } else {
            if self.icons.len() >= 32 {
                return Err(8);
            }
            self.serial = self.serial.wrapping_add(1);
            Icon {
                window,
                id: packet.id,
                guid,
                native: self.serial,
                callback: 0,
                version: 0,
                hidden: false,
                image: None,
                tip: String::new(),
            }
        };
        let was_visible = item.visible();
        if flags & NIF_MESSAGE != 0 {
            item.callback = packet.callback;
        }
        if flags & NIF_ICON != 0 {
            item.image = Some(packet.image);
        }
        if flags & NIF_TIP != 0 {
            item.tip = text(&packet.tip);
        }
        if flags & NIF_STATE != 0 && packet.mask & 1 != 0 {
            item.hidden = packet.state & 1 != 0;
        }
        // A failed update must leave the previous registration intact.
        if item.visible() {
            if !was_visible || flags & NIF_ICON != 0 {
                if !self
                    .client
                    .try_set_icon(item.native, item.image.as_ref().unwrap())
                {
                    return Err(8);
                }
            }
        } else if was_visible {
            self.client.remove_icon(item.native);
        }
        if flags & NIF_INFO != 0 && packet.info[0] != 0 {
            let title = text(&packet.title);
            let name = if !title.is_empty() {
                &title
            } else if !item.tip.is_empty() {
                &item.tip
            } else {
                "WXE"
            };
            self.client
                .show_notification(name, &text(&packet.info), item.image.as_ref(), 0);
        }
        if let Some(i) = index {
            self.icons[i] = item;
        } else {
            self.icons.push(item);
        }
        Ok(())
    }

    fn dispatch(&mut self, op: u32, surface: &Surface) -> u32 {
        let cmd = &surface.command;
        let window = cmd.target.load(Ordering::Relaxed);
        if op == TRAY_RELEASE_WINDOW {
            self.icons.retain(|icon| {
                if icon.window != window {
                    return true;
                }
                icon.remove(&self.client);
                false
            });
            return 0;
        }
        let mut buf = [0; TRAY_PACKET_BYTES];
        if cmd.read_bytes(&mut buf).map(|p| p.len()) != Some(TRAY_PACKET_BYTES) {
            return 87;
        }
        let packet = unsafe { (buf.as_ptr() as *const Packet).read_unaligned() };
        self.handle(op, window, &packet).err().unwrap_or(0)
    }

    fn run(&mut self, surface: &Surface) {
        while surface.closed.load(Ordering::Acquire) == 0 {
            let seen = news::number();
            let queued = surface.queued();
            while let Some(event) = self.client.poll_event() {
                if event.event_type == EVT_STATUS_ICON_CLICK {
                    if let Some(icon) = self.icons.iter().find(|i| i.native == event.arg1) {
                        icon.click(surface, event.arg2, event.arg3);
                    }
                }
            }
            let cmd = &surface.command;
            let op = cmd.op.load(Ordering::Acquire);
            if op != 0 {
                let error = self.dispatch(op, surface);
                let empty = self.icons.is_empty();
                cmd.result
                    .store(error | ((empty as u32) << 31), Ordering::Relaxed);
                cmd.op.store(0, Ordering::Release);
                news::tell_owner();
                if empty {
                    break;
                }
            }
            if surface.queued() != queued {
                news::tell_owner();
            }
            news::wait(seen, 10); // clicks do not wake this thread
        }
        for item in &self.icons {
            item.remove(&self.client);
        }
    }
}

pub fn run(args: &str) {
    let Some((region, owner)) = args.split_once(' ') else {
        return;
    };
    let (Ok(id), Ok(tid)) = (region.parse::<u32>(), owner.parse::<u32>()) else {
        return;
    };
    let address = ipc::shm_map_transfer(id, tid, PIXELS as u32);
    if address == 0 {
        return;
    }
    let surface = unsafe { &*(address as *const Surface) };
    if let Some(client) = TrayClient::init() {
        let mut tray = Tray {
            client,
            icons: Vec::new(),
            serial: 0,
        };
        tray.run(surface);
    } else {
        surface.closed.store(1, Ordering::Release);
    }
    ipc::shm_unmap(id);
}
