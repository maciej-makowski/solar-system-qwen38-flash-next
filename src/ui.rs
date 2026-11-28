//! DOM construction for the control panel. Pure view code: creates elements
//! and hands back references; all behaviour is wired in app.rs.

#![cfg(target_arch = "wasm32")]

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Document, HtmlButtonElement, HtmlDivElement, HtmlInputElement, HtmlSelectElement};

pub struct UiHandles {
    pub preset: HtmlSelectElement,
    pub add_btn: HtmlButtonElement,
    pub remove_btn: HtmlButtonElement,
    pub reset_btn: HtmlButtonElement,
    pub pause_btn: HtmlButtonElement,
    pub step_btn: HtmlButtonElement,
    pub speed: HtmlInputElement,
    pub speed_label: HtmlDivElement,
    pub size: HtmlInputElement,
    pub size_label: HtmlDivElement,
    pub pn: HtmlInputElement,
    pub trails: HtmlInputElement,
    pub grid: HtmlInputElement,
    pub labels: HtmlInputElement,
    pub table_body: web_sys::HtmlElement,
    pub hud: HtmlDivElement,
}

pub fn build_ui(document: &Document) -> Result<UiHandles, JsValue> {
    let root: HtmlDivElement = document
        .create_element("div")?
        .dyn_into()
        .map_err(|_| JsValue::from_str("dom"))?;
    root.set_class_name("panel");

    let mk = |tag: &str| -> Result<web_sys::Element, JsValue> { document.create_element(tag) };

    // preset row
    let row = mk("div")?;
    row.set_inner_html("<label>Preset</label>");
    let preset: HtmlSelectElement = mk("select")?.dyn_into()?;
    for name in crate::presets::PRESETS {
        let opt = document.create_element("option")?;
        opt.set_attribute("value", name)?;
        opt.set_text_content(Some(name));
        preset.append_child(&opt)?;
    }
    row.append_child(&preset)?;
    root.append_child(&row)?;

    // buttons row
    let btns = mk("div")?;
    btns.set_class_name("btnrow");
    let add_btn: HtmlButtonElement = mk("button")?.dyn_into()?;
    add_btn.set_text_content(Some("+ body"));
    let remove_btn: HtmlButtonElement = mk("button")?.dyn_into()?;
    remove_btn.set_text_content(Some("- selected"));
    let pause_btn: HtmlButtonElement = mk("button")?.dyn_into()?;
    pause_btn.set_text_content(Some("⏸"));
    let step_btn: HtmlButtonElement = mk("button")?.dyn_into()?;
    step_btn.set_text_content(Some("⏭ +1 step"));
    let reset_btn: HtmlButtonElement = mk("button")?.dyn_into()?;
    reset_btn.set_text_content(Some("reset"));
    for b in [&add_btn, &remove_btn, &pause_btn, &step_btn, &reset_btn] {
        btns.append_child(b)?;
    }
    root.append_child(&btns)?;

    // speed slider (log scale: 0.1 .. 3650 days per second)
    let srow = mk("div")?;
    srow.set_class_name("btnrow");
    let speed: HtmlInputElement = mk("input")?.dyn_into()?;
    speed.set_attribute("type", "range")?;
    speed.set_attribute("min", "0")?;
    speed.set_attribute("max", "1000")?;
    speed.set_value("450");
    let speed_label: HtmlDivElement = mk("div")?.dyn_into()?;
    srow.append_child(&speed)?;
    srow.append_child(&speed_label)?;
    root.append_child(&srow)?;

    // body size slider (multiplier on display radius, 0.5x .. 12x)
    let zrow = mk("div")?;
    zrow.set_class_name("btnrow");
    let zlabel = mk("span")?;
    zlabel.set_text_content(Some("size"));
    let size: HtmlInputElement = mk("input")?.dyn_into()?;
    size.set_attribute("type", "range")?;
    size.set_attribute("min", "5")?;
    size.set_attribute("max", "120")?;
    size.set_value("30");
    let size_label: HtmlDivElement = mk("div")?.dyn_into()?;
    zrow.append_child(&zlabel)?;
    zrow.append_child(&size)?;
    zrow.append_child(&size_label)?;
    root.append_child(&zrow)?;

    // checkboxes
    let crow = mk("div")?;
    crow.set_class_name("checks");
    let mut inputs = Vec::new();
    for (id, label) in [
        ("pn", "1PN (GR)"),
        ("trails", "trails"),
        ("grid", "grid"),
        ("labels", "labels"),
    ] {
        let wrap = mk("label")?;
        let cb: HtmlInputElement = mk("input")?.dyn_into()?;
        cb.set_attribute("type", "checkbox")?;
        cb.set_attribute("id", id)?;
        if id != "grid" {
            cb.set_checked(true);
        }
        wrap.append_child(&cb)?;
        let sp = mk("span")?;
        sp.set_text_content(Some(&format!(" {}", label)));
        wrap.append_child(&sp)?;
        crow.append_child(&wrap)?;
        inputs.push(cb);
    }
    root.append_child(&crow)?;
    let (pn, trails, grid, labels) = (
        inputs[0].clone(),
        inputs[1].clone(),
        inputs[2].clone(),
        inputs[3].clone(),
    );

    // body table
    let table: web_sys::HtmlTableElement = mk("table")?.dyn_into()?;
    table.set_id("bodies");
    let thead = document.create_element("thead")?;
    let tr = document.create_element("tr")?;
    for h in ["name", "m/M☉", "x", "y", "z", "vx", "vy", "vz", "rgb"] {
        let th = document.create_element("th")?;
        th.set_text_content(Some(h));
        tr.append_child(&th)?;
    }
    thead.append_child(&tr)?;
    table.append_child(&thead)?;
    let tbody: web_sys::HtmlElement = mk("tbody")?.dyn_into()?;
    table.append_child(&tbody)?;
    root.append_child(&table)?;

    // hud
    let hud: HtmlDivElement = mk("div")?.dyn_into()?;
    hud.set_class_name("hud");
    root.append_child(&hud)?;

    document.body().ok_or(JsValue::from_str("no body"))?.append_child(&root)?;

    Ok(UiHandles {
        preset,
        add_btn,
        remove_btn,
        reset_btn,
        pause_btn,
        step_btn,
        speed,
        speed_label,
        size,
        size_label,
        pn,
        trails,
        grid,
        labels,
        table_body: tbody,
        hud,
    })
}

pub fn set_hud(hud: &HtmlDivElement, text: &str) {
    hud.set_text_content(Some(text));
}
