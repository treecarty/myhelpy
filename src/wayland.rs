//! Linux backend: Wayland (niri, sway, Hyprland, river, ...). The pet and its speech bubble are
//! wlr-layer-shell surfaces; Settings, Chat, Timer, Permissions and the message editor are real
//! xdg windows, so the compositor can float, move and tile them. Software rendered through wl_shm.

use crate::{config, dialog, pet, services, sprites, ui};
use dialog::{Dialog, Key as DKey};

use std::time::{Duration, Instant};

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::{
            timer::{TimeoutAction, Timer},
            EventLoop, LoopHandle,
        },
        calloop_wayland_source::WaylandSource,
        client::{
            globals::registry_queue_init,
            protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface},
            Connection, QueueHandle,
        },
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers},
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
        relative_pointer::{RelativeMotionEvent, RelativePointerHandler, RelativePointerState},
        Capability, SeatHandler, SeatState,
    },
    shell::{
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
        xdg::{
            window::{Window, WindowConfigure, WindowDecorations, WindowHandler},
            XdgShell,
        },
        WaylandSurface,
    },
    shm::{slot::SlotPool, Shm, ShmHandler},
};
use smithay_client_toolkit::reexports::protocols::wp::relative_pointer::zv1::client::zwp_relative_pointer_v1;

use config::{step, Config, BUBBLE_STEPS, OPACITY_STEPS, SENS_STEPS, SPEED_STEPS, WATER_MESSAGES, WATER_STEPS};
use pet::Pet;
use sprites::{Frame, Sprites};
use ui::{Action, Canvas};

const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;

struct Grab {
    start: (f64, f64),
    moved: bool,
    /// relative motion since the press (used when relative-pointer is available)
    acc: (f64, f64),
}

struct PlaceWin {
    layer: LayerSurface,
    configured: bool,
}

struct Bubble {
    layer: LayerSurface,
    canvas: Canvas,
    /// logical size
    size: (i32, i32),
    pos: (i32, i32),
    configured: bool,
    until: Instant,
}

struct EditorWin {
    win: Window,
    panel: ui::Panel,
    configured: bool,
    st: ui::EditorState,
}

struct DlgWin {
    win: Window,
    panel: ui::Panel,
    configured: bool,
    dlg: Dialog,
    sig: u64,
}

struct PanelWin {
    win: Window,
    panel: ui::Panel,
    configured: bool,
}

/// Upload a canvas to a layer surface or window.
fn attach<S: WaylandSurface>(pool: &mut SlotPool, layer: &S, w: i32, h: i32, data: &[u8]) {
    let (buffer, canvas) =
        pool.create_buffer(w, h, w * 4, wl_shm::Format::Argb8888).expect("create buffer");
    canvas[..data.len()].copy_from_slice(data);
    layer.wl_surface().damage_buffer(0, 0, w, h);
    buffer.attach_to(layer.wl_surface()).expect("buffer attach");
    layer.commit();
}

struct App {
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    xdg_shell: XdgShell,
    shm: Shm,
    qh: QueueHandle<App>,
    cfg: Config,
    font: fontdue::Font,
    output: Option<wl_output::WlOutput>,
    out_size: (i32, i32),
    bubble: Option<Bubble>,
    panel: Option<PanelWin>,
    editor: Option<EditorWin>,
    dlg: Option<DlgWin>,
    svc: services::Services,
    ctrl: bool,
    /// which surface has the keyboard (Settings, Chat and the editor are separate windows now)
    kb_focus: Option<wl_surface::WlSurface>,
    place: Option<PlaceWin>,
    relative_state: RelativePointerState,
    relative: Option<zwp_relative_pointer_v1::ZwpRelativePointerV1>,
    loop_handle: LoopHandle<'static, App>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    next_bubble: Instant,
    next_water: Instant,

    pool: SlotPool,
    layer: Option<LayerSurface>,
    configured: bool,
    exit: bool,

    sprites: Sprites,
    frames: Vec<Frame>,
    buffer_scale: i32,
    logical: (i32, i32),

    pet: Option<Pet>,
    shown_frame: usize,
    shown_pos: (i32, i32),
    last_tick: Instant,

    pointer: Option<wl_pointer::WlPointer>,
    grab: Option<Grab>,
}

impl App {
    fn output_list(&self) -> Vec<(wl_output::WlOutput, String)> {
        self.output_state
            .outputs()
            .map(|o| {
                let n = self.output_state.info(&o).and_then(|i| i.name).unwrap_or_else(|| "?".into());
                (o, n)
            })
            .collect()
    }

    fn monitor_label(&self) -> String {
        let cur = self.output.as_ref();
        self.output_list()
            .into_iter()
            .find(|(o, _)| Some(o) == cur)
            .map(|(_, n)| n)
            .unwrap_or_else(|| "auto".into())
    }

    /// Pick the monitor (from --output / config, else the first) and read its size and scale.
    fn use_output(&mut self, chosen: Option<wl_output::WlOutput>) {
        self.output = chosen.clone();
        let info = chosen.as_ref().and_then(|o| self.output_state.info(o));
        self.out_size = info.as_ref().and_then(|i| i.logical_size).unwrap_or((1920, 1080));
        self.buffer_scale = info.as_ref().map(|i| i.scale_factor).unwrap_or(1).max(1);
        self.frames = self.sprites.render(self.cfg.scale, self.buffer_scale, self.cfg.opacity);
    }

    fn create_surface(&mut self) {
        let outputs = self.output_list();
        let chosen = outputs
            .iter()
            .find(|(_, n)| self.cfg.output.as_deref() == Some(n.as_str()))
            .or(outputs.first())
            .map(|(o, _)| o.clone());
        self.logical = self.sprites.logical_size(self.cfg.scale);
        self.use_output(chosen);

        let mut pet =
            Pet::new(self.logical.0, self.logical.1, self.out_size.0, self.out_size.1, self.cfg.bottom);
        pet.set_float(self.cfg.float);
        pet.set_walk(self.cfg.walk);
        pet.speed = self.cfg.speed as f32 / 100.0;
        self.shown_pos = (pet.x.round() as i32, pet.y.round() as i32);
        self.pet = Some(pet);
        self.make_pet_layer();
    }

    /// (Re)create the pet's layer surface, keeping the pet where it is.
    fn make_pet_layer(&mut self) {
        self.layer = None;
        self.bubble = None;
        self.configured = false;
        self.shown_frame = usize::MAX;
        if let Some(p) = &self.pet {
            self.shown_pos = (p.x.round() as i32, p.y.round() as i32);
        }
        let surface = self.compositor.create_surface(&self.qh);
        let layer = self.layer_shell.create_layer_surface(
            &self.qh,
            surface,
            self.layer_layer(),
            Some("myhelpy"),
            self.output.as_ref(),
        );
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_size(self.logical.0 as u32, self.logical.1 as u32);
        layer.set_exclusive_zone(-1); // ignore bars; margins are from the screen edge
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.set_margin(self.shown_pos.1, 0, 0, self.shown_pos.0);
        let _ = layer.set_buffer_scale(self.buffer_scale as u32);
        layer.commit();
        self.layer = Some(layer);
    }

    fn next_output(&mut self) {
        let outs = self.output_list();
        if outs.len() < 2 {
            return;
        }
        let i = outs.iter().position(|(o, _)| Some(o) == self.output.as_ref()).unwrap_or(0);
        let (o, name) = outs[(i + 1) % outs.len()].clone();
        self.cfg.output = Some(name);
        self.use_output(Some(o));
        if let Some(p) = &mut self.pet {
            p.set_screen(self.out_size.0, self.out_size.1, self.cfg.bottom);
        }
        self.make_pet_layer();
        // reopen the panel on the new monitor
        self.panel = None;
        self.toggle_panel();
    }

    /// Attach the current frame and commit (also applies pending margins).
    fn draw(&mut self) {
        let (Some(layer), Some(pet)) = (&self.layer, &self.pet) else { return };
        if !self.configured {
            return;
        }
        let idx = pet.frame();
        let f = &self.frames[idx];
        let (buffer, canvas) = self
            .pool
            .create_buffer(f.w, f.h, f.w * 4, wl_shm::Format::Argb8888)
            .expect("create buffer");
        canvas[..f.data.len()].copy_from_slice(&f.data);

        // Only the visible part of the pet should catch clicks.
        if let Ok(region) = Region::new(&self.compositor) {
            let bs = self.buffer_scale;
            let (x, y, w, h) = f.opaque;
            region.add(x / bs, y / bs, (w + bs - 1) / bs, (h + bs - 1) / bs);
            layer.set_input_region(Some(region.wl_region()));
        }

        self.shown_pos = (pet.x.round() as i32, pet.y.round() as i32);
        layer.set_margin(self.shown_pos.1, 0, 0, self.shown_pos.0);
        layer.wl_surface().damage_buffer(0, 0, f.w, f.h);
        buffer.attach_to(layer.wl_surface()).expect("buffer attach");
        layer.commit();
        self.shown_frame = idx;
    }

    fn tick(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_tick).as_secs_f32().min(0.1);
        self.last_tick = now;

        if let Some(pet) = &mut self.pet {
            pet.update(dt);
            let frame = pet.frame();
            let pos = (pet.x.round() as i32, pet.y.round() as i32);
            if frame != self.shown_frame {
                self.draw();
            } else if pos != self.shown_pos && self.configured {
                if let Some(layer) = &self.layer {
                    self.shown_pos = pos;
                    layer.set_margin(pos.1, 0, 0, pos.0);
                    layer.commit();
                }
            }
        }
        self.tick_extras();
    }

    fn bubble_pos(&self, size: (i32, i32)) -> (i32, i32) {
        let Some(p) = &self.pet else { return (0, 0) };
        let x = (p.x + self.logical.0 as f32 / 2.0 - size.0 as f32 / 2.0)
            .clamp(0.0, (self.out_size.0 - size.0).max(0) as f32);
        let y = (p.y - size.1 as f32 + 8.0).max(0.0);
        (x.round() as i32, y.round() as i32)
    }

    fn layer_layer(&self) -> Layer {
        if self.cfg.overlay { Layer::Overlay } else { Layer::Top }
    }

    fn say(&mut self, text: &str, secs: u64) {
        self.bubble = None;
        let canvas = ui::render_bubble(&self.font, text, self.buffer_scale);
        let size = (canvas.w / self.buffer_scale, canvas.h / self.buffer_scale);
        let pos = self.bubble_pos(size);
        let surface = self.compositor.create_surface(&self.qh);
        let layer = self.layer_shell.create_layer_surface(
            &self.qh,
            surface,
            self.layer_layer(),
            Some("myhelpy-bubble"),
            self.output.as_ref(),
        );
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_size(size.0 as u32, size.1 as u32);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.set_margin(pos.1, 0, 0, pos.0);
        let _ = layer.set_buffer_scale(self.buffer_scale as u32);
        if let Ok(empty) = Region::new(&self.compositor) {
            layer.set_input_region(Some(empty.wl_region())); // clicks pass through
        }
        layer.commit();
        self.bubble = Some(Bubble {
            layer,
            canvas,
            size,
            pos,
            configured: false,
            until: Instant::now() + Duration::from_secs(secs),
        });
    }

    fn say_random(&mut self) {
        let msgs = config::load_messages();
        let m = msgs[fastrand::usize(..msgs.len())].clone();
        let secs = 4 + (m.len() as u64 / 14);
        self.say(&m, secs);
    }

    fn say_water(&mut self) {
        let m = WATER_MESSAGES[fastrand::usize(..WATER_MESSAGES.len())];
        self.say(m, 10);
    }

    fn reschedule(&mut self) {
        let now = Instant::now();
        self.next_bubble = now + Duration::from_secs(self.cfg.bubble_secs as u64);
        self.next_water = now + Duration::from_secs(self.cfg.water_mins as u64 * 60);
    }

    fn tick_extras(&mut self) {
        let now = Instant::now();
        // bubble follows the pet / expires
        if let Some(b) = &self.bubble {
            if now >= b.until {
                self.bubble = None;
            }
        }
        if let Some(size) = self.bubble.as_ref().map(|b| b.size) {
            let pos = self.bubble_pos(size);
            if let Some(b) = &mut self.bubble {
                if pos != b.pos && b.configured {
                    b.pos = pos;
                    b.layer.set_margin(pos.1, 0, 0, pos.0);
                    b.layer.commit();
                }
            }
        }
        // music, timer and chat answers
        self.svc.screen = self.out_size;
        let ev = self.svc.poll(&self.cfg, &self.font);
        if ev.close_chat && self.dlg.as_ref().is_some_and(|d| matches!(d.dlg, Dialog::Chat { .. })) {
            self.dlg = None;
        }
        if ev.pending_new && self.dlg.is_none() && self.place.is_none() {
            self.open_dialog(Dialog::chat());
        }
        if let Some(on) = ev.music_changed {
            if let Some(p) = &mut self.pet {
                p.set_music(on);
            }
        }
        if ev.beats > 0 {
            if let Some(p) = &mut self.pet {
                for _ in 0..ev.beats {
                    p.beat();
                }
            }
        }
        if let Some(mins) = ev.timer_done {
            if let Some(p) = &mut self.pet {
                p.dance();
            }
            let m = if mins == 1 { "Time's up! (1 minute)".to_string() } else { format!("Time's up! ({mins} minutes)") };
            self.say(&m, 12);
        }
        // queued chat bubbles, one after another
        if self.bubble.is_none() {
            if let Some((text, secs)) = self.svc.next_bubble() {
                self.say(&text, secs);
            }
        }
        self.refresh_dialog();
        let busy = self.svc.queue_len() > 0;
        if self.cfg.water && now >= self.next_water {
            if !busy {
                self.next_water = now + Duration::from_secs(self.cfg.water_mins as u64 * 60);
                self.say_water();
            }
        } else if self.cfg.bubbles && now >= self.next_bubble {
            self.next_bubble = now + Duration::from_secs(self.cfg.bubble_secs as u64);
            if self.bubble.is_none() && !busy {
                self.say_random();
            }
        }
    }

    // ------------------------------------------------------------ timer / chat window

    fn open_dialog(&mut self, d: Dialog) {
        if self.dlg.is_some() {
            self.dlg = None;
        }
        self.editor = None;
        let (w, h) = d.size();
        let now = Instant::now();
        let panel = d.render(&self.font, self.buffer_scale, &self.svc, now);
        let sig = d.signature(&self.svc, now);
        let name = match d {
            Dialog::Chat { .. } => "MyHelpy Chat",
            Dialog::Perms { .. } => "MyHelpy Permissions",
            Dialog::Timer => "MyHelpy Timer",
        };
        let win = self.make_window(name, (w, h));
        self.dlg = Some(DlgWin { win, panel, configured: false, dlg: d, sig });
    }

    fn redraw_dialog(&mut self) {
        let bs = self.buffer_scale;
        let now = Instant::now();
        let (font, svc) = (&self.font, &self.svc);
        if let Some(d) = &mut self.dlg {
            d.panel = d.dlg.render(font, bs, svc, now);
            d.sig = d.dlg.signature(svc, now);
            if d.configured {
                let c = &d.panel.canvas;
                attach(&mut self.pool, &d.win, c.w, c.h, &c.data);
            }
        }
    }

    /// Redraw the timer / chat window when what it shows has changed.
    fn refresh_dialog(&mut self) {
        let now = Instant::now();
        let stale = self.dlg.as_ref().is_some_and(|d| d.dlg.signature(&self.svc, now) != d.sig);
        if stale {
            self.redraw_dialog();
        }
    }

    fn dialog_react(&mut self, r: dialog::Reaction) {
        if r.close {
            self.dlg = None;
        } else if r.redraw {
            self.redraw_dialog();
        }
    }

    fn dialog_action(&mut self, a: Action) {
        let Some(d) = &mut self.dlg else { return };
        let r = d.dlg.action(a, &mut self.svc, &self.cfg);
        self.dialog_react(r);
    }

    fn dialog_key(&mut self, k: DKey) {
        let Some(d) = &mut self.dlg else { return };
        let r = d.dlg.key(k, &mut self.svc, &self.cfg);
        self.dialog_react(r);
    }

    fn apply_scale(&mut self) {
        self.logical = self.sprites.logical_size(self.cfg.scale);
        self.frames = self.sprites.render(self.cfg.scale, self.buffer_scale, self.cfg.opacity);
        if let Some(p) = &mut self.pet {
            p.set_size(self.logical.0, self.logical.1);
        }
        if let Some(l) = &self.layer {
            l.set_size(self.logical.0 as u32, self.logical.1 as u32);
        }
        self.bubble = None;
        self.shown_frame = usize::MAX;
        self.draw();
    }

    /// A normal window (not an overlay), so niri can float, move and tile it.
    /// The size is fixed, which makes niri open it floating by default; match
    /// `app-id=\"myhelpy\"` in a window-rule to change that.
    fn make_window(&self, title: &str, size: (i32, i32)) -> Window {
        let surface = self.compositor.create_surface(&self.qh);
        let win = self.xdg_shell.create_window(surface, WindowDecorations::None, &self.qh);
        win.set_title(title);
        win.set_app_id("myhelpy");
        win.set_min_size(Some((size.0 as u32, size.1 as u32)));
        win.set_max_size(Some((size.0 as u32, size.1 as u32)));
        let _ = win.set_buffer_scale(self.buffer_scale as u32);
        win.commit();
        win
    }

    fn toggle_panel(&mut self) {
        if self.panel.is_some() {
            self.panel = None;
            return;
        }
        let panel = ui::render_panel(&self.font, &self.cfg, &self.monitor_label(), self.buffer_scale);
        let win = self.make_window("MyHelpy Settings", (ui::PANEL_W, ui::PANEL_H));
        self.panel = Some(PanelWin { win, panel, configured: false });
    }

    fn redraw_panel(&mut self) {
        let bs = self.buffer_scale;
        let monitor = self.monitor_label();
        let (font, cfg) = (&self.font, &self.cfg);
        if let Some(p) = &mut self.panel {
            p.panel = ui::render_panel(font, cfg, &monitor, bs);
            if p.configured {
                let c = &p.panel.canvas;
                attach(&mut self.pool, &p.win, c.w, c.h, &c.data);
            }
        }
    }

    fn do_action(&mut self, a: Action) {
        match a {
            Action::ToggleFloat => {
                self.cfg.float = !self.cfg.float;
                if let Some(p) = &mut self.pet {
                    p.set_float(self.cfg.float);
                }
            }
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
            Action::ToggleWalk => {
                self.cfg.walk = !self.cfg.walk;
                if let Some(p) = &mut self.pet {
                    p.set_walk(self.cfg.walk);
                }
            }
            Action::SpeedDec | Action::SpeedInc => {
                self.cfg.speed = step(SPEED_STEPS, self.cfg.speed, a == Action::SpeedInc);
                if let Some(p) = &mut self.pet {
                    p.speed = self.cfg.speed as f32 / 100.0;
                }
            }
            Action::OpacityDec | Action::OpacityInc => {
                self.cfg.opacity = step(OPACITY_STEPS, self.cfg.opacity, a == Action::OpacityInc);
                self.frames = self.sprites.render(self.cfg.scale, self.buffer_scale, self.cfg.opacity);
                self.shown_frame = usize::MAX;
                self.draw();
            }
            Action::ScaleDec | Action::ScaleInc => {
                let d = if a == Action::ScaleInc { 0.1 } else { -0.1 };
                let v = ((self.cfg.scale + d) * 10.0).round() / 10.0;
                self.cfg.scale = v.clamp(0.2, 1.5);
                self.apply_scale();
            }
            Action::BottomDec | Action::BottomInc => {
                let d = if a == Action::BottomInc { 10 } else { -10 };
                self.cfg.bottom = (self.cfg.bottom + d).clamp(0, 500);
                if let Some(p) = &mut self.pet {
                    p.set_screen(self.out_size.0, self.out_size.1, self.cfg.bottom);
                }
            }
            Action::ToggleOverlay => {
                self.cfg.overlay = !self.cfg.overlay;
                self.make_pet_layer();
            }
            Action::NextOutput => self.next_output(),
            Action::ToggleTalk => self.cfg.talk_click = !self.cfg.talk_click,
            Action::ToggleDrag => self.cfg.drag = !self.cfg.drag,
            Action::Place => {
                self.cfg.save();
                self.start_place();
                return;
            }
            Action::ToggleMusic => {
                self.cfg.music = !self.cfg.music;
                self.svc.restart_music();
            }
            Action::SensDec | Action::SensInc => {
                self.cfg.music_sens = step(SENS_STEPS, self.cfg.music_sens, a == Action::SensInc);
                self.svc.restart_music();
            }
            Action::NextModel => {
                let list = self.cfg.provider.chain();
                let i = list.iter().position(|m| *m == self.cfg.model()).map_or(0, |i| (i + 1) % list.len());
                self.cfg.set_model(list[i].to_string());
            }
            Action::NextProvider => {
                self.cfg.provider = self.cfg.provider.other();
            }
            Action::ToggleFallback => self.cfg.fallback = !self.cfg.fallback,
            Action::ToggleAgent => {
                self.cfg.agent = !self.cfg.agent;
                if !self.cfg.agent {
                    self.svc.deny();
                }
            }
            Action::OpenTimer => self.open_dialog(Dialog::timer()),
            Action::OpenChat => self.open_dialog(Dialog::chat()),
            Action::OpenPerms => self.open_dialog(Dialog::perms()),
            Action::EditMessages => self.open_editor(),
            Action::SayHi => self.say_random(),
            Action::Quit => self.exit = true,
            Action::Close => {
                self.panel = None;
            }
            _ => {}
        }
        self.cfg.save();
        self.redraw_panel();
    }

    fn start_place(&mut self) {
        if self.place.is_some() {
            return;
        }
        let surface = self.compositor.create_surface(&self.qh);
        let layer = self.layer_shell.create_layer_surface(
            &self.qh,
            surface,
            Layer::Overlay,
            Some("myhelpy-place"),
            self.output.as_ref(),
        );
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, 0);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        let _ = layer.set_buffer_scale(self.buffer_scale as u32);
        layer.commit();
        self.place = Some(PlaceWin { layer, configured: false });
        // get the panel out of the way
        self.panel = None;
        self.dlg = None;
    }

    fn open_editor(&mut self) {
        if self.editor.is_some() {
            return;
        }
        self.dlg = None;
        config::ensure_messages_file();
        let st = ui::EditorState { msgs: config::load_messages(), page: 0, input: String::new(), editing: None };
        let panel = ui::render_editor(&self.font, &st, self.buffer_scale);
        let win = self.make_window("MyHelpy Messages", (ui::ED_W, ui::ED_H));
        self.editor = Some(EditorWin { win, panel, configured: false, st });
    }

    fn redraw_editor(&mut self) {
        let bs = self.buffer_scale;
        let font = &self.font;
        if let Some(e) = &mut self.editor {
            e.panel = ui::render_editor(font, &e.st, bs);
            if e.configured {
                let c = &e.panel.canvas;
                attach(&mut self.pool, &e.win, c.w, c.h, &c.data);
            }
        }
    }

    fn editor_action(&mut self, a: Action) {
        let Some(e) = &mut self.editor else { return };
        let st = &mut e.st;
        let mut changed = false;
        match a {
            Action::EdEdit(i) => {
                if let Some(m) = st.msgs.get(i) {
                    st.input = m.clone();
                    st.editing = Some(i);
                }
            }
            Action::EdDel(i) => {
                if i < st.msgs.len() {
                    st.msgs.remove(i);
                    changed = true;
                    match st.editing {
                        Some(j) if j == i => {
                            st.editing = None;
                            st.input.clear();
                        }
                        Some(j) if j > i => st.editing = Some(j - 1),
                        _ => {}
                    }
                    st.page = st.page.min(st.pages() - 1);
                }
            }
            Action::EdPrev => st.page = st.page.saturating_sub(1),
            Action::EdNext => st.page = (st.page + 1).min(st.pages() - 1),
            Action::EdSubmit => {
                let t = st.input.trim().to_string();
                if !t.is_empty() {
                    match st.editing.take() {
                        Some(i) if i < st.msgs.len() => st.msgs[i] = t,
                        _ => {
                            st.msgs.push(t);
                            st.page = st.pages() - 1;
                        }
                    }
                    st.input.clear();
                    changed = true;
                }
            }
            Action::EdCancel => {
                st.editing = None;
                st.input.clear();
            }
            Action::EdClose => {
                self.editor = None;
                return;
            }
            _ => {}
        }
        if changed {
            config::save_messages(&st.msgs);
        }
        self.redraw_editor();
    }

    fn handle_key(&mut self, ev: KeyEvent) {
        if self.place.is_some() {
            if ev.keysym == Keysym::Escape {
                self.place = None;
            }
            return;
        }
        let paste = self.ctrl && matches!(ev.keysym, Keysym::v | Keysym::V);
        let focus = self.kb_focus.clone();
        if self.dlg.as_ref().is_some_and(|d| Some(d.win.wl_surface()) == focus.as_ref()) {
            let k = match ev.keysym {
                Keysym::Escape => Some(DKey::Escape),
                Keysym::Return | Keysym::KP_Enter => Some(DKey::Enter),
                Keysym::BackSpace => Some(DKey::Backspace),
                _ if paste => Some(DKey::Paste),
                _ if self.ctrl => None,
                _ => ev.utf8.as_deref().and_then(|t| t.chars().next()).map(DKey::Char),
            };
            if let Some(k) = k {
                if let DKey::Char(_) = k {
                    // utf8 may hold more than one char; feed them all
                    for c in ev.utf8.as_deref().unwrap_or("").chars() {
                        self.dialog_key(DKey::Char(c));
                    }
                } else {
                    self.dialog_key(k);
                }
            }
            return;
        }
        let Some(e) = self.editor.as_mut().filter(|e| Some(e.win.wl_surface()) == focus.as_ref()) else { return };
        if paste {
            if let Some(t) = crate::clipboard::read_oneline() {
                for c in t.chars() {
                    if e.st.input.chars().count() < 160 {
                        e.st.input.push(c);
                    }
                }
            }
            self.redraw_editor();
            return;
        }
        match ev.keysym {
            Keysym::Escape => {
                if e.st.editing.is_some() {
                    self.editor_action(Action::EdCancel);
                } else {
                    self.editor = None;
                }
                return;
            }
            Keysym::Return | Keysym::KP_Enter => return self.editor_action(Action::EdSubmit),
            Keysym::BackSpace => {
                e.st.input.pop();
            }
            _ => {
                if let Some(t) = ev.utf8 {
                    for c in t.chars().filter(|c| !c.is_control()) {
                        if e.st.input.chars().count() < 160 {
                            e.st.input.push(c);
                        }
                    }
                }
            }
        }
        self.redraw_editor();
    }

    fn next_delay(&self) -> Duration {
        match &self.pet {
            Some(p) if p.is_active() => Duration::from_millis(16),
            _ => Duration::from_millis(100),
        }
    }
}

pub fn run(cfg: Config) {
    let conn = Connection::connect_to_env().expect("cannot connect to the Wayland compositor");
    let (globals, event_queue) = registry_queue_init(&conn).expect("registry init failed");
    let qh = event_queue.handle();

    let compositor = CompositorState::bind(&globals, &qh).expect("wl_compositor missing");
    let layer_shell = LayerShell::bind(&globals, &qh).expect("wlr-layer-shell not supported");
    let xdg_shell = XdgShell::bind(&globals, &qh).expect("xdg-shell not supported");
    let shm = Shm::bind(&globals, &qh).expect("wl_shm missing");
    let mut event_loop: EventLoop<App> = EventLoop::try_new().expect("event loop");
    let loop_handle = event_loop.handle();
    let sprites = Sprites::load();
    let pool = SlotPool::new(512 * 1024, &shm).expect("shm pool");

    let mut app = App {
        registry_state: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        compositor,
        layer_shell,
        xdg_shell,
        shm,
        qh: qh.clone(),
        cfg,
        font: ui::load_font(),
        output: None,
        out_size: (1920, 1080),
        bubble: None,
        panel: None,
        editor: None,
        dlg: None,
        svc: services::Services::new(),
        ctrl: false,
        kb_focus: None,
        place: None,
        relative_state: RelativePointerState::bind(&globals, &qh),
        relative: None,
        loop_handle,
        keyboard: None,
        next_bubble: Instant::now(),
        next_water: Instant::now(),
        pool,
        layer: None,
        configured: false,
        exit: false,
        sprites,
        frames: Vec::new(),
        buffer_scale: 1,
        logical: (1, 1),
        pet: None,
        shown_frame: usize::MAX,
        shown_pos: (0, 0),
        last_tick: Instant::now(),
        pointer: None,
        grab: None,
    };

    // Learn about outputs (size / scale / name) before creating the surface.
    let mut queue = event_queue;
    queue.roundtrip(&mut app).expect("roundtrip");
    queue.roundtrip(&mut app).expect("roundtrip");
    app.create_surface();
    config::ensure_messages_file();
    app.reschedule();
    if let Some(m) = app.cfg.timer {
        app.svc.timer.start(m, Instant::now());
    }

    WaylandSource::new(conn, queue).insert(event_loop.handle()).expect("wayland source");
    event_loop
        .handle()
        .insert_source(Timer::from_duration(Duration::from_millis(50)), |_, _, app| {
            app.tick();
            TimeoutAction::ToDuration(app.next_delay())
        })
        .expect("timer");

    while !app.exit {
        event_loop.dispatch(None, &mut app).expect("event loop");
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        new_factor: i32,
    ) {
        let new_factor = new_factor.max(1);
        if new_factor == self.buffer_scale {
            return;
        }
        self.buffer_scale = new_factor;
        self.frames = self.sprites.render(self.cfg.scale, new_factor, self.cfg.opacity);
        if let Some(layer) = &self.layer {
            let _ = layer.set_buffer_scale(new_factor as u32);
        }
        self.draw();
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        // Resolution / scale changed: refresh the walking area.
        if let (Some(pet), Some(info)) = (&mut self.pet, self.output_state.info(&output)) {
            if let Some((w, h)) = info.logical_size {
                pet.set_screen(w, h, self.cfg.bottom);
            }
        }
    }
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        let surf = layer.wl_surface();
        if self.bubble.as_ref().is_some_and(|b| b.layer.wl_surface() == surf) {
            self.bubble = None;
        } else if self.place.as_ref().is_some_and(|p| p.layer.wl_surface() == surf) {
            self.place = None;
        } else {
            self.exit = true;
        }
    }
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        cfgure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let surf = layer.wl_surface();
        if let Some(pw) = self.place.as_mut().filter(|p| p.layer.wl_surface() == surf) {
            pw.configured = true;
            let (w, h) = (cfgure.new_size.0 as i32, cfgure.new_size.1 as i32);
            let (w, h) = if w > 0 && h > 0 { (w, h) } else { self.out_size };
            let c = ui::render_place(&self.font, w, h, self.buffer_scale);
            attach(&mut self.pool, &pw.layer, c.w, c.h, &c.data);
        } else if let Some(b) = self.bubble.as_mut().filter(|b| b.layer.wl_surface() == surf) {
            b.configured = true;
            attach(&mut self.pool, &b.layer, b.canvas.w, b.canvas.h, &b.canvas.data);
        } else {
            self.configured = true;
            self.last_tick = Instant::now();
            self.draw();
        }
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seat_state.get_pointer(qh, &seat).ok();
            if let Some(p) = &self.pointer {
                self.relative = self.relative_state.get_relative_pointer(p, qh).ok();
            }
        }
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = self
                .seat_state
                .get_keyboard_with_repeat(
                    qh,
                    &seat,
                    None,
                    self.loop_handle.clone(),
                    Box::new(|app, _kb, ev| app.handle_key(ev)),
                )
                .ok();
        }
    }
    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer {
            if let Some(r) = self.relative.take() {
                r.destroy();
            }
            if let Some(p) = self.pointer.take() {
                p.release();
            }
        }
        if capability == Capability::Keyboard {
            if let Some(k) = self.keyboard.take() {
                k.release();
            }
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl PointerHandler for App {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        let mut clicked = false;
        for ev in events {
            // placement overlay
            if self.place.as_ref().is_some_and(|p| &ev.surface == p.layer.wl_surface()) {
                if let PointerEventKind::Press { button, .. } = ev.kind {
                    if button == BTN_LEFT {
                        let (cx, cy) = (ev.position.0 as f32, ev.position.1 as f32);
                        let (w, h) = (self.logical.0 as f32, self.logical.1 as f32);
                        if let Some(p) = &mut self.pet {
                            p.place(cx - w / 2.0, cy - h / 2.0);
                        }
                    }
                    if button == BTN_LEFT || button == BTN_RIGHT {
                        self.place = None;
                    }
                }
                continue;
            }
            // message editor
            if self.editor.as_ref().is_some_and(|e| &ev.surface == e.win.wl_surface()) {
                if let PointerEventKind::Press { button: BTN_LEFT, .. } = ev.kind {
                    let (px, py) = (ev.position.0 as f32, ev.position.1 as f32);
                    let hit = self.editor.as_ref().and_then(|e| {
                        e.panel
                            .hits
                            .iter()
                            .find(|((x, y, w, h), _)| px >= *x && px <= x + w && py >= *y && py <= y + h)
                            .map(|(_, a)| *a)
                    });
                    if let Some(a) = hit {
                        self.editor_action(a);
                    }
                }
                continue;
            }
            // timer / chat window
            if self.dlg.as_ref().is_some_and(|d| &ev.surface == d.win.wl_surface()) {
                if let PointerEventKind::Press { button: BTN_LEFT, .. } = ev.kind {
                    let (px, py) = (ev.position.0 as f32, ev.position.1 as f32);
                    let hit = self.dlg.as_ref().and_then(|d| {
                        d.panel
                            .hits
                            .iter()
                            .find(|((x, y, w, h), _)| px >= *x && px <= x + w && py >= *y && py <= y + h)
                            .map(|(_, a)| *a)
                    });
                    if let Some(a) = hit {
                        self.dialog_action(a);
                    }
                }
                continue;
            }
            // settings panel
            if self.panel.as_ref().is_some_and(|p| &ev.surface == p.win.wl_surface()) {
                if let PointerEventKind::Press { button: BTN_LEFT, .. } = ev.kind {
                    let (px, py) = (ev.position.0 as f32, ev.position.1 as f32);
                    let hit = self.panel.as_ref().and_then(|p| {
                        p.panel
                            .hits
                            .iter()
                            .find(|((x, y, w, h), _)| px >= *x && px <= x + w && py >= *y && py <= y + h)
                            .map(|(_, a)| *a)
                    });
                    if let Some(a) = hit {
                        self.do_action(a);
                    }
                }
                continue;
            }
            if Some(&ev.surface) != self.layer.as_ref().map(|l| l.wl_surface()) {
                continue;
            }
            match ev.kind {
                PointerEventKind::Press { button, .. } => match button {
                    BTN_LEFT => {
                        self.grab = Some(Grab { start: ev.position, moved: false, acc: (0.0, 0.0) });
                    }
                    BTN_RIGHT => {
                        if let Some(p) = &mut self.pet {
                            p.hop();
                        }
                    }
                    BTN_MIDDLE => self.toggle_panel(),
                    _ => {}
                },
                PointerEventKind::Motion { .. } => {
                    // Fallback only: without relative-pointer, derive the screen position
                    // from our window origin + local position.
                    if self.relative.is_none() && self.cfg.drag {
                        if let Some(g) = &mut self.grab {
                            let d = (ev.position.0 - g.start.0, ev.position.1 - g.start.1);
                            if !g.moved && (d.0.abs() > 4.0 || d.1.abs() > 4.0) {
                                g.moved = true;
                                if let Some(p) = &mut self.pet {
                                    p.start_drag();
                                }
                            }
                            if g.moved {
                                let x = self.shown_pos.0 as f64 + ev.position.0 - g.start.0;
                                let y = self.shown_pos.1 as f64 + ev.position.1 - g.start.1;
                                if let Some(p) = &mut self.pet {
                                    p.drag_to(x as f32, y as f32);
                                }
                            }
                        }
                    }
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    if let Some(g) = self.grab.take() {
                        if let Some(p) = &mut self.pet {
                            if g.moved {
                                p.end_drag();
                            } else {
                                p.dance();
                                clicked = true;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if clicked && self.cfg.talk_click {
            self.say_random();
        }
    }
}

impl RelativePointerHandler for App {
    fn relative_pointer_motion(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &zwp_relative_pointer_v1::ZwpRelativePointerV1,
        _: &wl_pointer::WlPointer,
        ev: RelativeMotionEvent,
    ) {
        if !self.cfg.drag {
            return;
        }
        let Some(g) = &mut self.grab else { return };
        let (dx, dy) = ev.delta;
        if !g.moved {
            g.acc.0 += dx;
            g.acc.1 += dy;
            if g.acc.0.abs() > 4.0 || g.acc.1.abs() > 4.0 {
                g.moved = true;
                if let Some(p) = &mut self.pet {
                    p.start_drag();
                    p.drag_by(g.acc.0 as f32, g.acc.1 as f32);
                }
            }
        } else if let Some(p) = &mut self.pet {
            p.drag_by(dx as f32, dy as f32);
        }
    }
}

impl KeyboardHandler for App {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
        self.kb_focus = Some(surface.clone());
    }
    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        if self.kb_focus.as_ref() == Some(surface) {
            self.kb_focus = None;
        }
        self.ctrl = false;
    }
    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.handle_key(event);
    }
    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
        // repeats arrive through the callback given to get_keyboard_with_repeat
    }
    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }
    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        m: Modifiers,
        _: smithay_client_toolkit::seat::keyboard::RawModifiers,
        _: u32,
    ) {
        self.ctrl = m.ctrl;
    }
}

impl WindowHandler for App {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, window: &Window) {
        let surf = window.wl_surface();
        if self.panel.as_ref().is_some_and(|p| p.win.wl_surface() == surf) {
            self.panel = None;
        } else if self.editor.as_ref().is_some_and(|e| e.win.wl_surface() == surf) {
            self.editor = None;
        } else if self.dlg.as_ref().is_some_and(|d| d.win.wl_surface() == surf) {
            self.dlg = None;
        }
    }

    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, window: &Window, _: WindowConfigure, _: u32) {
        // the size is fixed, so whatever the compositor suggests, we draw the same picture
        let surf = window.wl_surface();
        if let Some(e) = self.editor.as_mut().filter(|e| e.win.wl_surface() == surf) {
            e.configured = true;
            let c = &e.panel.canvas;
            attach(&mut self.pool, &e.win, c.w, c.h, &c.data);
        } else if let Some(d) = self.dlg.as_mut().filter(|d| d.win.wl_surface() == surf) {
            d.configured = true;
            let c = &d.panel.canvas;
            attach(&mut self.pool, &d.win, c.w, c.h, &c.data);
        } else if let Some(p) = self.panel.as_mut().filter(|p| p.win.wl_surface() == surf) {
            p.configured = true;
            let c = &p.panel.canvas;
            attach(&mut self.pool, &p.win, c.w, c.h, &c.data);
        }
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

delegate_registry!(App);

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}

smithay_client_toolkit::delegate_dispatch2!(App);
