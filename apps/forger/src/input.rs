//! Keys and mouse while the game runs. In menus they go to `menu`, in the world
//! they steer the player or call what `session` can do. Nothing is decided
//! here about what a deed does.

use libanyui_client::KeyEvent;
use libgl_client as gl;

use crate::state::{AppMode, GameState, STATE};
use crate::{block, game, keys, lessons, life, menu, net, pasteboard, physics, player, session, theatre, ui};

/// Listen to the window. The state must be there.
pub fn listen() {
    fn state() -> &'static mut GameState {
        unsafe { STATE.as_mut().unwrap() }
    }
    let (window, canvas) = (&state().window, &state().canvas);
    window.on_blur(|_| {
        let s = state();
        s.inventory_key_down = false;
        s.fly_key_down = false;
        release_mouse(s);
    });
    window.on_key_down(|ke| key_down(state(), ke));
    window.on_key_up(|ke| key_up(state(), ke));
    canvas.on_mouse_down(|x, y, button| press(state(), x, y, button));
    canvas.on_mouse_up(|_x, _y, button| let_go(state(), button));
    canvas.on_wheel(|dz| wheel(state(), dz));
    canvas.on_mouse_delta(|dx, dy| {
        let s = state();
        if s.app_mode == AppMode::InGame && s.intro.is_none() && s.mouse_captured {
            s.player.mouse_move(dx as f32, dy as f32);
        }
    });
}

pub fn capture_mouse(s: &mut GameState) {
    s.mouse_captured = true;
    s.window.set_cursor_visible(false);
    gl::set_cursor_captured(true);
}

pub fn release_mouse(s: &mut GameState) {
    s.player.clear_keys();
    s.mining_active = false;
    game::reset_mining(s);
    if !s.mouse_captured {
        return;
    }
    s.mouse_captured = false;
    s.window.set_cursor_visible(true);
    gl::set_cursor_captured(false);
}

fn key_down(s: &mut GameState, ke: &KeyEvent) {
    if s.intro.is_some() {
        if matches!(ke.keycode, libanyui_client::KEY_ESCAPE | libanyui_client::KEY_SPACE | libanyui_client::KEY_ENTER) {
            crate::intro::finish(s);
        }
        return;
    }
    if s.app_mode != AppMode::InGame {
        if ke.keycode == libanyui_client::KEY_ESCAPE || ke.keycode == keys::F1 && s.app_mode == AppMode::Keys {
            menu::back(s);
        } else if ke.keycode == keys::F1 {
            menu::show_keys(s);
        } else if ke.ctrl() && !ke.altgr() && matches!(ke.char_code, 0x16 | 0x56 | 0x76) {
            s.menu.paste(pasteboard::paste());
        } else {
            s.menu.key(ke.keycode, ke.char_code);
        }
        return;
    }

    let ch = ke.char_code;
    if !s.backpack && typed(s, ke.keycode, ch) {
        return;
    }
    if s.vitals.dead.is_some() {
        match ke.keycode {
            libanyui_client::KEY_ENTER => crate::death::end(s),
            libanyui_client::KEY_ESCAPE => {
                release_mouse(s);
                menu::pause(s);
            }
            _ => {}
        }
        return;
    }
    if ke.keycode == keys::F1 {
        s.backpack = false;
        s.lab = None;
        release_mouse(s);
        menu::show_keys(s);
        return;
    }
    if ke.keycode == libanyui_client::KEY_ENTER && !s.backpack && s.sheet.is_none() && s.demo.is_none() && !theatre::reads(s) && s.lessons.next().is_some() {
        s.lessons.done = lessons::ALL;
        s.settings.keep_lessons(s.lessons.done);
        return;
    }
    if s.backpack && s.lab.is_none() && seek(s, ke) {
        return;
    }
    if ch == b'e' as u32 || ch == b'E' as u32 {
        if !s.inventory_key_down {
            s.inventory_key_down = true;
            s.backpack = !s.backpack;
            s.lab = None;
            if s.backpack {
                game::learn(s, lessons::Deed::Supplies);
                release_mouse(s);
            } else {
                capture_mouse(s);
            }
        }
        return;
    }
    if s.backpack && ke.keycode == libanyui_client::KEY_ESCAPE {
        s.backpack = false;
        return;
    }
    if s.backpack && !(b'1' as u32..=b'9' as u32).contains(&ch) {
        return;
    }
    match ch {
        c if c == b'w' as u32 || c == b'W' as u32 => {
            s.player.gait.press(s.player.forward, anyos_std::sys::uptime_ms());
            s.player.forward = true;
        }
        c if c == b's' as u32 || c == b'S' as u32 => s.player.backward = true,
        c if c == b'a' as u32 || c == b'A' as u32 => s.player.left = true,
        c if c == b'd' as u32 || c == b'D' as u32 => s.player.right = true,
        c if c == b' ' as u32 => {
            s.player.jump = true;
            // Here, as a short tap may be over before the next step.
            game::learn(s, lessons::Deed::Jump);
        }
        c if c == b'f' as u32 || c == b'F' as u32 => s.player.ascend = true,
        c if c == b'c' as u32 || c == b'C' as u32 => s.player.descend = true,
        c if c == b'q' as u32 || c == b'Q' as u32 => session::toss(s),
        c if c == b'g' as u32 || c == b'G' as u32 => {
            if s.fly_key_down || s.vitals.survival {
                return;
            }
            s.fly_key_down = true;
            s.player.toggle_fly();
        }
        c if (b'1' as u32..=b'9' as u32).contains(&c) => {
            s.inventory.set_selected_slot((c - b'1' as u32) as usize);
            game::sync_selected_block(&s.inventory, &mut s.player);
        }
        _ => match ke.keycode {
            libanyui_client::KEY_ESCAPE if s.sheet.is_some() => s.sheet = None,
            libanyui_client::KEY_ESCAPE if theatre::close(s) => {}
            libanyui_client::KEY_ESCAPE => {
                release_mouse(s);
                menu::pause(s);
            }
            libanyui_client::KEY_LEFT => s.player.look_left = true,
            libanyui_client::KEY_RIGHT => s.player.look_right = true,
            libanyui_client::KEY_UP => s.player.look_up = true,
            libanyui_client::KEY_DOWN => s.player.look_down = true,
            _ => {}
        },
    }
}

/// Keys for the search in the bag. False if the key is for something else.
fn seek(s: &mut GameState, ke: &KeyEvent) -> bool {
    use libanyui_client::{KEY_BACKSPACE, KEY_ENTER, KEY_ESCAPE, KEY_TAB};
    let command = ke.ctrl() && !ke.altgr();
    if ke.keycode == KEY_TAB {
        s.seek.writes = !s.seek.writes;
        return true;
    }
    if !s.seek.writes {
        return false;
    }
    match ke.keycode {
        // With fingers the cross sends this, and that shuts the bag at once.
        KEY_ESCAPE if crate::touch::on() => return false,
        KEY_ESCAPE => {
            s.seek.text.clear();
            s.seek.writes = false;
        }
        KEY_ENTER => s.seek.writes = false,
        KEY_BACKSPACE => {
            s.seek.text.pop();
        }
        _ if command && matches!(ke.char_code, 0x16 | 0x56 | 0x76) => pasteboard::paste().chars().for_each(|c| s.seek.write(c)),
        _ if command || ke.char_code == 0 => {}
        _ => {
            if let Some(c) = char::from_u32(ke.char_code) {
                s.seek.write(c);
            }
        }
    }
    true
}

fn key_up(s: &mut GameState, ke: &KeyEvent) {
    if s.intro.is_some() { return; }
    if s.app_mode != AppMode::InGame {
        return;
    }
    let ch = ke.char_code;
    if ch == b'e' as u32 || ch == b'E' as u32 || ke.keycode == 0x12 {
        s.inventory_key_down = false;
    }
    if ch == b'g' as u32 || ch == b'G' as u32 || ke.keycode == 0x22 {
        s.fly_key_down = false;
    }
    match ch {
        c if c == b'w' as u32 || c == b'W' as u32 => {
            s.player.gait.release();
            s.player.forward = false;
        }
        c if c == b's' as u32 || c == b'S' as u32 => s.player.backward = false,
        c if c == b'a' as u32 || c == b'A' as u32 => s.player.left = false,
        c if c == b'd' as u32 || c == b'D' as u32 => s.player.right = false,
        c if c == b' ' as u32 => s.player.jump = false,
        c if c == b'f' as u32 || c == b'F' as u32 => s.player.ascend = false,
        c if c == b'c' as u32 || c == b'C' as u32 => s.player.descend = false,
        _ => match ke.keycode {
            libanyui_client::KEY_LEFT => s.player.look_left = false,
            libanyui_client::KEY_RIGHT => s.player.look_right = false,
            libanyui_client::KEY_UP => s.player.look_up = false,
            libanyui_client::KEY_DOWN => s.player.look_down = false,
            _ => {}
        },
    }
}

fn press(s: &mut GameState, x: i32, y: i32, button: u32) {
    if s.intro.is_some() {
        if button <= 1 {
            crate::intro::finish(s);
        }
        return;
    }
    if s.app_mode != AppMode::InGame {
        if button <= 1 {
            s.menu.click();
        }
        return;
    }
    if s.vitals.dead.is_some() {
        if crate::death::ready(s) {
            crate::death::end(s);
            capture_mouse(s);
        }
        return;
    }
    if s.backpack {
        if button == 1 {
            if s.lab.is_some() {
                session::operate(s, x, y);
                return;
            }
            if ui::catch(s, x, y) {
                return;
            }
            let (bench, known) = (session::bench(s), theatre::known(s));
            let table = ui::table(s.canvas_w, s.canvas_h, s.page, s.settings.bag);
            if let Some(recipe) = ui::inventory_click(&mut s.inventory, &mut s.page, &mut s.seek, bench, known, &table, x, y) {
                if let Some(client) = s.session.guest() {
                    client.send(net::protocol::ToServer::Craft(recipe as u8));
                }
            }
            game::sync_selected_block(&s.inventory, &mut s.player);
        } else if button == 2 && s.lab.is_none() {
            let table = ui::table(s.canvas_w, s.canvas_h, s.page, s.settings.bag);
            if ui::to_slot(&mut s.inventory, s.page, &s.seek, &table, x, y) {
                game::sync_selected_block(&s.inventory, &mut s.player);
            }
        }
        return;
    }
    if s.terminal.open {
        if button <= 1 {
            ui::terminal::click(s, x, y);
        }
        return;
    }
    if s.tome.is_some() {
        if button <= 1 {
            ui::tome::click(s, x, y);
        }
        return;
    }
    if !s.mouse_captured {
        if button == 1 {
            capture_mouse(s);
        }
        return;
    }
    match button {
        1 if session::hit(s) || session::unrail(s) => {}
        1 => {
            s.mining_active = true;
            game::reset_mining(s);
        }
        2 => place_targeted_block(s),
        _ => {}
    }
}

fn let_go(s: &mut GameState, button: u32) {
    if s.intro.is_some() { return; }
    if button == 0 || button == 1 {
        s.mining_active = false;
        game::reset_mining(s);
    }
    if button != 1 {
        session::reel(s, false);
        session::loose(s);
    }
}

fn wheel(s: &mut GameState, dz: i32) {
    if s.intro.is_some() { return; }
    if s.app_mode != AppMode::InGame {
        s.menu.wheel(-dz.signum());
    } else if s.vitals.dead.is_some() {
        // There is nothing to choose.
    } else if s.backpack && s.lab.is_none() && ui::rolls(s) {
        ui::table::roll(-dz.signum());
    } else if s.backpack {
        // Empty slots as well, as something can be put there now.
        s.inventory.step_slot(-dz.signum());
        game::sync_selected_block(&s.inventory, &mut s.player);
    } else if s.diary.is_some() {
        ui::diary::step(s, -dz.signum());
    } else if s.mouse_captured && dz != 0 {
        s.inventory.select_next_filled(-dz.signum());
        game::sync_selected_block(&s.inventory, &mut s.player);
    }
}

/// The right button: use what is in view, or put down what is in hand.
pub fn place_targeted_block(s: &mut GameState) {
    // A second use can hand over goods in a conversation.
    if s.sheet.is_some() && s.campaign.as_ref().is_some_and(|c| c.tale.is_some()) {
        return;
    }
    if session::reel(s, true) || session::draw(s) {
        return;
    }
    if session::speak(s) || session::care(s) {
        game::sync_selected_block(&s.inventory, &mut s.player);
        return;
    }
    if session::join_craft(s) || session::handle(s) {
        return;
    }
    if session::lift(s) {
        return;
    }
    if session::pour(s) {
        game::sync_selected_block(&s.inventory, &mut s.player);
        return;
    }
    let ([ex, ey, ez], yaw, pitch) = session::sight(s);
    if let Some(hit) = player::raycast(&s.sim.world, ex, ey, ez, yaw, pitch) {
        if session::touch(s, [hit.x, hit.y, hit.z]) {
            return;
        }
        if session::cast(s) || session::eat(s) || session::wear(s) {
            return;
        }
        let vehicle = s.inventory.selected_block().is_some_and(block::is_vehicle);
        let rail = block::item(s.sim.world.get_block(hit.x, hit.y, hit.z)) == block::RAIL;
        session::put(s, if vehicle && rail { [hit.x, hit.y, hit.z] } else { [hit.prev_x, hit.prev_y, hit.prev_z] });
        game::sync_selected_block(&s.inventory, &mut s.player);
    } else if !session::cast(s) && !session::eat(s) {
        session::wear(s);
    }
}

/// Keys while a line is written or an order chosen. False if the key is for
/// the game.
pub fn typed(s: &mut GameState, key: u32, ch: u32) -> bool {
    use libanyui_client::{KEY_BACKSPACE, KEY_DOWN, KEY_ENTER, KEY_ESCAPE, KEY_TAB, KEY_UP};
    use session::console;
    if s.terminal.open {
        crate::terminal::key(s, key, ch);
        return true;
    }
    if s.tome.is_some() {
        crate::tome::key(s, key, ch);
        return true;
    }
    if let Some(line) = &mut s.chat {
        match key {
            KEY_ESCAPE => s.chat = None,
            KEY_ENTER => console::send(s),
            KEY_TAB => console::complete(s),
            KEY_UP => console::leaf(s, true),
            KEY_DOWN => console::leaf(s, false),
            KEY_BACKSPACE => {
                line.pop();
            }
            _ => {
                if let Some(c) = char::from_u32(ch).filter(|c| ch != 0 && !c.is_control()) {
                    if line.len() + c.len_utf8() <= net::protocol::CHAT {
                        line.push(c);
                    }
                }
            }
        }
        return true;
    }
    if s.vitals.dead.is_some() {
        // Only words to the others are left.
        let writes = s.session.online() && (ch == 't' as u32 || ch == 'T' as u32);
        if writes {
            console::write(s, "");
        }
        return writes;
    }
    if s.diary.is_some() {
        match key {
            KEY_ESCAPE => s.diary = None,
            KEY_ENTER => ui::diary::pin(s),
            KEY_UP => ui::diary::step(s, -1),
            KEY_DOWN => ui::diary::step(s, 1),
            _ if ch == 'j' as u32 || ch == 'J' as u32 => s.diary = None,
            // Walking goes on while one reads.
            _ => return false,
        }
        return true;
    }
    if theatre::asks(s).is_some() {
        let number = ch.wrapping_sub('1' as u32);
        if number < 9 {
            theatre::choose(s, number as u8);
            return true;
        }
    }
    if s.orders {
        let number = ch.wrapping_sub('1' as u32) as usize;
        if let Some(&order) = life::Order::ALL.get(number) {
            session::order(s, order);
        } else if number == life::Order::ALL.len() {
            session::call_helper(s);
        } else if key != KEY_ESCAPE && ch != 'h' as u32 && ch != 'H' as u32 {
            // Walking goes on while the list is open.
            return false;
        }
        s.orders = false;
        return true;
    }
    match char::from_u32(ch) {
        Some('t' | 'T') if s.session.online() => console::write(s, ""),
        Some('/') => console::write(s, "/"),
        Some('j' | 'J') if s.campaign.is_some() && !s.backpack => {
            s.sheet = None;
            s.diary = Some(0);
        }
        Some('h' | 'H') if session::engine(s).is_some() => session::call(s, physics::train::Call::Whistle),
        Some('v' | 'V') if s.player.seat.is_some() || s.renderer.under && s.vitals.breath.worn || s.vitals.suit || s.vitals.armour => s.outside = !s.outside,
        Some('x' | 'X') if session::engine(s).is_some() => session::call(s, physics::train::Call::Uncouple),
        Some('m' | 'M') => s.sheet = if s.sheet.is_some() { None } else { Some(ui::chart::Sheet::open(s)) },
        Some('h' | 'H') => match session::helper(s) {
            Some(_) => s.orders = true,
            None => session::call_helper(s),
        },
        _ => return false,
    }
    true
}
