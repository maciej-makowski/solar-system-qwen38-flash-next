//! Application wiring: WASM entry point, requestAnimationFrame loop, camera
//! interaction (drag-rotate, wheel-zoom, right-drag pan, double-click follow),
//! trail ring buffers, DOM labels and the control panel event handlers.

#![cfg(target_arch = "wasm32")]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{
    HtmlCanvasElement, HtmlDivElement, HtmlInputElement, HtmlSelectElement, KeyboardEvent,
    MouseEvent, PointerEvent, WheelEvent, Window,
};

use crate::camera::OrbitCamera;
use crate::physics::{Body, System, Vec3, G};
use crate::presets;
use crate::render::Renderer;
use crate::ui::{self, UiHandles};

const TRAIL_MAX: usize = 2500;

#[derive(Clone, Copy)]
enum NumField {
    M,
    X,
    Y,
    Z,
    Vx,
    Vy,
    Vz,
}

struct Trail {
    pts: VecDeque<[f64; 3]>,
    last_day: f64,
}

struct DragState {
    active: bool,
    pan: bool,
    x: f64,
    y: f64,
}

pub struct Sim {
    pub sys: System,
    pub cam: OrbitCamera,
    trails: Vec<Trail>,
    trail_days: f64,
    labels: Vec<HtmlDivElement>,
    running: bool,
    days_per_sec: f64,
    size_scale: f64,
    e0: f64,
    follow: Option<usize>,
    selected: Option<usize>,
    fps: f64,
    last_ms: f64,
    drag: DragState,
    preset_name: String,
}

impl Sim {
    fn load(&mut self, name: &str) {
        self.preset_name = name.to_string();
        self.sys = presets::by_name(name);
        self.trails = (0..self.sys.bodies.len()).map(|_| Trail { pts: VecDeque::new(), last_day: 0.0 }).collect();
        self.trail_days = match name {
            "Figure-eight three-body" => 0.1,
            "Binary star + circumbinary planet" => 1.2,
            "Sun-Earth L1 station" => 0.1,
            "Retrograde moon (stable)" | "Prograde moon (ejects)" => 0.05,
            _ => 0.3,
        };
        self.follow = None;
        self.selected = None;
        self.e0 = self.sys.energy();
        self.cam.target = Vec3::ZERO;
        self.cam.fit(self.sys.max_radius() * 1.2);
    }

    fn push_trails(&mut self) {
        for (i, b) in self.sys.bodies.iter().enumerate() {
            let t = &mut self.trails[i];
            if self.sys.time - t.last_day >= self.trail_days {
                t.last_day = self.sys.time;
                t.pts.push_back([b.p.x, b.p.y, b.p.z]);
                while t.pts.len() > TRAIL_MAX {
                    t.pts.pop_front();
                }
            }
        }
    }

    fn display_body(b: &Body, scale: f64) -> (Vec3, [f32; 3], f64, f64) {
        // display radius: physical mass^0.35 scaling times user size multiplier;
        // shader additionally clamps to a minimum on-screen pixel radius
        let r = 0.004_65 * b.m.max(1e-12).powf(0.35) * scale;
        let glow = if b.m > 0.05 { 0.9 } else { 0.45 };
        (b.p, b.color, r, glow)
    }

    fn pick(&self, aspect: f64, sx: f64, sy: f64) -> Option<usize> {
        let (o, d) = self.cam.ray(aspect, sx, sy);
        let tol = self.cam.dist * 0.02; // generous click tolerance in AU
        let mut best: Option<(usize, f64)> = None;
        for (i, b) in self.sys.bodies.iter().enumerate() {
            let w = b.p - o;
            let along = w.dot(d);
            if along <= 0.0 {
                continue;
            }
            let perp = (w - d * along).norm();
            if perp < tol.max(0.02) && best.map_or(true, |(_, bd)| along < bd) {
                best = Some((i, along));
            }
        }
        best.map(|(i, _)| i)
    }
}

fn window() -> Window {
    web_sys::window().expect("no window")
}

fn css_size(canvas: &HtmlCanvasElement) -> (f64, f64) {
    (canvas.client_width() as f64, canvas.client_height() as f64)
}

fn hex_to_rgb(s: &str) -> [f32; 3] {
    let h = s.trim_start_matches('#');
    let f = |i: usize| -> f32 {
        if h.len() < i + 2 {
            return 1.0;
        }
        u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(255) as f32 / 255.0
    };
    [f(0), f(2), f(4)]
}

fn rgb_to_hex(c: [f32; 3]) -> String {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", q(c[0]), q(c[1]), q(c[2]))
}

/// Rebuild the editable body table from scratch.
fn rebuild_table(sim_rc: &Rc<RefCell<Sim>>, ui_rc: &Rc<UiHandles>) {
    let tbody = ui_rc.table_body.clone();
    while let Some(c) = tbody.first_child() {
        tbody.remove_child(&c).ok();
    }
    // drop old labels (they live in document.body, not on document itself)
    {
        let s = sim_rc.borrow();
        if let Some(body_el) = window().document().and_then(|d| d.body()) {
            for l in &s.labels {
                body_el.remove_child(l).ok();
            }
        }
    }
    sim_rc.borrow_mut().labels.clear();

    let doc = window().document().unwrap();
    let n = sim_rc.borrow().sys.bodies.len();
    for i in 0..n {
        // copy out everything we need so no borrow of Sim survives across closures
        let (name, m, p, v, color, is_sel) = {
            let s = sim_rc.borrow();
            let b = &s.sys.bodies[i];
            (b.name.clone(), b.m, b.p, b.v, b.color, s.selected == Some(i))
        };
        let row = doc.create_element("tr").unwrap();
        if is_sel {
            row.set_class_name("sel");
        }

        // name cell
        let td = doc.create_element("td").unwrap();
        let name_in: HtmlInputElement = doc.create_element("input").unwrap().dyn_into().unwrap();
        name_in.set_attribute("type", "text").unwrap();
        name_in.set_value(&name);
        {
            let sim2 = Rc::clone(sim_rc);
            let ni = name_in.clone();
            let cb = Closure::wrap(Box::new(move || {
                let mut s = sim2.borrow_mut();
                if let Some(bb) = s.sys.bodies.get_mut(i) {
                    bb.name = ni.value();
                }
            }) as Box<dyn Fn()>);
            name_in
                .add_event_listener_with_callback("input", cb.as_ref().unchecked_ref())
                .unwrap();
            cb.forget();
        }
        td.append_child(&name_in).unwrap();
        row.append_child(&td).unwrap();

        // numeric cells
        for (kind, val) in [
            (NumField::M, m),
            (NumField::X, p.x),
            (NumField::Y, p.y),
            (NumField::Z, p.z),
            (NumField::Vx, v.x),
            (NumField::Vy, v.y),
            (NumField::Vz, v.z),
        ] {
            let td = doc.create_element("td").unwrap();
            let inp: HtmlInputElement = doc.create_element("input").unwrap().dyn_into().unwrap();
            inp.set_attribute("type", "number").unwrap();
            inp.set_attribute("step", "any").unwrap();
            inp.set_value(&format!("{:.6}", val));
            if matches!(kind, NumField::M) {
                inp.set_attribute("class", "masscol").unwrap();
            }
            let sim2 = Rc::clone(sim_rc);
            let ip = inp.clone();
            let cb = Closure::wrap(Box::new(move || {
                let val = ip.value_as_number();
                if !val.is_finite() {
                    return;
                }
                let mut s = sim2.borrow_mut();
                if let Some(bb) = s.sys.bodies.get_mut(i) {
                    match kind {
                        NumField::M => bb.m = val,
                        NumField::X => bb.p.x = val,
                        NumField::Y => bb.p.y = val,
                        NumField::Z => bb.p.z = val,
                        NumField::Vx => bb.v.x = val,
                        NumField::Vy => bb.v.y = val,
                        NumField::Vz => bb.v.z = val,
                    }
                }
                s.e0 = s.sys.energy(); // user edited state: re-anchor drift reference
                if let Some(t) = s.trails.get_mut(i) {
                    t.pts.clear();
                }
            }) as Box<dyn Fn()>);
            inp
                .add_event_listener_with_callback("input", cb.as_ref().unchecked_ref())
                .unwrap();
            cb.forget();
            td.append_child(&inp).unwrap();
            row.append_child(&td).unwrap();
        }

        // color cell
        let td = doc.create_element("td").unwrap();
        let col: HtmlInputElement = doc.create_element("input").unwrap().dyn_into().unwrap();
        col.set_attribute("type", "color").unwrap();
        col.set_value(&rgb_to_hex(color));
        {
            let sim2 = Rc::clone(sim_rc);
            let cl = col.clone();
            let cb = Closure::wrap(Box::new(move || {
                let mut s = sim2.borrow_mut();
                if let Some(bb) = s.sys.bodies.get_mut(i) {
                    bb.color = hex_to_rgb(&cl.value());
                }
            }) as Box<dyn Fn()>);
            col
                .add_event_listener_with_callback("input", cb.as_ref().unchecked_ref())
                .unwrap();
            cb.forget();
        }
        td.append_child(&col).unwrap();
        row.append_child(&td).unwrap();

        // row click selects the body (also enables follow)
        {
            let sim2 = Rc::clone(sim_rc);
            let ui2 = Rc::clone(ui_rc);
            let cb = Closure::wrap(Box::new(move || {
                {
                    let mut s = sim2.borrow_mut();
                    s.selected = Some(i);
                    s.follow = Some(i);
                }
                rebuild_table(&sim2, &ui2); // re-highlight rows
            }) as Box<dyn Fn()>);
            row.add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())
                .unwrap();
            cb.forget();
        }

        tbody.append_child(&row).unwrap();
    }

    // create floating labels
    {
        let mut s = sim_rc.borrow_mut();
        for i in 0..n {
            let div: HtmlDivElement = doc.create_element("div").unwrap().dyn_into().unwrap();
            div.set_class_name("label");
            div.set_text_content(Some(&s.sys.bodies[i].name));
            doc.body().unwrap().append_child(&div).unwrap();
            s.labels.push(div);
        }
    }
}

fn speed_from_slider(v: f64) -> f64 {
    0.1 * 36_500f64.powf(v / 1000.0)
}

fn frame(
    s: &mut Sim,
    canvas: &HtmlCanvasElement,
    renderer: &mut Renderer,
    ui: &UiHandles,
) -> Result<(), String> {
    let now_ms = js_sys::Date::now();
    let real_dt = ((now_ms - s.last_ms) / 1000.0).clamp(0.0, 0.1);
    s.last_ms = now_ms;
    if real_dt > 0.0 {
        s.fps = s.fps * 0.9 + (1.0 / real_dt) * 0.1;
    }

    if s.running {
        let steps = ((s.days_per_sec * real_dt) / s.sys.dt).floor() as u64;
        for _ in 0..steps.min(4000) {
            s.sys.step(s.sys.dt);
            s.push_trails();
        }
    }

    if let Some(i) = s.follow {
        if let Some(b) = s.sys.bodies.get(i) {
            s.cam.target = b.p;
        }
    }

    // resize canvas to its CSS size * device pixel ratio
    let dpr = window().device_pixel_ratio();
    let (cw, ch) = css_size(canvas);
    let w = (cw * dpr).round() as i32;
    let h = (ch * dpr).round() as i32;
    if canvas.width() != w as u32 || canvas.height() != h as u32 {
        canvas.set_width(w as u32);
        canvas.set_height(h as u32);
        renderer.resize(w, h)?;
    }
    let aspect = w.max(1) as f64 / h.max(1) as f64;

    // gather render data
    let bodies: Vec<_> = s.sys.bodies.iter().map(|b| Sim::display_body(b, s.size_scale)).collect();

    let mut trail_data: Vec<f32> = Vec::new();
    let mut trail_draws: Vec<(i32, [f32; 3])> = Vec::new();
    if ui.trails.checked() {
        for (bi, t) in s.trails.iter().enumerate() {
            let n = t.pts.len();
            if n < 2 {
                trail_draws.push((0, [0.; 3]));
                continue;
            }
            let color = s.sys.bodies[bi].color;
            for (k, pt) in t.pts.iter().enumerate() {
                let next = t.pts.get(k + 1).unwrap_or(pt);
                let age = 1.0 - k as f32 / (n - 1) as f32;
                for side in [-1.0f32, 1.0] {
                    trail_data.extend_from_slice(&[
                        pt[0] as f32,
                        pt[1] as f32,
                        pt[2] as f32,
                        next[0] as f32,
                        next[1] as f32,
                        next[2] as f32,
                        age,
                        side,
                    ]);
                }
            }
            trail_draws.push(((n * 2) as i32, color));
        }
    }

    renderer.draw(
        &s.cam,
        aspect,
        &bodies,
        &trail_data,
        &trail_draws,
        ui.grid.checked(),
        (2.5 * dpr as f64) as f32,
        (2.5 * s.size_scale * dpr as f64) as f32,
    )?;

    // labels
    let vp = s.cam.vp(aspect);
    for (i, div) in s.labels.iter().enumerate() {
        if !ui.labels.checked() || i >= s.sys.bodies.len() {
            div.set_attribute("style", "display:none").unwrap();
            continue;
        }
        match s.cam.project(&vp, s.sys.bodies[i].p) {
            Some((sx, sy)) => {
                div.set_text_content(Some(&s.sys.bodies[i].name));
                div.set_attribute(
                    "style",
                    &format!(
                        "display:block; left:{}px; top:{}px; color:{}",
                        sx as f64 * cw,
                        sy as f64 * ch + 6.0,
                        rgb_to_hex(s.sys.bodies[i].color)
                    ),
                )
                .unwrap();
            }
            None => div.set_attribute("style", "display:none").unwrap(),
        }
    }

    // HUD
    let drift = if s.e0.abs() > 1e-30 {
        (s.sys.energy() - s.e0) / s.e0.abs()
    } else {
        0.0
    };
    let years = s.sys.time / 365.25;
    let follow_txt = match s.follow {
        Some(i) => s.sys.bodies.get(i).map_or("-".to_string(), |b| b.name.clone()),
        None => "-".to_string(),
    };
    ui.hud.set_text_content(Some(&format!(
        "t = {:.2} yr   |   E drift {:+.3e}   |   {:.0} fps   |   {}\n{}",
        years, drift, s.fps, s.preset_name, follow_txt
    )));

    Ok(())
}

#[wasm_bindgen]
pub fn run() -> Result<(), JsValue> {
    let win = window();
    let doc = win.document().ok_or("no document")?;
    let canvas: HtmlCanvasElement = doc
        .get_element_by_id("gl")
        .ok_or("canvas #gl not found")?
        .dyn_into()
        .map_err(|_| "not a canvas")?;

    let renderer = Renderer::new(&canvas).map_err(|e| JsValue::from_str(&e))?;
    let ui_handles = ui::build_ui(&doc)?;

    let mut sim = Sim {
        sys: presets::solar_system(),
        cam: OrbitCamera::default(),
        trails: Vec::new(),
        trail_days: 0.3,
        labels: Vec::new(),
        running: true,
        days_per_sec: speed_from_slider(450.0),
        size_scale: 3.0,
        e0: 0.0,
        follow: None,
        selected: None,
        fps: 60.0,
        last_ms: 0.0,
        drag: DragState { active: false, pan: false, x: 0.0, y: 0.0 },
        preset_name: presets::default_name().to_string(),
    };
    sim.load(presets::default_name());

    let sim_rc = Rc::new(RefCell::new(sim));
    let renderer_rc = Rc::new(RefCell::new(renderer));
    let ui_rc = Rc::new(ui_handles);
    rebuild_table(&sim_rc, &ui_rc);
    ui_rc.preset.set_value(&sim_rc.borrow().preset_name);
    ui_rc.speed_label.set_text_content(Some(&format!(
        "{:.1} days/s",
        sim_rc.borrow().days_per_sec
    )));
    ui_rc.size_label.set_text_content(Some("3.0×"));

    // ---- canvas interaction
    {
        let sim2 = Rc::clone(&sim_rc);
        let cb = Closure::wrap(Box::new(move |e: PointerEvent| {
            let mut s = sim2.borrow_mut();
            s.drag.active = true;
            s.drag.pan = e.button() == 2 || e.shift_key();
            s.drag.x = e.client_x() as f64;
            s.drag.y = e.client_y() as f64;
        }) as Box<dyn FnMut(PointerEvent)>);
        canvas.add_event_listener_with_callback(
            "pointerdown",
            cb.as_ref().unchecked_ref(),
        )?;
        cb.forget();

        let sim2 = Rc::clone(&sim_rc);
        let c2 = canvas.clone();
        let cb = Closure::wrap(Box::new(move |e: PointerEvent| {
            let mut s = sim2.borrow_mut();
            if !s.drag.active {
                return;
            }
            let dx = e.client_x() as f64 - s.drag.x;
            let dy = e.client_y() as f64 - s.drag.y;
            s.drag.x = e.client_x() as f64;
            s.drag.y = e.client_y() as f64;
            if s.drag.pan {
                s.follow = None; // panning breaks follow
                s.cam.pan(dx, dy);
            } else {
                s.cam.rotate(dx, dy);
            }
            let _ = &c2;
        }) as Box<dyn FnMut(PointerEvent)>);
        canvas.add_event_listener_with_callback(
            "pointermove",
            cb.as_ref().unchecked_ref(),
        )?;
        cb.forget();

        let sim2 = Rc::clone(&sim_rc);
        let cb = Closure::wrap(Box::new(move |_e: PointerEvent| {
            sim2.borrow_mut().drag.active = false;
        }) as Box<dyn FnMut(PointerEvent)>);
        canvas.add_event_listener_with_callback("pointerup", cb.as_ref().unchecked_ref())?;
        cb.forget();

        // wheel zoom; canvas is not a scrollable target so default listeners work fine
        let sim2 = Rc::clone(&sim_rc);
        let cb = Closure::wrap(Box::new(move |e: WheelEvent| {
            e.prevent_default();
            let mut s = sim2.borrow_mut();
            // normalize line/page delta modes to pixels, then exponential zoom
            let mut d = e.delta_y() as f64;
            match e.delta_mode() {
                1 => d *= 33.0,   // DOM_DELTA_LINE
                2 => d *= 300.0,  // DOM_DELTA_PAGE
                _ => {}
            }
            s.cam.zoom((d * 0.001).clamp(-1.5, 1.5).exp());
        }) as Box<dyn FnMut(WheelEvent)>);
        canvas.add_event_listener_with_callback("wheel", cb.as_ref().unchecked_ref())?;
        cb.forget();

        // right-drag should not open the browser context menu
        let cb = Closure::wrap(Box::new(move |e: MouseEvent| {
            e.prevent_default();
        }) as Box<dyn FnMut(MouseEvent)>);
        canvas.add_event_listener_with_callback("contextmenu", cb.as_ref().unchecked_ref())?;
        cb.forget();

        // double-click: follow nearest body (or stop following)
        let sim2 = Rc::clone(&sim_rc);
        let c2 = canvas.clone();
        let cb = Closure::wrap(Box::new(move |e: MouseEvent| {
            let s = sim2.borrow_mut();
            let (cw, ch) = css_size(&c2);
            let hit = s.pick(cw / ch, e.client_x() as f64 / cw, e.client_y() as f64 / ch);
            drop(s);
            let mut s = sim2.borrow_mut();
            s.follow = hit;
            if let Some(i) = hit {
                s.selected = Some(i);
            }
        }) as Box<dyn FnMut(MouseEvent)>);
        canvas.add_event_listener_with_callback("dblclick", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }

    // ---- keyboard: space = pause, r = reset
    {
        let sim2 = Rc::clone(&sim_rc);
        let ui2 = Rc::clone(&ui_rc);
        let cb = Closure::wrap(Box::new(move |e: KeyboardEvent| {
            match e.key().as_str() {
                " " => {
                    let mut s = sim2.borrow_mut();
                    s.running = !s.running;
                    ui2.pause_btn.set_text_content(Some(if s.running { "⏸" } else { "▶" }));
                }
                "r" | "R" => {
                    let name = sim2.borrow().preset_name.clone();
                    sim2.borrow_mut().load(&name);
                    rebuild_table(&sim2, &ui2);
                }
                _ => {}
            }
        }) as Box<dyn FnMut(KeyboardEvent)>);
        win.add_event_listener_with_callback("keydown", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }

    // ---- panel widgets
    {
        let sim2 = Rc::clone(&sim_rc);
        let ui2 = Rc::clone(&ui_rc);
        let cb = Closure::wrap(Box::new(move || {
            let sel: HtmlSelectElement = ui2.preset.clone();
            let name = sel.value();
            sim2.borrow_mut().load(&name);
            rebuild_table(&sim2, &ui2);
            ui2.pn.set_checked(sim2.borrow().sys.pn);
        }) as Box<dyn Fn()>);
        ui_rc
            .preset
            .add_event_listener_with_callback("change", cb.as_ref().unchecked_ref())?;
        cb.forget();

        // body size slider: value/10 = display radius multiplier
        let sim2 = Rc::clone(&sim_rc);
        let ui2 = Rc::clone(&ui_rc);
        let cb = Closure::wrap(Box::new(move || {
            let sc = (ui2.size.value_as_number() / 10.0).max(0.5);
            sim2.borrow_mut().size_scale = sc;
            ui2.size_label.set_text_content(Some(&format!("{:.1}×", sc)));
        }) as Box<dyn Fn()>);
        ui_rc
            .size
            .add_event_listener_with_callback("input", cb.as_ref().unchecked_ref())?;
        cb.forget();

        let sim2 = Rc::clone(&sim_rc);
        let ui2 = Rc::clone(&ui_rc);
        let cb = Closure::wrap(Box::new(move || {
            let mut s = sim2.borrow_mut();
            // add a body near the camera target on a circular orbit about the barycenter
            let r = (s.cam.dist * 0.35).max(0.1);
            let ang = s.sys.bodies.len() as f64 * 1.7;
            let m_tot: f64 = s.sys.bodies.iter().map(|b| b.m).sum();
            let vc = (G * m_tot / r).sqrt();
            let base_v = match s.follow {
                Some(i) => s.sys.bodies.get(i).map_or(Vec3::ZERO, |b| b.v),
                None => Vec3::ZERO,
            };
            let name = format!("Body {}", s.sys.bodies.len() + 1);
            let pos = s.cam.target + Vec3::new(r * ang.cos(), r * ang.sin(), 0.0);
            let vel = base_v + Vec3::new(-vc * ang.sin(), vc * ang.cos(), 0.0);
            let now = s.sys.time;
            s.sys.bodies.push(Body { name, m: 1e-6, p: pos, v: vel, color: [0.8, 0.9, 0.7] });
            s.trails.push(Trail { pts: VecDeque::new(), last_day: now });
            s.e0 = s.sys.energy();
            drop(s);
            rebuild_table(&sim2, &ui2);
        }) as Box<dyn Fn()>);
        ui_rc.add_btn
            .add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())?;
        cb.forget();

        let sim2 = Rc::clone(&sim_rc);
        let ui2 = Rc::clone(&ui_rc);
        let cb = Closure::wrap(Box::new(move || {
            let mut s = sim2.borrow_mut();
            if let Some(i) = s.selected {
                if i > 0 && i < s.sys.bodies.len() {
                    // never delete the first body (anchor mass)
                    s.sys.bodies.remove(i);
                    s.trails.remove(i);
                    let label = s.labels.remove(i);
                    if let Some(body_el) = window().document().and_then(|d| d.body()) {
                        body_el.remove_child(&label).ok();
                    }
                    s.selected = None;
                    s.follow = None;
                    s.e0 = s.sys.energy();
                }
            }
            drop(s);
            rebuild_table(&sim2, &ui2);
        }) as Box<dyn Fn()>);
        ui_rc.remove_btn
            .add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())?;
        cb.forget();

        let sim2 = Rc::clone(&sim_rc);
        let ui2 = Rc::clone(&ui_rc);
        let cb = Closure::wrap(Box::new(move || {
            let mut s = sim2.borrow_mut();
            s.running = !s.running;
            ui2.pause_btn
                .set_text_content(Some(if s.running { "⏸" } else { "▶" }));
        }) as Box<dyn Fn()>);
        ui_rc.pause_btn
            .add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())?;
        cb.forget();

        let sim2 = Rc::clone(&sim_rc);
        let cb = Closure::wrap(Box::new(move || {
            let mut s = sim2.borrow_mut();
            let dt = s.sys.dt;
            let n = (1.0 / dt).min(50_000.0) as u64;
            for _ in 0..n {
                s.sys.step(dt);
                s.push_trails();
            }
        }) as Box<dyn Fn()>);
        ui_rc.step_btn
            .add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())?;
        cb.forget();

        let sim2 = Rc::clone(&sim_rc);
        let ui2 = Rc::clone(&ui_rc);
        let cb = Closure::wrap(Box::new(move || {
            let name = sim2.borrow().preset_name.clone();
            sim2.borrow_mut().load(&name);
            rebuild_table(&sim2, &ui2);
        }) as Box<dyn Fn()>);
        ui_rc.reset_btn
            .add_event_listener_with_callback("click", cb.as_ref().unchecked_ref())?;
        cb.forget();

        let sim2 = Rc::clone(&sim_rc);
        let ui2 = Rc::clone(&ui_rc);
        let cb = Closure::wrap(Box::new(move || {
            let dps = speed_from_slider(ui2.speed.value_as_number());
            let mut s = sim2.borrow_mut();
            s.days_per_sec = dps;
            let label = if dps < 30.0 {
                format!("{:.1} days/s", dps)
            } else {
                format!("{:.2} yr/s", dps / 365.25)
            };
            ui2.speed_label.set_text_content(Some(&label));
        }) as Box<dyn Fn()>);
        ui_rc.speed
            .add_event_listener_with_callback("input", cb.as_ref().unchecked_ref())?;
        cb.forget();

        let sim2 = Rc::clone(&sim_rc);
        let ui2 = Rc::clone(&ui_rc);
        let cb = Closure::wrap(Box::new(move || {
            sim2.borrow_mut().sys.pn = ui2.pn.checked();
            let mut s = sim2.borrow_mut();
            s.e0 = s.sys.energy(); // dynamics changed: re-anchor drift reference
        }) as Box<dyn Fn()>);
        ui_rc.pn
            .add_event_listener_with_callback("input", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }

    // ---- render loop
    let sim2 = Rc::clone(&sim_rc);
    let rend2 = Rc::clone(&renderer_rc);
    let ui2 = Rc::clone(&ui_rc);
    let canvas2 = canvas.clone();
    let frame_cb: Rc<RefCell<Option<Closure<dyn FnMut(f64)>>>> = Rc::new(RefCell::new(None));
    {
        let sim3 = Rc::clone(&sim2);
        let rend3 = Rc::clone(&rend2);
        let ui3 = Rc::clone(&ui2);
        let canvas3 = Rc::new(canvas2.clone());
        let fc = Rc::clone(&frame_cb);
        let win2 = win.clone();
        *frame_cb.borrow_mut() = Some(Closure::wrap(Box::new(move |_t: f64| {
            let mut s = sim3.borrow_mut();
            if let Err(e) = frame(
                &mut s,
                &canvas3,
                &mut rend3.borrow_mut(),
                &ui3,
            ) {
                web_sys::console::log_1(&JsValue::from_str(&format!("render error: {}", e)));
            }
            drop(s);
            let f = fc.borrow();
            if let Some(c) = f.as_ref() {
                win2.request_animation_frame(c.as_ref().unchecked_ref()).ok();
            }
        }) as Box<dyn FnMut(f64)>));
    }
    win.request_animation_frame(
        frame_cb.borrow().as_ref().unwrap().as_ref().unchecked_ref(),
    )?;

    Ok(())
}
