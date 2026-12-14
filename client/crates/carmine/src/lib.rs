//! Carmine. Heads-up hold'em drawn by the Astral Clash motor.
//!
//! Buttons send an action. They do not set cards, the pot, or the winner.

mod players;
mod props;
mod rules;
mod session;
mod table_scene;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod preview;

use std::sync::Arc;

use glam::{Mat4, Vec3};
use motor_core::{perspective_webgpu, Clock, FrameView};
use motor_gpu::{Align, UiList, UiRect};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

use rules::{Action, Card, Snapshot, Table};
use session::Session;
use table_scene::build_scene;

const EDGE: [f32; 4] = [0.86, 0.14, 0.18, 0.95];
const CREAM: [f32; 4] = [0.96, 0.93, 0.88, 1.0];
const DIM: [f32; 4] = [0.62, 0.52, 0.52, 1.0];
const GOLD: [f32; 4] = [0.93, 0.76, 0.38, 1.0];

/// How the table labels chips. Demo keeps the 1000 practice chips.
/// A Ready session maps those same chips onto the wallet's whole STRK balance.
struct Bank {
    demo: bool,
    /// Millionths of STRK represented by the full 1000-chip stack.
    buy_micro: u64,
    tag: String,
    fine: String,
}

impl Bank {
    fn demo() -> Self {
        Self {
            demo: true,
            buy_micro: 0,
            tag: "DEMO  ·  SALDO DE PRUEBA".to_owned(),
            fine: "Fichas falsas. La wallet no entra.".to_owned(),
        }
    }

    fn load() -> Self {
        #[cfg(target_arch = "wasm32")]
        {
            load_bank_from_page().unwrap_or_else(Self::demo)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            Self::demo()
        }
    }

    fn amount(&self, chips: u32) -> String {
        if self.demo {
            return chips.to_string();
        }
        let micro = (chips as u128).saturating_mul(u128::from(self.buy_micro)) / 1000;
        format_strk(micro)
    }

    fn with_unit(&self, chips: u32) -> String {
        let amount = self.amount(chips);
        if self.demo {
            amount
        } else {
            format!("{amount} STRK")
        }
    }

    fn note(&self, note: &str) -> String {
        if self.demo {
            return note.to_owned();
        }
        for prefix in ["Apuestas ", "Subes a "] {
            if let Some(raw) = note.strip_prefix(prefix).and_then(|text| text.strip_suffix('.')) {
                if let Ok(chips) = raw.parse::<u32>() {
                    return format!("{prefix}{}.", self.with_unit(chips));
                }
            }
        }
        for seat in 1..rules::MAX_SEATS {
            for verb in [" apuesta ", " sube a "] {
                let prefix = format!("{}{verb}", rules::seat_name(seat));
                if let Some(raw) = note.strip_prefix(&prefix).and_then(|text| text.strip_suffix('.')) {
                    if let Ok(chips) = raw.parse::<u32>() {
                        return format!("{prefix}{}.", self.with_unit(chips));
                    }
                }
            }
        }
        note.to_owned()
    }
}

fn format_strk(micro: u128) -> String {
    let whole = micro / 1_000_000;
    let frac = (micro % 1_000_000) as u32;
    if frac == 0 {
        return whole.to_string();
    }
    let digits = format!("{frac:06}");
    let trimmed = digits.trim_end_matches('0');
    format!("{whole}.{trimmed}")
}

#[cfg(target_arch = "wasm32")]
fn load_bank_from_page() -> Option<Bank> {
    let win = web_sys::window()?;
    let key = wasm_bindgen::JsValue::from_str("__carmineBank");
    let val = js_sys::Reflect::get(&win, &key).ok()?;
    if val.is_undefined() || val.is_null() {
        return None;
    }
    let demo = js_sys::Reflect::get(&val, &wasm_bindgen::JsValue::from_str("demo"))
        .ok()
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    if demo {
        return Some(Bank::demo());
    }
    let buy = js_sys::Reflect::get(&val, &wasm_bindgen::JsValue::from_str("buyMicro"))
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    if !(buy.is_finite() && buy >= 1.0) {
        return Some(Bank::demo());
    }
    let mut tag = js_sys::Reflect::get(&val, &wasm_bindgen::JsValue::from_str("tag"))
        .ok()
        .and_then(|v| v.as_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "READY".to_owned());
    if tag.chars().count() > 42 {
        tag = tag.chars().take(42).collect();
    }
    Some(Bank {
        demo: false,
        buy_micro: buy.min(9_007_199_254_740_991.0) as u64,
        tag,
        fine: "Saldo inicial. La mesa no paga la wallet.".to_owned(),
    })
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
enum Boot {
    Ready(Box<Session>),
    Failed(String),
}

#[derive(Clone, Copy, Debug)]
enum Click {
    Fold,
    CheckCall,
    Min,
    Half,
    Pot,
    AllIn,
    Next,
}

struct Talk {
    text: String,
    age: f32,
    hold: f32,
}

struct App {
    session: Option<Session>,
    table: Table,
    stage_dirty: bool,
    bank: Bank,
    ui: UiList,
    hits: Vec<(UiRect, Click)>,
    cursor: [f32; 2],
    clock: Clock,
    time: f32,
    bot_delay: f32,
    think_need: f32,
    flash: String,
    /// Seconds since the table opened. The first beat keeps the room camera.
    room_time: f32,
    /// 0 is the room shot, 1 looks down at the felt.
    cam: f32,
    seen_hand: u32,
    seen_board: usize,
    seen_pot: u32,
    seen_stack: u32,
    seen_done: bool,
    seen_say: u32,
    speech: [Option<Talk>; rules::MAX_SEATS],
    acts: [players::Act; rules::MAX_SEATS],
    act_serial: u32,
    seen_act_hand: u32,
    /// Smaller body motion when the page asks for less movement.
    gain: f32,
    init_started: bool,
    #[cfg(target_arch = "wasm32")]
    proxy: Option<winit::event_loop::EventLoopProxy<Boot>>,
}

impl App {
    fn new() -> Self {
        let bank = Bank::load();
        let mut table = Table::new();
        if !bank.demo {
            table.lock_stakes();
        }
        Self {
            session: None,
            table,
            stage_dirty: true,
            bank,
            ui: UiList::new(),
            hits: Vec::new(),
            cursor: [0.0, -1.0],
            clock: Clock::new(),
            time: 0.0,
            bot_delay: 0.0,
            think_need: 0.0,
            flash: String::new(),
            room_time: 0.0,
            cam: 0.0,
            seen_hand: 0,
            seen_board: 0,
            seen_pot: 0,
            seen_stack: 1000,
            seen_done: false,
            seen_say: 0,
            speech: std::array::from_fn(|_| None),
            acts: [players::Act::idle(); rules::MAX_SEATS],
            act_serial: 1,
            seen_act_hand: 0,
            gain: if less_motion() { 0.32 } else { 1.0 },
            init_started: false,
            #[cfg(target_arch = "wasm32")]
            proxy: None,
        }
    }

    fn click_at(&mut self, cursor: [f32; 2]) {
        if let Some((_, click)) = self
            .hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(cursor[0], cursor[1]))
            .copied()
        {
            self.press(click);
        }
    }

    fn press(&mut self, click: Click) {
        let done = self.table.snapshot().done;
        let ok = match click {
            Click::Next => self.table.next_hand(),
            Click::Fold if !done => self.table.act(Action::Fold),
            Click::CheckCall if !done => {
                let snap = self.table.snapshot();
                if snap.to_call == 0 {
                    self.table.act(Action::Check)
                } else {
                    self.table.act(Action::Call)
                }
            }
            Click::Min if !done => self.table.act(Action::RaiseMin),
            Click::Half if !done => self.table.act(Action::RaiseHalf),
            Click::Pot if !done => self.table.act(Action::RaisePot),
            Click::AllIn if !done => self.table.act(Action::AllIn),
            _ => false,
        };
        self.stage_dirty |= ok;
        if ok {
            play_sound(match click {
                Click::Fold => "fold",
                Click::CheckCall => "check",
                Click::Min | Click::Half | Click::Pot | Click::AllIn => "raise",
                Click::Next => "ui",
            });
        }
        self.flash = if ok {
            String::new()
        } else {
            play_sound("ui");
            "Esa jugada no vale.".to_owned()
        };
    }

    fn on_key(&mut self, code: KeyCode) {
        let snap = self.table.snapshot();
        if snap.dealing {
            return;
        }
        if snap.done {
            if matches!(code, KeyCode::KeyN | KeyCode::Enter) && !snap.session_over {
                self.press(Click::Next);
            }
            return;
        }
        if snap.turn != 0 {
            return;
        }
        let click = match code {
            KeyCode::KeyF => Click::Fold,
            KeyCode::KeyC | KeyCode::Space => Click::CheckCall,
            KeyCode::KeyR => Click::Min,
            KeyCode::KeyH => Click::Half,
            KeyCode::KeyP => Click::Pot,
            KeyCode::KeyA => Click::AllIn,
            _ => return,
        };
        self.press(click);
    }

    fn pointer_cursor(&self) -> [f32; 2] {
        let Some(session) = self.session.as_ref() else {
            return self.cursor;
        };
        let (width, height, _) = present_size(session.window());
        let inner = session.window().inner_size();
        let sx = width as f32 / inner.width.max(1) as f32;
        let sy = height as f32 / inner.height.max(1) as f32;
        [self.cursor[0] * sx, self.cursor[1] * sy]
    }

    fn frame(&mut self) {
        if self.session.is_none() {
            return;
        }
        let dt = self.clock.tick();
        self.time += dt;
        self.room_time += dt;
        let waiting_on_bot = self.table.snapshot().turn != 0 && !self.table.snapshot().done;
        if self.table.dealing() {
            self.bot_delay += dt;
            if self.bot_delay >= 0.9 {
                self.bot_delay = 0.0;
                self.think_need = 0.0;
                self.stage_dirty |= self.table.deal_next();
                self.flash.clear();
            }
        } else if waiting_on_bot {
            if self.think_need == 0.0 {
                self.think_need = self.table.think_seconds();
            }
            self.bot_delay += dt;
            if self.bot_delay >= self.think_need {
                self.bot_delay = 0.0;
                self.think_need = 0.0;
                self.stage_dirty |= self.table.bot_act();
                self.flash.clear();
            }
        } else {
            self.bot_delay = 0.0;
            self.think_need = 0.0;
        }

        let snap = self.table.snapshot();
        self.open_hand_acts(&snap);
        self.hear(&snap, dt);
        self.drive_acts(&snap, dt);
        self.note_sounds(&snap);
        let want_cam = if self.room_time > 2.2 && !snap.done { 1.0 } else { 0.0 };
        let ease = 1.0 - (-dt * 2.15).exp();
        let previous_cam = self.cam;
        self.cam += (want_cam - self.cam) * ease;
        if (previous_cam < 0.45) != (self.cam < 0.45) {
            play_sound("whoosh");
        }
        let mouth = self.mouths();
        let session = self.session.as_mut().expect("session");
        if self.stage_dirty {
            session.set_stage(&build_scene(&snap), &snap);
            self.stage_dirty = false;
        }
        session.pose_players(self.time, &self.acts, self.gain, mouth);
        let heads = session.heads();

        let (width, height, scale) = present_size(session.window());
        let inner = session.window().inner_size();
        let sx = width as f32 / inner.width.max(1) as f32;
        let sy = height as f32 / inner.height.max(1) as f32;
        let cursor = [self.cursor[0] * sx, self.cursor[1] * sy];
        session.resize(width, height);
        let w = width as f32;
        let h = height as f32;
        self.ui.clear();
        self.hits.clear();
        draw_ui(
            &mut self.ui,
            &mut self.hits,
            &snap,
            &self.flash,
            w,
            h,
            scale,
            cursor,
            self.time,
            &self.bank,
            safe_insets(scale),
            &self.speech,
            heads,
            self.cam,
        );
        session.set_ui(&mut self.ui);

        let frame = table_view(w, h, scale, self.time, dt, self.cam);
        if let Err(error) = session.render(&frame) {
            log::warn!("frame: {error:#}");
        }
        session.window().request_redraw();
    }
}

fn table_view(w: f32, h: f32, scale: f32, time: f32, dt: f32, cam: f32) -> FrameView {
    let aspect = (w / h.max(1.0)).clamp(0.42, 2.6);
    let portrait = aspect < 1.0;
    let short = h / scale.max(1.0) < 560.0;
    // The room shot is the wide bar view. Play lifts the camera over the felt
    // so the hole cards and the board stay readable.
    let room_eye = if portrait {
        Vec3::new(0.0, 4.35, 6.85)
    } else if short {
        Vec3::new(0.0, 2.95, 6.7)
    } else {
        Vec3::new(0.0, 3.05, 7.0)
    };
    let room_target = if portrait {
        Vec3::new(0.0, 0.92, -0.35)
    } else {
        Vec3::new(0.0, 1.0, -0.2)
    };
    // Stay under the ceiling at 4.35 and sit behind the near seat so the nine
    // players and the felt share the frame.
    let play_eye = if portrait {
        Vec3::new(0.0, 4.16, 4.35)
    } else {
        Vec3::new(0.0, 4.12, 4.2)
    };
    let play_target = if portrait {
        Vec3::new(0.0, 0.48, 0.2)
    } else {
        Vec3::new(0.0, 0.52, 0.18)
    };
    let t = cam.clamp(0.0, 1.0);
    let t = t * t * (3.0 - 2.0 * t);
    let eye = room_eye.lerp(play_eye, t);
    let target = room_target.lerp(play_target, t);
    let room_half: f32 = if portrait {
        2.95
    } else if short {
        2.45
    } else {
        2.35
    };
    let play_half: f32 = if portrait { 8.15 } else { 3.32 };
    let half_height = room_half + (play_half - room_half) * t;
    let fov = 2. * (half_height.max(1.35 / aspect) / eye.distance(target)).atan();
    FrameView {
        view: Mat4::look_at_rh(eye, target, Vec3::Y),
        proj: perspective_webgpu(fov, aspect, 0.08, 48.0),
        eye,
        time,
        dt,
    }
}

impl App {
    fn hear(&mut self, snap: &Snapshot, dt: f32) {
        for talk in &mut self.speech {
            if let Some(line) = talk {
                line.age += dt;
                if line.age >= line.hold {
                    *talk = None;
                }
            }
        }
        if snap.say_no == self.seen_say {
            return;
        }
        self.seen_say = snap.say_no;
        if snap.say.starts_with("Empate") {
            for seat in 0..rules::MAX_SEATS {
                if snap.live[seat] && !snap.folded[seat] {
                    self.begin_act(seat, players::Gesture::Win, 0.0);
                }
            }
            let text = snap
                .say
                .strip_prefix("Empate con ")
                .and_then(|hand| hand.strip_suffix('.'))
                .map(|hand| format!("Empate con {hand}"))
                .unwrap_or_else(|| "Empate".to_owned());
            for talk in &mut self.speech {
                *talk = Some(Talk {
                    text: text.clone(),
                    age: 0.0,
                    hold: 1.7,
                });
            }
        } else if let Some((who, text)) = spoken(&snap.say, snap, &self.bank) {
            let hold = (1.7 + text.chars().count() as f32 * 0.07).clamp(2.1, 3.2);
            self.speech[who] = Some(Talk {
                text: text.clone(),
                age: 0.0,
                hold,
            });
            if let Some(kind) = gesture_of(&text) {
                self.begin_act(who, kind, 0.0);
            }
        }
    }

    fn begin_act(&mut self, seat: usize, kind: players::Gesture, age: f32) {
        if seat >= rules::MAX_SEATS {
            return;
        }
        let salt = self
            .session
            .as_ref()
            .map(|session| session.salt(seat))
            .unwrap_or(seat as u8);
        let variant = players::pick_variant(seat, salt, kind, self.act_serial, self.acts[seat].variant);
        self.act_serial = self.act_serial.wrapping_add(1);
        self.acts[seat] = players::Act { kind, age, variant };
    }

    fn open_hand_acts(&mut self, snap: &Snapshot) {
        if snap.hand_no == self.seen_act_hand {
            return;
        }
        self.seen_act_hand = snap.hand_no;
        for seat in 0..rules::MAX_SEATS {
            self.acts[seat] = players::Act::idle();
            if snap.live[seat] {
                self.begin_act(seat, players::Gesture::Deal, -(seat as f32) * 0.055);
            }
        }
    }

    fn drive_acts(&mut self, snap: &Snapshot, dt: f32) {
        for seat in 0..rules::MAX_SEATS {
            self.acts[seat].age += dt;
            let kind = self.acts[seat].kind;
            if kind == players::Gesture::Think
                && (snap.turn != seat || snap.done || snap.dealing || snap.folded[seat])
            {
                self.acts[seat] = players::Act::idle();
                continue;
            }
            let span = players::gesture_span(kind);
            if !span.is_finite() || self.acts[seat].age < span {
                continue;
            }
            if matches!(kind, players::Gesture::Fold | players::Gesture::AllIn) && !snap.done {
                continue;
            }
            let thinking = snap.turn == seat && !snap.done && !snap.dealing && !snap.folded[seat];
            if thinking {
                self.begin_act(seat, players::Gesture::Think, 0.0);
            } else {
                self.acts[seat] = players::Act::idle();
            }
        }
        if !snap.done && !snap.dealing && snap.turn < rules::MAX_SEATS && !snap.folded[snap.turn] {
            let seat = snap.turn;
            if self.acts[seat].kind == players::Gesture::Idle {
                self.begin_act(seat, players::Gesture::Think, 0.0);
            }
        }
        if snap.done {
            for seat in 0..rules::MAX_SEATS {
                if self.acts[seat].kind == players::Gesture::Think {
                    self.acts[seat] = players::Act::idle();
                }
            }
        }
    }

    fn mouths(&self) -> [f32; rules::MAX_SEATS] {
        let mut mouth = [0.0; rules::MAX_SEATS];
        for (i, talk) in self.speech.iter().enumerate() {
            if let Some(line) = talk {
                mouth[i] = players::mouth_weight(line.age, line.hold);
            }
        }
        mouth
    }

    fn note_sounds(&mut self, snap: &Snapshot) {
        if snap.hand_no != self.seen_hand {
            self.seen_hand = snap.hand_no;
            self.seen_board = 0;
            self.seen_done = false;
            play_sound("deal");
        }
        if snap.board.len() > self.seen_board {
            self.seen_board = snap.board.len();
            play_sound("deal");
        }
        if snap.pot > self.seen_pot {
            self.seen_pot = snap.pot;
            play_sound("chip");
        } else {
            self.seen_pot = snap.pot;
        }
        if snap.done && !self.seen_done {
            self.seen_done = true;
            if snap.stacks[0] > self.seen_stack {
                play_sound("win");
            } else if snap.stacks[0] < self.seen_stack {
                play_sound("lose");
            }
        }
        if !snap.done {
            self.seen_stack = snap.stacks[0];
        }
    }
}

fn play_sound(kind: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(window) = web_sys::window() {
            let key = wasm_bindgen::JsValue::from_str("__carmineSound");
            if let Ok(value) = js_sys::Reflect::get(&window, &key) {
                if let Ok(func) = wasm_bindgen::JsCast::dyn_into::<js_sys::Function>(value) {
                    let _ = func.call1(&window, &wasm_bindgen::JsValue::from_str(kind));
                }
            }
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = kind;
    }
}

fn safe_insets(scale: f32) -> [f32; 4] {
    let _ = scale;
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(win) = web_sys::window() {
            let key = wasm_bindgen::JsValue::from_str("__carmineInsets");
            if let Ok(val) = js_sys::Reflect::get(&win, &key) {
                let read = |name: &str| {
                    js_sys::Reflect::get(&val, &wasm_bindgen::JsValue::from_str(name))
                        .ok()
                        .and_then(|item| item.as_f64())
                        .unwrap_or(0.0) as f32
                };
                return [read("top"), read("right"), read("bottom"), read("left")];
            }
        }
    }
    [0.0; 4]
}

fn present_size(window: &Window) -> (u32, u32, f32) {
    let reported = (window.scale_factor() as f32).max(1.0);
    let inner = window.inner_size();
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(canvas) = document_canvas() {
            // winit pins the canvas to the boot size in pixels. Put it back on the viewport
            // every frame so a resize or a phone rotation changes the bitmap.
            let style = canvas.style();
            let _ = style.set_property("width", "100%");
            let _ = style.set_property("height", "100%");
            let dpr = web_sys::window()
                .map(|win| win.device_pixel_ratio() as f32)
                .unwrap_or(reported)
                .clamp(1.0, 2.0);
            let css_w = canvas.client_width().max(1) as f32;
            let css_h = canvas.client_height().max(1) as f32;
            let width = (css_w * dpr).round().max(1.0) as u32;
            let height = (css_h * dpr).round().max(1.0) as u32;
            if canvas.width() != width {
                canvas.set_width(width);
            }
            if canvas.height() != height {
                canvas.set_height(height);
            }
            return (width, height, dpr);
        }
    }
    (inner.width.max(1), inner.height.max(1), reported)
}

#[cfg(target_arch = "wasm32")]
fn document_canvas() -> Option<web_sys::HtmlCanvasElement> {
    use wasm_bindgen::JsCast;
    let doc = web_sys::window()?.document()?;
    doc.get_element_by_id("carmine-canvas")?
        .dyn_into()
        .ok()
}

impl ApplicationHandler<Boot> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.init_started {
            return;
        }
        self.init_started = true;
        #[allow(unused_mut)]
        let mut attrs = Window::default_attributes().with_title("Carmine");
        #[cfg(not(target_arch = "wasm32"))]
        {
            attrs = attrs.with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
        }
        #[cfg(target_arch = "wasm32")]
        {
            use wasm_bindgen::JsCast;
            use winit::platform::web::WindowAttributesExtWebSys;
            if let Some(win) = web_sys::window() {
                if let Some(doc) = win.document() {
                    if let Some(el) = doc.get_element_by_id("carmine-canvas") {
                        if let Ok(canvas) = el.dyn_into::<web_sys::HtmlCanvasElement>() {
                            attrs = attrs.with_canvas(Some(canvas));
                        }
                    }
                }
            }
        }
        let window = match event_loop.create_window(attrs) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                log::error!("window: {error}");
                event_loop.exit();
                return;
            }
        };
        let display = event_loop.owned_display_handle();
        let scene = build_scene(&self.table.snapshot());
        #[cfg(not(target_arch = "wasm32"))]
        match pollster::block_on(Session::open(display, window, &scene)) {
            Ok(session) => {
                session.window().request_redraw();
                self.session = Some(session);
                self.room_time = 0.0;
                self.cam = 0.0;
            }
            Err(error) => {
                log::error!("gpu: {error:#}");
                event_loop.exit();
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let proxy = self.proxy.clone().expect("event proxy");
            report_web_progress(0.2, "Pidiendo la GPU…");
            wasm_bindgen_futures::spawn_local(async move {
                match Session::open(display, window, &scene).await {
                    Ok(session) => {
                        report_web_progress(1.0, "Mesa lista");
                        let _ = proxy.send_event(Boot::Ready(Box::new(session)));
                    }
                    Err(error) => {
                        let msg = format!("{error:#}");
                        report_web_error(&msg);
                        let _ = proxy.send_event(Boot::Failed(msg));
                    }
                }
            });
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Boot) {
        match event {
            Boot::Ready(session) => {
                session.window().request_redraw();
                self.session = Some(*session);
                self.room_time = 0.0;
                self.cam = 0.0;
                play_sound("table");
            }
            Boot::Failed(msg) => {
                log::error!("gpu: {msg}");
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(_) => {
                if let Some(session) = &mut self.session {
                    let (width, height, _) = present_size(session.window());
                    session.resize(width, height);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = [position.x as f32, position.y as f32];
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if button == MouseButton::Left && state == ElementState::Pressed {
                    self.click_at(self.pointer_cursor());
                }
            }
            WindowEvent::Touch(touch) => {
                self.cursor = [touch.location.x as f32, touch.location.y as f32];
                if touch.phase == winit::event::TouchPhase::Started {
                    self.click_at(self.pointer_cursor());
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state != ElementState::Pressed || event.repeat {
                    return;
                }
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                #[cfg(not(target_arch = "wasm32"))]
                if code == KeyCode::Escape {
                    event_loop.exit();
                    return;
                }
                self.on_key(code);
            }
            WindowEvent::RedrawRequested => self.frame(),
            _ => {}
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn run() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let event_loop = EventLoop::<Boot>::with_user_event().build()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App::new();
    event_loop.run_app(&mut app)?;
    Ok(())
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn wasm_main() {
    use winit::platform::web::EventLoopExtWebSys;

    console_error_panic_hook::set_once();
    let _ = console_log::init_with_level(log::Level::Info);
    let event_loop = EventLoop::<Boot>::with_user_event()
        .build()
        .expect("event loop");
    event_loop.set_control_flow(ControlFlow::Poll);
    let proxy = event_loop.create_proxy();
    let mut app = App::new();
    app.proxy = Some(proxy);
    event_loop.spawn_app(app);
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn report_web_progress(progress: f32, message: &str) {
    if let Some(win) = web_sys::window() {
        let key = wasm_bindgen::JsValue::from_str("__carmineProgress");
        if let Ok(val) = js_sys::Reflect::get(&win, &key) {
            if let Ok(func) = wasm_bindgen::JsCast::dyn_into::<js_sys::Function>(val) {
                let _ = func.call2(
                    &win,
                    &wasm_bindgen::JsValue::from_f64(progress as f64),
                    &wasm_bindgen::JsValue::from_str(message),
                );
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn report_web_error(message: &str) {
    if let Some(win) = web_sys::window() {
        let key = wasm_bindgen::JsValue::from_str("__carmineError");
        if let Ok(val) = js_sys::Reflect::get(&win, &key) {
            if let Ok(func) = wasm_bindgen::JsCast::dyn_into::<js_sys::Function>(val) {
                let _ = func.call1(&win, &wasm_bindgen::JsValue::from_str(message));
            }
        }
    }
}

fn draw_ui(
    ui: &mut UiList,
    hits: &mut Vec<(UiRect, Click)>,
    snap: &Snapshot,
    flash: &str,
    w: f32,
    h: f32,
    scale: f32,
    cursor: [f32; 2],
    time: f32,
    bank: &Bank,
    insets: [f32; 4],
    speech: &[Option<Talk>; rules::MAX_SEATS],
    heads: [Vec3; rules::MAX_SEATS],
    cam: f32,
) {
    let s = scale.clamp(1.0, 2.0);
    let lw = w / s;
    let lh = h / s;
    let m = 16.0;
    let top = insets[0].max(0.0);
    let bottom = insets[2].max(0.0);
    let narrow = lw < 760.0;
    let pulse = 0.55 + (time * 2.2).sin() * 0.15;
    let edge = [EDGE[0], EDGE[1], EDGE[2], 0.55 + pulse * 0.2];

    let board = if snap.board.is_empty() {
        "—".to_owned()
    } else {
        snap.board.iter().map(Card::label).collect::<Vec<_>>().join("  ")
    };
    let head = format!(
        "MANO {}   {}   POZO {}",
        snap.hand_no,
        snap.street.label(),
        bank.with_unit(snap.pot)
    );
    let hero = format!("{}   {}", snap.hero[0].label(), snap.hero[1].label());
    let dealer = rules::seat_name(snap.button).to_uppercase();
    let acting = if !flash.is_empty() {
        flash.to_owned()
    } else if snap.session_over {
        "No hay otra mano".to_owned()
    } else if snap.dealing {
        "REPARTIENDO".to_owned()
    } else if snap.done {
        "MANO CERRADA".to_owned()
    } else {
        format!("{} · {}", rules::seat_name(snap.turn).to_uppercase(), bank.with_unit(snap.stacks[snap.turn]))
    };
    let made = if snap.made.is_empty() {
        String::new()
    } else {
        snap.made.to_uppercase()
    };
    let hero_stack = bank.with_unit(snap.stacks[0]);
    let hero_bet = format!("Apuesta {}", bank.amount(snap.bets[0]));
    let board_line = if snap.board.is_empty() {
        "Sin cartas en la mesa".to_owned()
    } else {
        board
    };

    if narrow {
        let panel_h = if lw < 460.0 { 132.0 } else { 148.0 };
        glass_panel(ui, m * s, (10.0 + top) * s, (lw - m * 2.0) * s, panel_h * s, s, [0.28, 0.12, 0.13, 0.55], [0.06, 0.02, 0.03, 0.62], edge);
        ui.text_shadow(m * s + 14.0 * s, (16.0 + top) * s, 16.0 * s, CREAM, [0.4, 0.02, 0.04, 0.8], Align::Left, "CARMINE");
        ui.text(m * s + 108.0 * s, (18.0 + top) * s, 11.0 * s, GOLD, Align::Left, &bank.tag);
        ui.text((lw - m) * s - 12.0 * s, (18.0 + top) * s, 12.0 * s, GOLD, Align::Right, &format!("BOTÓN {dealer}"));
        ui.text(m * s + 14.0 * s, (40.0 + top) * s, 12.0 * s, GOLD, Align::Left, "TU SALDO");
        ui.text_shadow(m * s + 14.0 * s, (54.0 + top) * s, 28.0 * s, CREAM, [0.15, 0.02, 0.03, 0.7], Align::Left, &hero_stack);
        ui.text((lw - m) * s - 12.0 * s, (62.0 + top) * s, 13.0 * s, CREAM, Align::Right, &hero);
        ui.text(m * s + 14.0 * s, (90.0 + top) * s, 12.0 * s, GOLD, Align::Left, &format!("{hero_bet}   ·   {head}"));
        ui.text(m * s + 14.0 * s, (110.0 + top) * s, 13.0 * s, CREAM, Align::Left, &board_line);
        let noir_y = 16.0 + panel_h + top;
        glass_panel(ui, m * s, noir_y * s, (lw - m * 2.0) * s, 52.0 * s, s, [0.16, 0.08, 0.09, 0.5], [0.05, 0.02, 0.03, 0.58], [0.72, 0.58, 0.42, 0.55]);
        ui.text(m * s + 14.0 * s, (noir_y + 8.0) * s, 12.0 * s, GOLD, Align::Left, "9 EN LA MESA");
        ui.text((lw - m) * s - 12.0 * s, (noir_y + 6.0) * s, 16.0 * s, CREAM, Align::Right, &acting);
    } else {
        let left_w = (lw * 0.24).clamp(250.0, 320.0);
        let right_w = 230.0;
        let avail = (lw - m * 2.0 - left_w - right_w - 32.0).max(220.0);
        let mid_w = avail.min(460.0);
        let mid_x = m + left_w + 16.0 + (avail - mid_w) * 0.5;
        let right_x = lw - m - right_w;
        glass_panel(ui, m * s, (18.0 + top) * s, left_w * s, 148.0 * s, s, [0.32, 0.12, 0.13, 0.58], [0.07, 0.025, 0.03, 0.66], edge);
        ui.text_shadow((m + 16.0) * s, (26.0 + top) * s, 20.0 * s, CREAM, [0.4, 0.02, 0.04, 0.8], Align::Left, "CARMINE");
        ui.text((m + left_w - 16.0) * s, (30.0 + top) * s, 11.0 * s, GOLD, Align::Right, &bank.tag);
        ui.text((m + 16.0) * s, (54.0 + top) * s, 12.0 * s, GOLD, Align::Left, "TU SALDO");
        ui.text_shadow((m + 16.0) * s, (72.0 + top) * s, 32.0 * s, CREAM, [0.18, 0.02, 0.03, 0.75], Align::Left, &hero_stack);
        ui.text((m + 16.0) * s, (110.0 + top) * s, 13.0 * s, CREAM, Align::Left, &format!("{hero}    {hero_bet}"));
        ui.text((m + 16.0) * s, (128.0 + top) * s, 11.0 * s, [0.86, 0.8, 0.72, 1.0], Align::Left, &bank.fine);
        if !made.is_empty() {
            ui.text((m + left_w - 16.0) * s, (112.0 + top) * s, 12.0 * s, GOLD, Align::Right, &made);
        }

        glass_panel(ui, mid_x * s, (18.0 + top) * s, mid_w * s, 86.0 * s, s, [0.2, 0.24, 0.16, 0.5], [0.04, 0.08, 0.05, 0.58], [0.86, 0.74, 0.42, 0.78]);
        ui.text((mid_x + 18.0) * s, (30.0 + top) * s, 12.0 * s, GOLD, Align::Left, &format!("MANO {}", snap.hand_no));
        ui.text((mid_x + mid_w * 0.5) * s, (28.0 + top) * s, 14.0 * s, CREAM, Align::Center, snap.street.label());
        ui.text((mid_x + mid_w - 18.0) * s, (28.0 + top) * s, 14.0 * s, GOLD, Align::Right, &format!("POZO {}", bank.with_unit(snap.pot)));
        ui.text((mid_x + mid_w * 0.5) * s, (58.0 + top) * s, 18.0 * s, CREAM, Align::Center, &board_line);

        glass_panel(ui, right_x * s, (18.0 + top) * s, right_w * s, 108.0 * s, s, [0.16, 0.08, 0.09, 0.55], [0.05, 0.02, 0.03, 0.64], [0.72, 0.58, 0.42, 0.62]);
        ui.text((right_x + 16.0) * s, (28.0 + top) * s, 12.0 * s, GOLD, Align::Left, "MESA");
        ui.text((right_x + right_w - 16.0) * s, (26.0 + top) * s, 12.0 * s, GOLD, Align::Right, &format!("BOTÓN {dealer}"));
        ui.text_shadow((right_x + 16.0) * s, (48.0 + top) * s, 18.0 * s, CREAM, [0.12, 0.02, 0.03, 0.7], Align::Left, &acting);
        ui.text((right_x + 16.0) * s, (82.0 + top) * s, 12.0 * s, CREAM, Align::Left, "9 JUGADORES");
    }

    let frame = table_view(w, h, scale, time, 0.0, cam);
    let hud_floor = if narrow {
        (16.0 + if lw < 460.0 { 132.0 } else { 148.0 } + top + 60.0) * s
    } else {
        (118.0 + top) * s
    };
    for (who, talk) in speech.iter().enumerate() {
        let Some(line) = talk else { continue };
        draw_talk(
            ui,
            &frame,
            heads[who],
            who,
            &line.text,
            line.age,
            line.hold,
            s,
            w,
            h,
            hud_floor,
            cam,
        );
    }

    let call = if snap.call_chips == 0 {
        "PASAR".to_owned()
    } else if snap.stacks[0] <= snap.call_chips {
        format!("ALL IN {}", bank.amount(snap.call_chips))
    } else {
        format!("IGUALAR {}", bank.amount(snap.call_chips))
    };
    let sized = |name: &str, total: u32| -> String {
        if total == 0 {
            name.to_owned()
        } else {
            format!("{name} {}", bank.amount(total))
        }
    };
    let mut labels = vec![
        (sized("NO IR", 0), Click::Fold, true),
        (call, Click::CheckCall, true),
        (
            sized(
                if snap.bets.iter().all(|bet| *bet == 0) && !matches!(snap.street, rules::Street::Preflop) {
                    "APOSTAR"
                } else {
                    "SUBIR"
                },
                snap.min_to,
            ),
            Click::Min,
            snap.min_ok,
        ),
    ];
    let mut quoted = vec![snap.min_to];
    if snap.half_ok || snap.half_to != snap.min_to {
        labels.push((sized("MITAD", snap.half_to), Click::Half, snap.half_ok));
        quoted.push(snap.half_to);
    }
    if snap.pot_ok || !quoted.contains(&snap.pot_to) {
        labels.push((sized("POZO", snap.pot_to), Click::Pot, snap.pot_ok));
        quoted.push(snap.pot_to);
    }
    let all_in_to = snap.stacks[0].saturating_add(snap.bets[0]);
    if snap.all_in_ok || !quoted.contains(&all_in_to) {
        labels.push(("ALL IN".to_owned(), Click::AllIn, snap.all_in_ok));
    }
    let cols = if lw < 700.0 {
        3.0
    } else {
        (labels.len().max(1) as f32).min(6.0)
    };
    let rows = if lw < 700.0 { (labels.len() as f32 / 3.0).ceil().max(1.0) } else { 1.0 };
    let gap = 8.0;
    let bw = ((lw - m * 2.0 - gap * (cols - 1.0)) / cols).clamp(76.0, 156.0);
    let short = lh < 560.0;
    let bh = if rows > 1.0 {
        if short { 40.0 } else { 48.0 }
    } else if short {
        44.0
    } else {
        58.0
    };
    let y0 = lh - bottom - if narrow { 18.0 } else { 14.0 } - rows * bh - (rows - 1.0) * gap;
    let n = labels.len();
    if snap.done {
        if !snap.session_over {
            button(ui, hits, cursor, s, lw * 0.5 - 110.0, y0, 220.0, bh, "SIGUIENTE", true, true, Click::Next);
        }
        return;
    }
    let mine = snap.turn == 0 && !snap.dealing;
    for (i, (label, click, legal)) in labels.into_iter().enumerate() {
        let col = (i % cols as usize) as f32;
        let row = (i / cols as usize) as f32;
        let in_row = ((n as f32) - row * cols).min(cols);
        let row_w = in_row * bw + (in_row - 1.0).max(0.0) * gap;
        let row_x = (lw - row_w) * 0.5;
        let on = mine && legal;
        button(
            ui,
            hits,
            cursor,
            s,
            row_x + col * (bw + gap),
            y0 + row * (bh + gap),
            bw,
            bh,
            &label,
            on,
            on,
            click,
        );
    }
}

fn less_motion() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsCast;
        let Some(window) = web_sys::window() else {
            return false;
        };
        let Ok(func) = js_sys::Reflect::get(&window, &wasm_bindgen::JsValue::from_str("matchMedia"))
        else {
            return false;
        };
        let Ok(func) = func.dyn_into::<js_sys::Function>() else {
            return false;
        };
        let query = wasm_bindgen::JsValue::from_str("(prefers-reduced-motion: reduce)");
        let Ok(list) = func.call1(&window, &query) else {
            return false;
        };
        js_sys::Reflect::get(&list, &wasm_bindgen::JsValue::from_str("matches"))
            .ok()
            .and_then(|value| value.as_bool())
            .unwrap_or(false)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        false
    }
}

fn gesture_of(text: &str) -> Option<players::Gesture> {
    if text.starts_with("Me retiro") {
        Some(players::Gesture::Fold)
    } else if text == "Paso" {
        Some(players::Gesture::Check)
    } else if text == "Igualo" {
        Some(players::Gesture::Call)
    } else if text == "All in" {
        Some(players::Gesture::AllIn)
    } else if text.starts_with("Apuesto") || text.starts_with("Subo") {
        Some(players::Gesture::Raise)
    } else if text.starts_with("Gano") || text.starts_with("Empate") {
        Some(players::Gesture::Win)
    } else {
        None
    }
}

fn spoken(note: &str, snap: &Snapshot, bank: &Bank) -> Option<(usize, String)> {
    let shown = bank.note(note);
    let who = snap.say_seat.min(rules::MAX_SEATS - 1);
    match shown.as_str() {
        "Pasas." => return Some((0, "Paso".to_owned())),
        "Igualas." => return Some((0, "Igualo".to_owned())),
        "All in." => return Some((who, "All in".to_owned())),
        _ => {}
    }
    if shown.starts_with("Te retiras") || shown.contains(" se retira") {
        return Some((who, "Me retiro".to_owned()));
    }
    if let Some(hand) = shown.strip_prefix("Ganas con ").and_then(|text| text.strip_suffix('.')) {
        return Some((0, format!("Gano con {hand}")));
    }
    for seat in 1..rules::MAX_SEATS {
        let prefix = format!("{} gana con ", rules::seat_name(seat));
        if let Some(hand) = shown.strip_prefix(&prefix).and_then(|text| text.strip_suffix('.')) {
            return Some((seat, format!("Gano con {hand}")));
        }
    }
    if shown.starts_with("Ganas ") || shown.contains(" gana ") {
        return Some((who, "Gano".to_owned()));
    }
    for seat in 1..rules::MAX_SEATS {
        let name = rules::seat_name(seat);
        if shown == format!("{name} pasa.") {
            return Some((seat, "Paso".to_owned()));
        }
        if shown == format!("{name} iguala.") {
            return Some((seat, "Igualo".to_owned()));
        }
    }
    for (prefix, verb) in [("Apuestas ", "Apuesto"), ("Subes a ", "Subo a")] {
        if let Some(rest) = shown.strip_prefix(prefix).and_then(|text| text.strip_suffix('.')) {
            return Some((0, format!("{verb} {rest}")));
        }
    }
    for seat in 1..rules::MAX_SEATS {
        for (verb, said) in [(" apuesta ", "Apuesto"), (" sube a ", "Subo a")] {
            let prefix = format!("{}{verb}", rules::seat_name(seat));
            if let Some(rest) = shown.strip_prefix(&prefix).and_then(|text| text.strip_suffix('.')) {
                return Some((seat, format!("{said} {rest}")));
            }
        }
    }
    None
}

fn project(frame: &FrameView, point: Vec3, w: f32, h: f32) -> Option<[f32; 2]> {
    let clip = frame.proj * frame.view * point.extend(1.0);
    if clip.w <= 0.08 {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    Some([(ndc.x * 0.5 + 0.5) * w, (0.5 - ndc.y * 0.5) * h])
}

fn draw_talk(
    ui: &mut UiList,
    frame: &FrameView,
    head: Vec3,
    who: usize,
    text: &str,
    age: f32,
    hold: f32,
    s: f32,
    w: f32,
    h: f32,
    hud_floor: f32,
    cam: f32,
) {
    let projected = project(frame, head + Vec3::Y * 0.16, w, h);
    let on_screen = projected.is_some_and(|[x, y]| {
        x > 36.0 * s && x < w - 36.0 * s && y > hud_floor && y < h - 120.0 * s
    });
    // The play camera looks down at the felt and leaves the faces outside the frame.
    // The bubble still sits on that player's side of the table.
    let angle = who as f32 * std::f32::consts::TAU / rules::MAX_SEATS as f32;
    let seat_x = w * (0.5 + angle.sin() * 0.28);
    let seat_y = if who == 0 {
        (h - 188.0 * s).max(hud_floor + 48.0 * s)
    } else {
        (h * (0.52 - angle.cos() * 0.22)).clamp(hud_floor + 36.0 * s, h - 170.0 * s)
    };
    let [hx, hy] = if cam < 0.55 && on_screen {
        projected.unwrap_or([seat_x, seat_y])
    } else {
        [seat_x.clamp(70.0 * s, w - 70.0 * s), seat_y]
    };
    let fade = ((hold - age) / 0.22).clamp(0.0, 1.0);
    if fade <= 0.02 {
        return;
    }
    let px = 20.0 * s;
    let bw = (text.chars().count() as f32 * 12.0 * s + 36.0 * s).clamp(108.0 * s, 280.0 * s);
    let bh = 46.0 * s;
    let mut x = hx - bw * 0.5;
    let mut y = hy - bh - 26.0 * s;
    if y < hud_floor {
        y = (hy + 16.0 * s).min(h - bh - 110.0 * s);
    }
    x = x.clamp(10.0 * s, (w - bw - 10.0 * s).max(10.0 * s));
    y = y.clamp(8.0 * s, (h - bh - 96.0 * s).max(8.0 * s));
    let edge = [0.92, 0.78, 0.42, 0.75 * fade];
    ui.rounded_rect(
        x,
        y + 3.0 * s,
        bw,
        bh,
        16.0 * s,
        [0.0, 0.0, 0.0, 0.28 * fade],
        0.0,
        [0.0; 4],
    );
    ui.gradient_rect(
        x,
        y,
        bw,
        bh,
        16.0 * s,
        [0.22, 0.08, 0.09, 0.78 * fade],
        [0.07, 0.02, 0.03, 0.86 * fade],
        1.2 * s,
        edge,
    );
    let tail_y = if y + bh < hy { y + bh - 3.0 * s } else { y - 7.0 * s };
    ui.rounded_rect(
        hx - 5.0 * s,
        tail_y,
        10.0 * s,
        10.0 * s,
        5.0 * s,
        [0.16, 0.05, 0.06, 0.8 * fade],
        1.0 * s,
        edge,
    );
    ui.text_shadow(
        x + bw * 0.5,
        y + 12.0 * s,
        px,
        [CREAM[0], CREAM[1], CREAM[2], fade],
        [0.12, 0.02, 0.03, 0.7 * fade],
        Align::Center,
        text,
    );
}

fn glass_panel(
    ui: &mut UiList,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    scale: f32,
    top: [f32; 4],
    bottom: [f32; 4],
    edge: [f32; 4],
) {
    ui.rounded_rect(x, y + 4.0 * scale, w, h, 16.0 * scale, [0.0, 0.0, 0.0, 0.28], 0.0, [0.0; 4]);
    ui.gradient_rect(x, y, w, h, 16.0 * scale, top, bottom, 1.2 * scale, edge);
    ui.rounded_rect(
        x + 10.0 * scale,
        y + 5.0 * scale,
        (w - 20.0 * scale).max(8.0),
        2.0 * scale,
        1.0 * scale,
        [1.0, 0.96, 0.92, 0.28],
        0.0,
        [0.0; 4],
    );
}

fn button(
    ui: &mut UiList,
    hits: &mut Vec<(UiRect, Click)>,
    cursor: [f32; 2],
    scale: f32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &str,
    hot: bool,
    armed: bool,
    click: Click,
) {
    let s = scale.clamp(1.0, 2.0);
    let rect = UiRect::new(x * s, y * s, w * s, h * s);
    let hover = armed && rect.contains(cursor[0], cursor[1]);
    let top = if hot {
        if hover { [1.0, 0.78, 0.76, 0.55] } else { [0.92, 0.55, 0.52, 0.42] }
    } else {
        [0.78, 0.74, 0.72, 0.22]
    };
    let bottom = if hot {
        [0.42, 0.05, 0.08, 0.58]
    } else {
        [0.08, 0.04, 0.05, 0.34]
    };
    let edge = if hover || hot {
        [1.0, 0.86, 0.72, 0.88]
    } else {
        [0.72, 0.62, 0.58, 0.38]
    };
    ui.rounded_rect(
        rect.x,
        rect.y + 5.0 * s,
        rect.w,
        rect.h,
        16.0 * s,
        [0.0, 0.0, 0.0, 0.28],
        0.0,
        [0.0; 4],
    );
    ui.gradient_rect(rect.x, rect.y, rect.w, rect.h, 16.0 * s, top, bottom, 1.3 * s, edge);
    ui.rounded_rect(
        rect.x + 8.0 * s,
        rect.y + 4.0 * s,
        rect.w - 16.0 * s,
        2.0 * s,
        1.0 * s,
        [1.0, 0.96, 0.92, if hot { 0.42 } else { 0.18 }],
        0.0,
        [0.0; 4],
    );
    let ink = if armed { CREAM } else { DIM };
    let font = 14.0 * s;
    ui.text(rect.x + rect.w * 0.5, rect.y + (rect.h - font) * 0.42, font, ink, Align::Center, label);
    if armed {
        hits.push((rect, click));
    }
}

#[cfg(test)]
mod bank_tests {
    use super::Bank;

    #[test]
    fn the_wallet_balance_is_the_whole_stack() {
        let bank = Bank {
            demo: false,
            buy_micro: 12_500_000,
            tag: String::new(),
            fine: String::new(),
        };
        assert_eq!(bank.amount(1000), "12.5");
        assert_eq!(bank.amount(10), "0.125");
        assert_eq!(bank.with_unit(0), "0 STRK");
        assert_eq!(Bank::demo().amount(20), "20");
        assert_eq!(Bank::demo().note("Apuestas 20."), "Apuestas 20.");
        assert_eq!(bank.note("Apuestas 20."), "Apuestas 0.25 STRK.");
        assert_eq!(bank.note("Lía sube a 40."), "Lía sube a 0.5 STRK.");
        assert_eq!(bank.note("Ciegas en el pozo."), "Ciegas en el pozo.");
    }

    #[test]
    fn a_spoken_action_keeps_the_player_and_the_amount() {
        let snap = crate::rules::Table::new().snapshot();
        let bank = Bank::demo();
        assert_eq!(
            super::spoken("Pasas.", &snap, &bank),
            Some((0, "Paso".to_owned()))
        );
        let mut said = snap.clone();
        said.say_seat = 1;
        assert_eq!(
            super::spoken("Lía pasa.", &said, &bank),
            Some((1, "Paso".to_owned()))
        );
        assert_eq!(
            super::spoken("Apuestas 20.", &snap, &bank),
            Some((0, "Apuesto 20".to_owned()))
        );
        said.say_seat = 1;
        assert_eq!(
            super::spoken("Lía sube a 40.", &said, &bank),
            Some((1, "Subo a 40".to_owned()))
        );
        assert_eq!(
            super::spoken("Ganas con pareja.", &snap, &bank),
            Some((0, "Gano con pareja".to_owned()))
        );
        said.say_seat = 1;
        assert_eq!(
            super::spoken("Lía gana con escalera.", &said, &bank),
            Some((1, "Gano con escalera".to_owned()))
        );
        assert_eq!(super::spoken("FLOP", &snap, &bank), None);
    }
}
