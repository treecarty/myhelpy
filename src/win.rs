//! Windows backend: transparent, always-on-top layered windows drawn with
//! UpdateLayeredWindow. The pet, sprites and UI drawing are shared with Linux.
//!
//! Layout of this file: helpers, the App struct, its methods, the window procedure, run().

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::config::{self, step, Config, BUBBLE_STEPS, OPACITY_STEPS, SPEED_STEPS, WATER_MESSAGES, WATER_STEPS};
use crate::pet::Pet;
use crate::sprites::{Frame, Sprites};
use crate::ui::{self, Action};

// ------------------------------------------------------------------ helpers

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Show premultiplied BGRA pixels in a layered window at screen position (x, y).
unsafe fn present(hwnd: HWND, x: i32, y: i32, w: i32, h: i32, data: &[u8]) {
    let screen = GetDC(null_mut());
    let mem = CreateCompatibleDC(screen);

    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = w;
    bmi.bmiHeader.biHeight = -h; // top-down
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;

    let mut bits: *mut c_void = null_mut();
    let bmp = CreateDIBSection(screen, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if !bmp.is_null() && !bits.is_null() {
        let n = ((w * h * 4) as usize).min(data.len());
        std::ptr::copy_nonoverlapping(data.as_ptr(), bits as *mut u8, n);
        let old = SelectObject(mem, bmp);

        let dst = POINT { x, y };
        let src = POINT { x: 0, y: 0 };
        let size = SIZE { cx: w, cy: h };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(hwnd, screen, &dst, &size, mem, &src, 0, &blend, ULW_ALPHA);

        SelectObject(mem, old);
        DeleteObject(bmp);
    }
    DeleteDC(mem);
    ReleaseDC(null_mut(), screen);
}

fn cursor() -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

/// Client coordinates packed in an LPARAM.
fn lp_xy(lp: LPARAM) -> (f32, f32) {
    let x = (lp & 0xFFFF) as u16 as i16;
    let y = ((lp >> 16) & 0xFFFF) as u16 as i16;
    (x as f32, y as f32)
}

fn hit_test(panel: &ui::Panel, lp: LPARAM) -> Option<Action> {
    let (px, py) = lp_xy(lp);
    panel
        .hits
        .iter()
        .find(|((x, y, w, h), _)| px >= *x && px <= x + w && py >= *y && py <= y + h)
        .map(|(_, a)| *a)
}

unsafe extern "system" fn enum_monitors(h: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> i32 {
    let list = &mut *(data as *mut Vec<(RECT, bool)>);
    let mut mi: MONITORINFO = std::mem::zeroed();
    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(h, &mut mi) != 0 {
        list.push((mi.rcWork, mi.dwFlags & 1 != 0)); // 1 = primary monitor
    }
    1
}

/// Work areas (screen minus taskbar) of all monitors; the primary one first.
fn monitors() -> Vec<RECT> {
    let mut list: Vec<(RECT, bool)> = Vec::new();
    unsafe {
        EnumDisplayMonitors(null_mut(), null(), Some(enum_monitors), &mut list as *mut _ as LPARAM);
    }
    if list.is_empty() {
        let mut r = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut r as *mut _ as *mut c_void, 0) };
        return vec![r];
    }
    list.sort_by_key(|(_, primary)| !*primary);
    list.into_iter().map(|(r, _)| r).collect()
}

// ------------------------------------------------------------------ state

struct Grab {
    /// cursor position inside the pet when it was pressed
    off: (i32, i32),
    start: (i32, i32),
    moved: bool,
}

struct Popup {
    hwnd: HWND,
    panel: ui::Panel,
    pos: (i32, i32),
}

struct EditorWin {
    pop: Popup,
    st: ui::EditorState,
}

struct BubbleWin {
    hwnd: HWND,
    size: (i32, i32),
    pos: (i32, i32),
    until: Instant,
}

struct App {
    cfg: Config,
    font: fontdue::Font,
    sprites: Sprites,
    frames: Vec<Frame>,
    logical: (i32, i32),
    pet: Pet,
    hwnd: HWND,
    shown_frame: usize,
    shown_pos: (i32, i32),
    timer_ms: u32,
    last_tick: Instant,
    next_bubble: Instant,
    next_water: Instant,

    mons: Vec<RECT>,
    mon: usize,
    /// work area of the current monitor: left, top, width, height
    work: (i32, i32, i32, i32),

    bubble: Option<BubbleWin>,
    panel: Option<Popup>,
    editor: Option<EditorWin>,
    place: Option<HWND>,
    grab: Option<Grab>,
    high_surrogate: Option<u16>,

    class: Vec<u16>,
    hinst: HINSTANCE,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

const POPUP_EX: u32 = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;

impl App {
    fn new(cfg: Config) -> App {
        let sprites = Sprites::load();
        let logical = sprites.logical_size(cfg.scale);
        let frames = sprites.render(cfg.scale, 1, cfg.opacity);
        let mons = monitors();
        let mon = cfg
            .output
            .as_ref()
            .and_then(|o| o.parse::<usize>().ok())
            .map(|n| n.saturating_sub(1))
            .filter(|&i| i < mons.len())
            .unwrap_or(0);
        let r = mons[mon];
        let work = (r.left, r.top, r.right - r.left, r.bottom - r.top);

        let mut pet = Pet::new(logical.0, logical.1, work.2, work.3, cfg.bottom);
        pet.set_float(cfg.float);
        pet.set_walk(cfg.walk);
        pet.speed = cfg.speed as f32 / 100.0;

        let now = Instant::now();
        App {
            cfg,
            font: ui::load_font(),
            sprites,
            frames,
            logical,
            pet,
            hwnd: null_mut(),
            shown_frame: usize::MAX,
            shown_pos: (0, 0),
            timer_ms: 0,
            last_tick: now,
            next_bubble: now,
            next_water: now,
            mons,
            mon,
            work,
            bubble: None,
            panel: None,
            editor: None,
            place: None,
            grab: None,
            high_surrogate: None,
            class: wide("MyHelpyWindow"),
            hinst: null_mut(),
        }
    }

    /// Register the window class and show the pet.
    fn start(&mut self) {
        unsafe {
            self.hinst = GetModuleHandleW(null());
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(wndproc);
            wc.hInstance = self.hinst;
            wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
            wc.lpszClassName = self.class.as_ptr();
            RegisterClassW(&wc);

            self.hwnd = self.make_window(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, 0, 0, 1, 1);
            self.draw();
            ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            self.timer_ms = 16;
            SetTimer(self.hwnd, 1, self.timer_ms, None);
        }
        self.reschedule();
        config::ensure_messages_file();
    }

    unsafe fn make_window(&self, ex: u32, x: i32, y: i32, w: i32, h: i32) -> HWND {
        let title = wide("MyHelpy");
        CreateWindowExW(ex, self.class.as_ptr(), title.as_ptr(), WS_POPUP, x, y, w, h, null_mut(), null_mut(), self.hinst, null())
    }

    // ---- pet

    fn draw(&mut self) {
        let idx = self.pet.frame();
        let f = &self.frames[idx];
        self.shown_frame = idx;
        self.shown_pos = (self.pet.x.round() as i32, self.pet.y.round() as i32);
        unsafe {
            present(self.hwnd, self.work.0 + self.shown_pos.0, self.work.1 + self.shown_pos.1, f.w, f.h, &f.data);
        }
    }

    fn tick(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_tick).as_secs_f32().min(0.1);
        self.last_tick = now;
        self.pet.update(dt);
        let pos = (self.pet.x.round() as i32, self.pet.y.round() as i32);
        if self.pet.frame() != self.shown_frame || pos != self.shown_pos {
            self.draw();
        }
        self.tick_extras();

        let want = if self.pet.is_active() { 16 } else { 100 };
        if want != self.timer_ms {
            self.timer_ms = want;
            unsafe { SetTimer(self.hwnd, 1, want, None) };
        }
    }

    fn apply_scale(&mut self) {
        self.logical = self.sprites.logical_size(self.cfg.scale);
        self.frames = self.sprites.render(self.cfg.scale, 1, self.cfg.opacity);
        self.pet.set_size(self.logical.0, self.logical.1);
        self.close_bubble();
        self.draw();
    }

    fn set_monitor(&mut self, i: usize) {
        self.mon = i;
        let r = self.mons[i];
        self.work = (r.left, r.top, r.right - r.left, r.bottom - r.top);
        self.cfg.output = Some((i + 1).to_string());
        self.pet.set_screen(self.work.2, self.work.3, self.cfg.bottom);
        self.draw();
    }

    // ---- bubbles and reminders

    fn close_bubble(&mut self) {
        if let Some(b) = self.bubble.take() {
            unsafe { DestroyWindow(b.hwnd) };
        }
    }

    fn bubble_pos(&self, size: (i32, i32)) -> (i32, i32) {
        let x = (self.pet.x + self.logical.0 as f32 / 2.0 - size.0 as f32 / 2.0)
            .clamp(0.0, (self.work.2 - size.0).max(0) as f32);
        let y = (self.pet.y - size.1 as f32 + 8.0).max(0.0);
        (self.work.0 + x.round() as i32, self.work.1 + y.round() as i32)
    }

    fn say(&mut self, text: &str, secs: u64) {
        self.close_bubble();
        let canvas = ui::render_bubble(&self.font, text, 1);
        let size = (canvas.w, canvas.h);
        let pos = self.bubble_pos(size);
        unsafe {
            // WS_EX_TRANSPARENT: mouse clicks go to the window below
            let hwnd = self.make_window(POPUP_EX | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT, pos.0, pos.1, size.0, size.1);
            present(hwnd, pos.0, pos.1, size.0, size.1, &canvas.data);
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            self.bubble = Some(BubbleWin { hwnd, size, pos, until: Instant::now() + Duration::from_secs(secs) });
        }
    }

    fn say_random(&mut self) {
        let msgs = config::load_messages();
        let m = msgs[fastrand::usize(..msgs.len())].clone();
        let secs = 4 + (m.len() as u64 / 14);
        self.say(&m, secs);
    }

    fn reschedule(&mut self) {
        let now = Instant::now();
        self.next_bubble = now + Duration::from_secs(self.cfg.bubble_secs as u64);
        self.next_water = now + Duration::from_secs(self.cfg.water_mins as u64 * 60);
    }

    fn tick_extras(&mut self) {
        let now = Instant::now();
        if self.bubble.as_ref().is_some_and(|b| now >= b.until) {
            self.close_bubble();
        }
        if let Some(size) = self.bubble.as_ref().map(|b| b.size) {
            let pos = self.bubble_pos(size);
            if let Some(b) = &mut self.bubble {
                if pos != b.pos {
                    b.pos = pos;
                    unsafe { SetWindowPos(b.hwnd, null_mut(), pos.0, pos.1, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
                }
            }
        }
        if self.cfg.water && now >= self.next_water {
            self.next_water = now + Duration::from_secs(self.cfg.water_mins as u64 * 60);
            let m = WATER_MESSAGES[fastrand::usize(..WATER_MESSAGES.len())];
            self.say(m, 10);
        } else if self.cfg.bubbles && now >= self.next_bubble {
            self.next_bubble = now + Duration::from_secs(self.cfg.bubble_secs as u64);
            if self.bubble.is_none() {
                self.say_random();
            }
        }
    }

    // ---- settings panel

    fn monitor_label(&self) -> String {
        format!("Display {}", self.mon + 1)
    }

    fn toggle_panel(&mut self) {
        if let Some(p) = self.panel.take() {
            unsafe { DestroyWindow(p.hwnd) };
            return;
        }
        let panel = ui::render_panel(&self.font, &self.cfg, &self.monitor_label(), 1);
        let (w, h) = (panel.canvas.w, panel.canvas.h);
        let pos = (self.work.0 + (self.work.2 - w) / 2, self.work.1 + (self.work.3 - h) / 2);
        unsafe {
            let hwnd = self.make_window(POPUP_EX, pos.0, pos.1, w, h);
            present(hwnd, pos.0, pos.1, w, h, &panel.canvas.data);
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
            self.panel = Some(Popup { hwnd, panel, pos });
        }
    }

    fn redraw_panel(&mut self) {
        let panel = ui::render_panel(&self.font, &self.cfg, &self.monitor_label(), 1);
        if let Some(p) = &mut self.panel {
            p.panel = panel;
            let c = &p.panel.canvas;
            unsafe { present(p.hwnd, p.pos.0, p.pos.1, c.w, c.h, &c.data) };
        }
    }

    fn do_action(&mut self, a: Action) {
        match a {
            Action::ToggleFloat => {
                self.cfg.float = !self.cfg.float;
                self.pet.set_float(self.cfg.float);
            }
            Action::ToggleWalk => {
                self.cfg.walk = !self.cfg.walk;
                self.pet.set_walk(self.cfg.walk);
            }
            Action::SpeedDec | Action::SpeedInc => {
                self.cfg.speed = step(SPEED_STEPS, self.cfg.speed, a == Action::SpeedInc);
                self.pet.speed = self.cfg.speed as f32 / 100.0;
            }
            Action::OpacityDec | Action::OpacityInc => {
                self.cfg.opacity = step(OPACITY_STEPS, self.cfg.opacity, a == Action::OpacityInc);
                self.frames = self.sprites.render(self.cfg.scale, 1, self.cfg.opacity);
                self.draw();
            }
            Action::ScaleDec | Action::ScaleInc => {
                let d = if a == Action::ScaleInc { 0.1 } else { -0.1 };
                self.cfg.scale = (((self.cfg.scale + d) * 10.0).round() / 10.0).clamp(0.2, 1.5);
                self.apply_scale();
            }
            Action::BottomDec | Action::BottomInc => {
                let d = if a == Action::BottomInc { 10 } else { -10 };
                self.cfg.bottom = (self.cfg.bottom + d).clamp(0, 500);
                self.pet.set_screen(self.work.2, self.work.3, self.cfg.bottom);
            }
            // Windows windows are always on top already, so this one only keeps the setting
            Action::ToggleOverlay => self.cfg.overlay = !self.cfg.overlay,
            Action::ToggleDrag => self.cfg.drag = !self.cfg.drag,
            Action::ToggleTalk => self.cfg.talk_click = !self.cfg.talk_click,
            Action::ToggleBubbles => {
                self.cfg.bubbles = !self.cfg.bubbles;
                self.reschedule();
            }
            Action::BubbleDec | Action::BubbleInc => {
                self.cfg.bubble_secs = step(BUBBLE_STEPS, self.cfg.bubble_secs, a == Action::BubbleInc);
                self.reschedule();
            }
            Action::ToggleWater => {
                self.cfg.water = !self.cfg.water;
                self.reschedule();
            }
            Action::WaterDec | Action::WaterInc => {
                self.cfg.water_mins = step(WATER_STEPS, self.cfg.water_mins, a == Action::WaterInc);
                self.reschedule();
            }
            Action::NextOutput => {
                if self.mons.len() > 1 {
                    let next = (self.mon + 1) % self.mons.len();
                    self.set_monitor(next);
                }
            }
            Action::Place => {
                self.cfg.save();
                self.start_place();
                return;
            }
            Action::EditMessages => self.open_editor(),
            Action::SayHi => self.say_random(),
            Action::Quit => unsafe { PostQuitMessage(0) },
            Action::Close => {
                if let Some(p) = self.panel.take() {
                    unsafe { DestroyWindow(p.hwnd) };
                }
                self.cfg.save();
                return;
            }
            _ => {}
        }
        self.cfg.save();
        self.redraw_panel();
    }

    // ---- place him (click anywhere)

    fn start_place(&mut self) {
        if self.place.is_some() {
            return;
        }
        if let Some(p) = self.panel.take() {
            unsafe { DestroyWindow(p.hwnd) };
        }
        unsafe {
            let (vx, vy) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
            let (vw, vh) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
            let mut c = ui::render_place(&self.font, vw, vh, 1);
            // a fully transparent window would let clicks through, so make it almost invisible instead
            for px in c.data.chunks_exact_mut(4) {
                if px[3] == 0 {
                    px[3] = 1;
                }
            }
            let hwnd = self.make_window(POPUP_EX, vx, vy, vw, vh);
            present(hwnd, vx, vy, vw, vh, &c.data);
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
            self.place = Some(hwnd);
        }
    }

    fn end_place(&mut self) {
        if let Some(h) = self.place.take() {
            unsafe { DestroyWindow(h) };
        }
    }

    // ---- message editor

    fn open_editor(&mut self) {
        if self.editor.is_some() {
            return;
        }
        config::ensure_messages_file();
        let st = ui::EditorState { msgs: config::load_messages(), page: 0, input: String::new(), editing: None };
        let panel = ui::render_editor(&self.font, &st, 1);
        let (w, h) = (panel.canvas.w, panel.canvas.h);
        let pos = (self.work.0 + (self.work.2 - w) / 2, self.work.1 + (self.work.3 - h) / 2);
        unsafe {
            let hwnd = self.make_window(POPUP_EX, pos.0, pos.1, w, h);
            present(hwnd, pos.0, pos.1, w, h, &panel.canvas.data);
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
            SetFocus(hwnd);
            self.editor = Some(EditorWin { pop: Popup { hwnd, panel, pos }, st });
        }
    }

    fn close_editor(&mut self) {
        if let Some(e) = self.editor.take() {
            unsafe { DestroyWindow(e.pop.hwnd) };
        }
    }

    fn redraw_editor(&mut self) {
        if let Some(e) = &mut self.editor {
            e.pop.panel = ui::render_editor(&self.font, &e.st, 1);
            let c = &e.pop.panel.canvas;
            unsafe { present(e.pop.hwnd, e.pop.pos.0, e.pop.pos.1, c.w, c.h, &c.data) };
        }
    }

    fn editor_action(&mut self, a: Action) {
        let Some(e) = &mut self.editor else { return };
        let (changed, close) = e.st.apply(a);
        if changed {
            config::save_messages(&e.st.msgs);
        }
        if close {
            self.close_editor();
        } else {
            self.redraw_editor();
        }
    }

    /// One UTF-16 unit from WM_CHAR (backspace, enter and escape arrive as characters too).
    fn editor_char(&mut self, unit: u16) {
        // join surrogate pairs (emoji and friends)
        let ch = if (0xD800..0xDC00).contains(&unit) {
            self.high_surrogate = Some(unit);
            return;
        } else if (0xDC00..0xE000).contains(&unit) {
            match self.high_surrogate.take() {
                Some(h) => char::decode_utf16([h, unit]).next().and_then(|r| r.ok()),
                None => None,
            }
        } else {
            char::from_u32(unit as u32)
        };
        let Some(ch) = ch else { return };
        let Some(e) = &mut self.editor else { return };
        match ch {
            '\u{8}' => {
                e.st.input.pop();
            }
            '\r' | '\n' => return self.editor_action(Action::EdSubmit),
            '\u{1b}' => {
                if e.st.editing.is_some() {
                    return self.editor_action(Action::EdCancel);
                }
                return self.close_editor();
            }
            c if !c.is_control() => {
                if e.st.input.chars().count() < 160 {
                    e.st.input.push(c);
                }
            }
            _ => return,
        }
        self.redraw_editor();
    }

    // ---- window messages

    fn on_message(&mut self, hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        // the pet itself
        if hwnd == self.hwnd {
            match msg {
                WM_TIMER => self.tick(),
                WM_LBUTTONDOWN => {
                    let c = cursor();
                    self.grab = Some(Grab {
                        off: (c.0 - (self.work.0 + self.shown_pos.0), c.1 - (self.work.1 + self.shown_pos.1)),
                        start: c,
                        moved: false,
                    });
                    unsafe { SetCapture(hwnd) };
                }
                WM_MOUSEMOVE => {
                    let c = cursor();
                    if let (Some(g), true) = (&mut self.grab, self.cfg.drag) {
                        if !g.moved && ((c.0 - g.start.0).abs() > 4 || (c.1 - g.start.1).abs() > 4) {
                            g.moved = true;
                            self.pet.start_drag();
                        }
                        if g.moved {
                            let (x, y) = (c.0 - g.off.0 - self.work.0, c.1 - g.off.1 - self.work.1);
                            self.pet.drag_to(x as f32, y as f32);
                            self.draw();
                        }
                    }
                }
                WM_LBUTTONUP => {
                    unsafe { ReleaseCapture() };
                    if let Some(g) = self.grab.take() {
                        if g.moved {
                            self.pet.end_drag();
                        } else {
                            self.pet.dance();
                            if self.cfg.talk_click {
                                self.say_random();
                            }
                        }
                    }
                }
                WM_RBUTTONDOWN => self.pet.hop(),
                WM_MBUTTONDOWN => self.toggle_panel(),
                WM_CLOSE | WM_DESTROY => unsafe { PostQuitMessage(0) },
                _ => return None,
            }
            return Some(0);
        }

        // click-to-place overlay
        if self.place == Some(hwnd) {
            match msg {
                WM_LBUTTONDOWN => {
                    let c = cursor();
                    let (w, h) = (self.logical.0 as f32, self.logical.1 as f32);
                    self.pet.place((c.0 - self.work.0) as f32 - w / 2.0, (c.1 - self.work.1) as f32 - h / 2.0);
                    self.end_place();
                    self.draw();
                }
                WM_RBUTTONDOWN | WM_CLOSE => self.end_place(),
                WM_CHAR if wp == 27 => self.end_place(),
                _ => return None,
            }
            return Some(0);
        }

        // message editor
        if self.editor.as_ref().is_some_and(|e| e.pop.hwnd == hwnd) {
            match msg {
                WM_LBUTTONDOWN => {
                    let hit = self.editor.as_ref().and_then(|e| hit_test(&e.pop.panel, lp));
                    if let Some(a) = hit {
                        self.editor_action(a);
                    }
                }
                WM_CHAR => self.editor_char(wp as u16),
                WM_CLOSE => self.close_editor(),
                _ => return None,
            }
            return Some(0);
        }

        // settings panel
        if self.panel.as_ref().is_some_and(|p| p.hwnd == hwnd) {
            match msg {
                WM_LBUTTONDOWN => {
                    let hit = self.panel.as_ref().and_then(|p| hit_test(&p.panel, lp));
                    if let Some(a) = hit {
                        self.do_action(a);
                    }
                }
                WM_CHAR if wp == 27 => self.toggle_panel(),
                WM_CLOSE => self.toggle_panel(),
                _ => return None,
            }
            return Some(0);
        }
        None
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // If we are already inside the app (a window call that sends messages), fall back to the default.
    let handled = APP.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else { return None };
        guard.as_mut().and_then(|app| app.on_message(hwnd, msg, wp, lp))
    });
    match handled {
        Some(r) => r,
        None => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

pub fn run(cfg: Config) {
    // physical pixels, so cursor and work-area coordinates agree
    unsafe { SetProcessDPIAware() };

    APP.with(|c| *c.borrow_mut() = Some(App::new(cfg)));
    APP.with(|c| {
        if let Some(app) = c.borrow_mut().as_mut() {
            app.start();
        }
    });

    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
