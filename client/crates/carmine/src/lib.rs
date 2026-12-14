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
        for (prefix, suffix) in [
            ("Apuestas ", "."),
            ("Subes a ", "."),
            ("Noir apuesta ", "."),
            ("Noir sube a ", "."),
        ] {
            if let Some(rest) = note.strip_prefix(prefix) {
                if let Some(raw) = rest.strip_suffix(suffix) {
                    if let Ok(chips) = raw.parse::<u32>() {
                        return format!("{prefix}{}{suffix}", self.with_unit(chips));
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
        self.flash = if ok {
            String::new()
        } else {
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
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let dt = self.clock.tick();
        self.time += dt;
        let waiting_on_noir = self.table.snapshot().turn == 1 && !self.table.snapshot().done;
        if self.table.dealing() {
            self.bot_delay += dt;
            if self.bot_delay >= 0.9 {
                self.bot_delay = 0.0;
                self.think_need = 0.0;
                self.stage_dirty |= self.table.deal_next();
                self.flash.clear();
            }
        } else if waiting_on_noir {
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
        if self.stage_dirty {
            session.set_stage(&build_scene(&snap), &snap);
            self.stage_dirty = false;
        }
        session.pose_players(self.time, &snap);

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
        );
        session.set_ui(&mut self.ui);

        let frame = table_view(w, h, scale, self.time, dt);
        if let Err(error) = session.render(&frame) {
            log::warn!("frame: {error:#}");
        }
        session.window().request_redraw();
    }
}

fn table_view(w: f32, h: f32, scale: f32, time: f32, dt: f32) -> FrameView {
    let aspect = (w / h.max(1.0)).clamp(0.42, 2.6);
    let portrait = aspect < 1.0;
    let short = h / scale.max(1.0) < 560.0;
    // Portrait looks down the table so both seated players stay in frame.
    // Landscape sits lower and farther back, the way a casino camera reads.
    let eye = if portrait {
        Vec3::new(0.0, 4.35, 6.85)
    } else if short {
        Vec3::new(0.0, 2.95, 6.7)
    } else {
        Vec3::new(0.0, 3.05, 7.0)
    };
    let target = if portrait {
        Vec3::new(0.0, 0.92, -0.35)
    } else {
        Vec3::new(0.0, 1.0, -0.2)
    };
    let half_height: f32 = if portrait {
        2.95
    } else if short {
        2.45
    } else {
        2.35
    };
    let fov = 2. * (half_height.max(2.35 / aspect) / eye.distance(target)).atan();
    FrameView {
        view: Mat4::look_at_rh(eye, target, Vec3::Y),
        proj: perspective_webgpu(fov, aspect, 0.08, 48.0),
        eye,
        time,
        dt,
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
    let panel = [0.05, 0.015, 0.02, 0.72];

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
    let hero = format!("{}  {}", snap.hero[0].label(), snap.hero[1].label());
    let opp = match snap.opp {
        Some(hole) => format!("{}  {}", hole[0].label(), hole[1].label()),
        None => "boca abajo".to_owned(),
    };
    let dealer = if snap.button == 0 { "TÚ" } else { "NOIR" };
    let note = if !flash.is_empty() {
        flash.to_owned()
    } else if snap.session_over {
        format!("{}  ·  No hay otra mano.", snap.note)
    } else {
        bank.note(&snap.note)
    };
    let made = if snap.made.is_empty() {
        String::new()
    } else {
        format!("   {}", snap.made.to_uppercase())
    };
    let hero_line = format!(
        "TÚ  {hero}   {}   apuesta {}{made}",
        bank.with_unit(snap.stacks[0]),
        bank.amount(snap.bets[0])
    );
    let noir_line = format!(
        "NOIR  {opp}   {}   apuesta {}",
        bank.with_unit(snap.stacks[1]),
        bank.amount(snap.bets[1])
    );

    if narrow {
        let panel_h = if lw < 460.0 { 86.0 } else { 108.0 };
        ui.rounded_rect(m * s, (10.0 + top) * s, (lw - m * 2.0) * s, panel_h * s, 14.0 * s, panel, 1.1 * s, edge);
        ui.text_shadow(m * s + 14.0 * s, (16.0 + top) * s, 18.0 * s, CREAM, [0.4, 0.02, 0.04, 0.8], Align::Left, "CARMINE");
        ui.text((lw - m) * s - 8.0 * s, (18.0 + top) * s, 12.0 * s, GOLD, Align::Right, &format!("BOTÓN {dealer}"));
        ui.text(m * s + 14.0 * s, (40.0 + top) * s, 13.0 * s, GOLD, Align::Left, &head);
        ui.text(m * s + 14.0 * s, (60.0 + top) * s, 13.0 * s, CREAM, Align::Left, &hero_line);
        if lw >= 460.0 {
            ui.text(m * s + 14.0 * s, (82.0 + top) * s, 14.0 * s, CREAM, Align::Left, &board);
        }
        ui.text(m * s, (16.0 + panel_h + top) * s, 13.0 * s, DIM, Align::Left, &noir_line);
        let banner = if snap.dealing {
            format!("REPARTIENDO · {note}")
        } else if !snap.done && snap.turn != 0 {
            format!("NOIR PIENSA · {note}")
        } else {
            note.to_owned()
        };
        ui.text_shadow(lw * 0.5 * s, (38.0 + panel_h + top) * s, 14.0 * s, GOLD, [0.2, 0.0, 0.02, 0.7], Align::Center, &banner);
    } else {
        let left_w = (lw * 0.28).clamp(240.0, 340.0);
        let avail = (lw - m - left_w - 32.0).max(220.0);
        let mid_w = avail.min(520.0);
        let mid_x = m + left_w + 16.0 + (avail - mid_w) * 0.5;
        ui.rounded_rect(m * s, (18.0 + top) * s, left_w * s, 92.0 * s, 16.0 * s, panel, 1.2 * s, edge);
        ui.text_shadow((m + 16.0) * s, (28.0 + top) * s, 26.0 * s, CREAM, [0.4, 0.02, 0.04, 0.8], Align::Left, "CARMINE");
        ui.text((m + 16.0) * s, (62.0 + top) * s, 13.0 * s, GOLD, Align::Left, &bank.tag);
        ui.text((m + 16.0) * s, (82.0 + top) * s, 11.0 * s, DIM, Align::Left, &bank.fine);

        ui.rounded_rect(mid_x * s, (18.0 + top) * s, mid_w * s, 78.0 * s, 16.0 * s, [0.03, 0.06, 0.035, 0.72], s, [0.72, 0.58, 0.28, 0.8]);
        ui.text((mid_x + mid_w * 0.5) * s, (30.0 + top) * s, 15.0 * s, GOLD, Align::Center, &head);
        ui.text((mid_x + mid_w * 0.5) * s, (54.0 + top) * s, 18.0 * s, CREAM, Align::Center, &board);
        ui.text(m * s, (122.0 + top) * s, 15.0 * s, DIM, Align::Left, &noir_line);
        ui.text((lw - m) * s, (122.0 + top) * s, 14.0 * s, GOLD, Align::Right, &format!("BOTÓN {dealer}"));
        ui.text_shadow((mid_x + mid_w * 0.5) * s, (148.0 + top) * s, 16.0 * s, GOLD, [0.2, 0.0, 0.02, 0.7], Align::Center, &note);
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
                if snap.bets == [0, 0] && !matches!(snap.street, rules::Street::Preflop) {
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
    if !narrow {
        ui.text_shadow(m * s, (y0 - 26.0) * s, 15.0 * s, CREAM, [0.0, 0.0, 0.0, 0.65], Align::Left, &hero_line);
    }

    if snap.done {
        if !snap.session_over {
            button(ui, hits, cursor, s, lw * 0.5 - 110.0, y0, 220.0, bh, "SIGUIENTE", true, true, Click::Next);
        }
        return;
    }
    let mine = snap.turn == 0 && !snap.dealing;
    if snap.dealing && !narrow {
        ui.text(lw * 0.5 * s, (y0 - 48.0) * s, 13.0 * s, GOLD, Align::Center, "REPARTIENDO");
    } else if !mine && !narrow {
        ui.text(lw * 0.5 * s, (y0 - 48.0) * s, 13.0 * s, GOLD, Align::Center, "NOIR PIENSA");
    }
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
    let fill = if hot {
        [0.42, 0.05, 0.08, 0.92]
    } else {
        [0.08, 0.03, 0.04, 0.55]
    };
    let edge = if hover || hot { EDGE } else { [0.28, 0.08, 0.1, 0.4] };
    ui.rounded_rect(rect.x, rect.y, rect.w, rect.h, 14.0 * s, fill, 1.4 * s, edge);
    if hover {
        ui.rounded_rect(
            rect.x + 3.0 * s,
            rect.y + 3.0 * s,
            rect.w - 6.0 * s,
            rect.h - 6.0 * s,
            12.0 * s,
            [1.0, 0.2, 0.22, 0.08],
            0.0,
            [0.0; 4],
        );
    }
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
        assert_eq!(bank.note("Noir sube a 40."), "Noir sube a 0.5 STRK.");
        assert_eq!(bank.note("Ciegas en el pozo."), "Ciegas en el pozo.");
    }
}
