//! Very plain software UI: a canvas, rectangles, text. No Wayland in here.
//! All coordinates are in logical pixels; the canvas multiplies by the scale.

use fontdue::{Font, FontSettings};

use crate::config::Config;

pub fn load_font() -> Font {
    Font::from_bytes(include_bytes!("../assets/font.ttf") as &[u8], FontSettings::default())
        .expect("bad font")
}

pub type Rgba = [u8; 4];

pub(crate) const BLACK: Rgba = [0, 0, 0, 255];
pub(crate) const WHITE: Rgba = [255, 255, 255, 255];
pub(crate) const GREY: Rgba = [225, 225, 225, 255];
pub(crate) const DIM: Rgba = [140, 140, 140, 255];

/// Premultiplied BGRA canvas (wl_shm ARGB8888).
pub struct Canvas {
    pub w: i32,
    pub h: i32,
    pub s: i32,
    pub data: Vec<u8>,
}

impl Canvas {
    /// `lw` x `lh` is the logical size, `s` the buffer scale.
    pub fn new(lw: i32, lh: i32, s: i32) -> Self {
        Canvas { w: lw * s, h: lh * s, s, data: vec![0; (lw * s * lh * s * 4) as usize] }
    }

    fn put(&mut self, x: i32, y: i32, c: Rgba, cov: f32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || cov <= 0.0 {
            return;
        }
        let a = (c[3] as f32 / 255.0) * cov.min(1.0);
        let i = ((y * self.w + x) * 4) as usize;
        let inv = 1.0 - a;
        let d = &mut self.data[i..i + 4];
        d[0] = (c[2] as f32 * a + d[0] as f32 * inv).round() as u8;
        d[1] = (c[1] as f32 * a + d[1] as f32 * inv).round() as u8;
        d[2] = (c[0] as f32 * a + d[2] as f32 * inv).round() as u8;
        d[3] = (255.0 * a + d[3] as f32 * inv).round() as u8;
    }

    /// Filled rectangle.
    pub fn fill(&mut self, x: i32, y: i32, w: i32, h: i32, c: Rgba) {
        let s = self.s;
        for py in y * s..(y + h) * s {
            for px in x * s..(x + w) * s {
                self.put(px, py, c, 1.0);
            }
        }
    }

    /// 1 px black rectangle outline.
    pub fn outline(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.fill(x, y, w, 1, BLACK);
        self.fill(x, y + h - 1, w, 1, BLACK);
        self.fill(x, y, 1, h, BLACK);
        self.fill(x + w - 1, y, 1, h, BLACK);
    }

    pub fn text(&mut self, font: &Font, txt: &str, x: f32, baseline: f32, px: f32, c: Rgba) {
        let s = self.s as f32;
        let mut pen = x * s;
        for ch in txt.chars() {
            let (m, bmp) = font.rasterize(ch, px * s);
            let gx = (pen + m.xmin as f32).round() as i32;
            let gy = (baseline * s - m.height as f32 - m.ymin as f32).round() as i32;
            for row in 0..m.height {
                for col in 0..m.width {
                    let cov = bmp[row * m.width + col] as f32 / 255.0;
                    self.put(gx + col as i32, gy + row as i32, c, cov);
                }
            }
            pen += m.advance_width;
        }
    }

    /// Text width in logical pixels.
    pub fn width(&self, font: &Font, txt: &str, px: f32) -> f32 {
        let s = self.s as f32;
        txt.chars().map(|c| font.metrics(c, px * s).advance_width).sum::<f32>() / s
    }
}

pub(crate) fn wrap(cv: &Canvas, font: &Font, text: &str, px: f32, max_w: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let trial = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if !cur.is_empty() && cv.width(font, &trial, px) > max_w {
            lines.push(std::mem::take(&mut cur));
            cur = word.to_string();
        } else {
            cur = trial;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Speech bubble: white box, black border, little triangle underneath.
pub fn render_bubble(font: &Font, text: &str, bs: i32) -> Canvas {
    // measure first with a throw-away canvas
    let probe = Canvas::new(1, 1, bs);
    let px = 13.0;
    let lines = wrap(&probe, font, text, px, 190.0);
    let line_h = 17.0;
    let text_w = lines.iter().map(|l| probe.width(font, l, px)).fold(0.0, f32::max);
    let bw = text_w.ceil() as i32 + 16;
    let bh = (lines.len() as f32 * line_h) as i32 + 12;
    let tail = 8;

    let mut cv = Canvas::new(bw, bh + tail, bs);
    cv.fill(0, 0, bw, bh, WHITE);
    cv.outline(0, 0, bw, bh);
    // triangle pointing down
    let cx = bw / 2;
    for i in 0..tail {
        let half = tail - i;
        cv.fill(cx - half, bh - 1 + i, half * 2 + 1, 1, WHITE);
        cv.fill(cx - half, bh - 1 + i, 1, 1, BLACK);
        cv.fill(cx + half, bh - 1 + i, 1, 1, BLACK);
    }
    for (i, l) in lines.iter().enumerate() {
        cv.text(font, l, 8.0, 6.0 + 12.0 + i as f32 * line_h, px, BLACK);
    }
    cv
}

// ------------------------------------------------------------------ actions

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    ToggleFloat,
    ToggleWalk,
    ToggleMusic,
    SensDec,
    SensInc,
    OpenTimer,
    OpenChat,
    // dialogs
    DlgClose,
    TimerDec,
    TimerInc,
    TimerStart,
    TimerStop,
    ChatSend,
    ChatPasteKey,
    ChatForgetKey,
    ChatClear,
    ChatAllow,
    ChatDeny,
    ChatYes,
    ChatNo,
    OpenPerms,
    PermTab(u8),
    PermDel(usize),
    PermAdd,
    PermPrev,
    PermNext,
    PermReset,
    PermToggle(u8),
    PermAuto(usize),
    ToggleAgent,
    ToggleFallback,
    NextModel,
    NextProvider,
    ToggleTalk,
    ToggleDrag,
    Place,
    ToggleBubbles,
    BubbleDec,
    BubbleInc,
    ToggleWater,
    WaterDec,
    WaterInc,
    SpeedDec,
    SpeedInc,
    OpacityDec,
    OpacityInc,
    ScaleDec,
    ScaleInc,
    BottomDec,
    BottomInc,
    ToggleOverlay,
    NextOutput,
    EditMessages,
    EdEdit(usize),
    EdDel(usize),
    EdPrev,
    EdNext,
    EdSubmit,
    EdCancel,
    EdClose,
    SayHi,
    Quit,
    Close,
}

pub(crate) type Hits = Vec<((f32, f32, f32, f32), Action)>;

pub struct Panel {
    pub canvas: Canvas,
    /// (x, y, w, h) in logical pixels.
    pub hits: Hits,
}

// ------------------------------------------------------------------ widgets

pub(crate) fn button(cv: &mut Canvas, hits: &mut Hits, font: &Font, x: i32, y: i32, w: i32, h: i32, label: &str, a: Action) {
    cv.fill(x, y, w, h, GREY);
    cv.outline(x, y, w, h);
    let tw = cv.width(font, label, 13.0);
    cv.text(font, label, x as f32 + (w as f32 - tw) / 2.0, y as f32 + h as f32 / 2.0 + 4.5, 13.0, BLACK);
    hits.push(((x as f32, y as f32, w as f32, h as f32), a));
}

pub(crate) fn checkbox(cv: &mut Canvas, hits: &mut Hits, font: &Font, w: i32, y: i32, label: &str, on: bool, a: Action) {
    cv.outline(10, y + 4, 14, 14);
    if on {
        cv.fill(13, y + 7, 8, 8, BLACK);
    }
    cv.text(font, label, 32.0, y as f32 + 16.0, 13.0, BLACK);
    hits.push(((6.0, y as f32, (w - 12) as f32, 22.0), a));
}

pub(crate) fn stepper(cv: &mut Canvas, hits: &mut Hits, font: &Font, w: i32, y: i32, label: &str, value: &str, dec: Action, inc: Action, indent: bool) {
    let x0 = if indent { 32.0 } else { 10.0 };
    cv.text(font, label, x0, y as f32 + 16.0, 13.0, BLACK);
    let plus_x = w - 10 - 22;
    let minus_x = plus_x - 70 - 22;
    button(cv, hits, font, minus_x, y + 1, 22, 20, "-", dec);
    button(cv, hits, font, plus_x, y + 1, 22, 20, "+", inc);
    let tw = cv.width(font, value, 13.0);
    cv.text(font, value, (minus_x + 22) as f32 + (70.0 - tw) / 2.0, y as f32 + 16.0, 13.0, BLACK);
}

// ------------------------------------------------------------------ settings

pub const PANEL_W: i32 = 280;
/// (the music rows only exist on Linux)
pub const PANEL_H: i32 = if cfg!(unix) { 674 } else { 599 };

fn fmt_secs(s: u32) -> String {
    if s < 120 {
        format!("{s} sec")
    } else {
        format!("{} min", s / 60)
    }
}

pub fn render_panel(font: &Font, cfg: &Config, monitor: &str, bs: i32) -> Panel {
    let mut cv = Canvas::new(PANEL_W, PANEL_H, bs);
    let mut hits: Hits = Vec::new();
    let w = PANEL_W;

    cv.fill(0, 0, w, PANEL_H, WHITE);
    cv.outline(0, 0, w, PANEL_H);
    cv.text(font, "Settings", 10.0, 21.0, 15.0, BLACK);
    cv.fill(0, 29, w, 1, BLACK);

    let mut y = 36;
    let row = 25;
    macro_rules! check {
        ($label:expr, $on:expr, $a:expr) => {{
            checkbox(&mut cv, &mut hits, font, w, y, $label, $on, $a);
            y += row;
        }};
    }
    macro_rules! step {
        ($label:expr, $val:expr, $d:expr, $i:expr, $indent:expr) => {{
            stepper(&mut cv, &mut hits, font, w, y, $label, &$val, $d, $i, $indent);
            y += row;
        }};
    }

    check!("Float", cfg.float, Action::ToggleFloat);
    check!("Walk around", cfg.walk, Action::ToggleWalk);
    step!("Speed", format!("{:.1}x", cfg.speed as f32 / 100.0), Action::SpeedDec, Action::SpeedInc, false);
    step!("Opacity", format!("{}%", cfg.opacity), Action::OpacityDec, Action::OpacityInc, false);
    step!("Size", format!("{:.1}x", cfg.scale), Action::ScaleDec, Action::ScaleInc, false);
    step!("Floor height", format!("{} px", cfg.bottom), Action::BottomDec, Action::BottomInc, false);
    check!("Above fullscreen", cfg.overlay, Action::ToggleOverlay);
    check!("Mouse dragging", cfg.drag, Action::ToggleDrag);
    check!("Talk when clicked", cfg.talk_click, Action::ToggleTalk);
    if cfg!(unix) {
        check!("React to music", cfg.music, Action::ToggleMusic);
        step!("Sensitivity", format!("{}%", cfg.music_sens), Action::SensDec, Action::SensInc, true);
        check!("Desktop control (chat)", cfg.agent, Action::ToggleAgent);
    }
    check!("Switch models at limit", cfg.fallback, Action::ToggleFallback);
    check!("Chat bubbles", cfg.bubbles, Action::ToggleBubbles);
    step!("Say every", fmt_secs(cfg.bubble_secs), Action::BubbleDec, Action::BubbleInc, true);
    check!("Water reminders", cfg.water, Action::ToggleWater);
    step!("Remind every", format!("{} min", cfg.water_mins), Action::WaterDec, Action::WaterInc, true);

    // chat model: click to switch
    let short = |m: &str| m.rsplit('/').next().unwrap_or(m).to_string();
    cv.text(font, "Chat service", 10.0, y as f32 + 16.0, 13.0, BLACK);
    button(&mut cv, &mut hits, font, w - 10 - 130, y + 1, 130, 20, cfg.provider.name(), Action::NextProvider);
    y += row;
    cv.text(font, "Chat model", 10.0, y as f32 + 16.0, 13.0, BLACK);
    button(&mut cv, &mut hits, font, w - 10 - 130, y + 1, 130, 20, &short(cfg.model()), Action::NextModel);
    y += row;

    cv.text(font, "Monitor", 10.0, y as f32 + 16.0, 13.0, BLACK);
    button(&mut cv, &mut hits, font, w - 10 - 130, y + 1, 130, 20, monitor, Action::NextOutput);
    y += row + 8;

    let bw = (w - 30) / 2;
    button(&mut cv, &mut hits, font, 10, y, bw, 24, "Timer", Action::OpenTimer);
    button(&mut cv, &mut hits, font, 20 + bw, y, bw, 24, "Chat", Action::OpenChat);
    y += 30;
    button(&mut cv, &mut hits, font, 10, y, bw, 24, "Edit messages", Action::EditMessages);
    if cfg!(unix) {
        button(&mut cv, &mut hits, font, 20 + bw, y, bw, 24, "Permissions", Action::OpenPerms);
        y += 30;
        button(&mut cv, &mut hits, font, 10, y, bw, 24, "Say something", Action::SayHi);
        button(&mut cv, &mut hits, font, 20 + bw, y, bw, 24, "Place him", Action::Place);
        y += 30;
        button(&mut cv, &mut hits, font, 10, y, bw, 24, "Quit", Action::Quit);
        button(&mut cv, &mut hits, font, 20 + bw, y, bw, 24, "Close", Action::Close);
    } else {
        button(&mut cv, &mut hits, font, 20 + bw, y, bw, 24, "Say something", Action::SayHi);
        y += 30;
        button(&mut cv, &mut hits, font, 10, y, bw, 24, "Place him", Action::Place);
        button(&mut cv, &mut hits, font, 20 + bw, y, bw, 24, "Quit", Action::Quit);
        y += 30;
        button(&mut cv, &mut hits, font, 10, y, w - 20, 24, "Close", Action::Close);
    }

    Panel { canvas: cv, hits }
}

/// Full-screen transparent canvas with a small hint box at the top.
pub fn render_place(font: &Font, w: i32, h: i32, bs: i32) -> Canvas {
    let mut cv = Canvas::new(w, h, bs);
    let msg = "Click where MyHelpy should stand (Esc or right-click to cancel)";
    let tw = cv.width(font, msg, 14.0).ceil() as i32 + 20;
    let x = (w - tw) / 2;
    cv.fill(x, 20, tw, 30, WHITE);
    cv.outline(x, 20, tw, 30);
    cv.text(font, msg, x as f32 + 10.0, 40.0, 14.0, BLACK);
    cv
}

// ------------------------------------------------------------------ message editor

pub const ED_W: i32 = 320;
pub const ED_H: i32 = 300;
pub const ED_ROWS: usize = 6;

pub struct EditorState {
    pub msgs: Vec<String>,
    pub page: usize,
    pub input: String,
    pub editing: Option<usize>,
}

impl EditorState {
    pub fn pages(&self) -> usize {
        self.msgs.len().div_ceil(ED_ROWS).max(1)
    }

    /// Apply a button press. Returns (messages_changed, close_editor).
    #[allow(dead_code)] // used by the Windows backend
    pub fn apply(&mut self, a: Action) -> (bool, bool) {
        let mut changed = false;
        match a {
            Action::EdEdit(i) => {
                if let Some(m) = self.msgs.get(i) {
                    self.input = m.clone();
                    self.editing = Some(i);
                }
            }
            Action::EdDel(i) => {
                if i < self.msgs.len() {
                    self.msgs.remove(i);
                    changed = true;
                    match self.editing {
                        Some(j) if j == i => {
                            self.editing = None;
                            self.input.clear();
                        }
                        Some(j) if j > i => self.editing = Some(j - 1),
                        _ => {}
                    }
                    self.page = self.page.min(self.pages() - 1);
                }
            }
            Action::EdPrev => self.page = self.page.saturating_sub(1),
            Action::EdNext => self.page = (self.page + 1).min(self.pages() - 1),
            Action::EdSubmit => {
                let t = self.input.trim().to_string();
                if !t.is_empty() {
                    match self.editing.take() {
                        Some(i) if i < self.msgs.len() => self.msgs[i] = t,
                        _ => {
                            self.msgs.push(t);
                            self.page = self.pages() - 1;
                        }
                    }
                    self.input.clear();
                    changed = true;
                }
            }
            Action::EdCancel => {
                self.editing = None;
                self.input.clear();
            }
            Action::EdClose => return (false, true),
            _ => {}
        }
        (changed, false)
    }
}

/// Shorten `s` with "..." so it fits in `max_w`.
fn fit(cv: &Canvas, font: &Font, s: &str, px: f32, max_w: f32) -> String {
    if cv.width(font, s, px) <= max_w {
        return s.to_string();
    }
    let mut out = s.to_string();
    while !out.is_empty() && cv.width(font, &format!("{out}..."), px) > max_w {
        out.pop();
    }
    format!("{out}...")
}

/// Keep the END of `s` visible (for the text box).
fn fit_tail(cv: &Canvas, font: &Font, s: &str, px: f32, max_w: f32) -> String {
    let mut chars: Vec<char> = s.chars().collect();
    while !chars.is_empty() && cv.width(font, &chars.iter().collect::<String>(), px) > max_w {
        chars.remove(0);
    }
    chars.into_iter().collect()
}

pub fn render_editor(font: &Font, st: &EditorState, bs: i32) -> Panel {
    let mut cv = Canvas::new(ED_W, ED_H, bs);
    let mut hits: Hits = Vec::new();
    let w = ED_W;

    cv.fill(0, 0, w, ED_H, WHITE);
    cv.outline(0, 0, w, ED_H);
    cv.text(font, "Messages", 10.0, 21.0, 15.0, BLACK);
    let count = format!("{} total", st.msgs.len());
    let cw = cv.width(font, &count, 12.0);
    cv.text(font, &count, w as f32 - 10.0 - cw, 21.0, 12.0, DIM);
    cv.fill(0, 29, w, 1, BLACK);

    if st.msgs.is_empty() {
        cv.text(font, "No messages yet. Add one below.", 10.0, 55.0, 13.0, DIM);
    }
    let first = st.page * ED_ROWS;
    for r in 0..ED_ROWS {
        let i = first + r;
        let Some(m) = st.msgs.get(i) else { break };
        let y = 36 + r as i32 * 28;
        if st.editing == Some(i) {
            cv.fill(10, y, w - 20, 24, GREY);
        }
        cv.outline(10, y, w - 20, 24);
        let del_x = w - 10 - 4 - 36;
        let edit_x = del_x - 4 - 40;
        let t = fit(&cv, font, m, 13.0, (edit_x - 22) as f32);
        cv.text(font, &t, 16.0, y as f32 + 17.0, 13.0, BLACK);
        button(&mut cv, &mut hits, font, edit_x, y + 2, 40, 20, "Edit", Action::EdEdit(i));
        button(&mut cv, &mut hits, font, del_x, y + 2, 36, 20, "Del", Action::EdDel(i));
    }

    let py = 36 + ED_ROWS as i32 * 28;
    if st.pages() > 1 {
        let label = format!("{} / {}", st.page + 1, st.pages());
        let tw = cv.width(font, &label, 12.0);
        cv.text(font, &label, (w as f32 - tw) / 2.0, py as f32 + 15.0, 12.0, BLACK);
        button(&mut cv, &mut hits, font, w / 2 - 60, py, 24, 20, "<", Action::EdPrev);
        button(&mut cv, &mut hits, font, w / 2 + 36, py, 24, 20, ">", Action::EdNext);
    }

    let iy = py + 26;
    cv.outline(10, iy, w - 20, 26);
    let max_w = (w - 20 - 14) as f32;
    if st.input.is_empty() {
        cv.text(font, "Type a message, press Enter", 16.0, iy as f32 + 18.0, 13.0, DIM);
        cv.fill(16, iy + 5, 1, 16, BLACK);
    } else {
        let shown = fit_tail(&cv, font, &st.input, 13.0, max_w);
        cv.text(font, &shown, 16.0, iy as f32 + 18.0, 13.0, BLACK);
        let cx = 16 + cv.width(font, &shown, 13.0).ceil() as i32 + 1;
        cv.fill(cx, iy + 5, 1, 16, BLACK);
    }

    let by = iy + 34;
    let label = if st.editing.is_some() { "Save" } else { "Add" };
    button(&mut cv, &mut hits, font, 10, by, 70, 24, label, Action::EdSubmit);
    if st.editing.is_some() {
        button(&mut cv, &mut hits, font, 88, by, 70, 24, "Cancel", Action::EdCancel);
    }
    button(&mut cv, &mut hits, font, w - 10 - 70, by, 70, 24, "Close", Action::EdClose);

    Panel { canvas: cv, hits }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn save(cv: &Canvas, path: &str) {
        let mut img = image::RgbaImage::from_pixel(cv.w as u32, cv.h as u32, image::Rgba([120, 160, 120, 255]));
        for (n, p) in cv.data.chunks_exact(4).enumerate() {
            let (x, y) = (n as u32 % cv.w as u32, n as u32 / cv.w as u32);
            let a = p[3] as u32;
            let over = |c: u8, bg: u32| (c as u32 + bg * (255 - a) / 255).min(255) as u8;
            img.put_pixel(x, y, image::Rgba([over(p[2], 120), over(p[1], 160), over(p[0], 120), 255]));
        }
        img.save(path).unwrap();
    }

    #[test]
    fn render_ui_dump() {
        let font = load_font();
        let b = render_bubble(&font, "Water break! Your body says thanks.", 2);
        let p = render_panel(&font, &Config::default(), "DP-1", 2);
        assert!(p.hits.len() >= 20);
        assert!(p.hits.iter().all(|((x, y, w, h), _)| *x >= 0.0 && *y >= 0.0 && x + w <= PANEL_W as f32 && y + h <= PANEL_H as f32), "a control sticks out of the panel");
        let st = EditorState {
            msgs: (1..=8).map(|i| format!("Message number {i} which is quite a bit too long to fit in the row")).collect(),
            page: 0,
            input: "Hello wor".into(),
            editing: Some(1),
        };
        let e = render_editor(&font, &st, 2);
        if let Ok(dir) = std::env::var("UI_OUT") {
            save(&b, &format!("{dir}/bubble.png"));
            save(&p.canvas, &format!("{dir}/panel.png"));
            save(&e.canvas, &format!("{dir}/editor.png"));
        }
    }

    #[test]
    fn steps_walk_the_ladder() {
        use crate::config::*;
        assert_eq!(step(BUBBLE_STEPS, 60, true), 90);
        assert_eq!(step(BUBBLE_STEPS, 60, false), 45);
        assert_eq!(step(BUBBLE_STEPS, 10, false), 10);
        assert_eq!(step(WATER_STEPS, 120, true), 120);
        assert_eq!(step(SPEED_STEPS, 100, true), 150);
        assert_eq!(step(SENS_STEPS, 100, true), 150);
        assert_eq!(step(TIMER_STEPS, 25, false), 20);
        assert_eq!(step(OPACITY_STEPS, 100, true), 100);
    }
}
