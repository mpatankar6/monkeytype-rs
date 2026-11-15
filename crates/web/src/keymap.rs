//! Port of `components/pages/test/Keymap.tsx`, `keymapLayouts.ts` and
//! `keymapConverter.ts`: the on-screen keyboard.

use std::collections::HashMap;

use engine::config::{Config, KeymapKeys, KeymapLegendStyle, KeymapMode, KeymapStyle};
use leptos::{ev, prelude::*};
use serde::Deserialize;

use crate::view_model::Ui;

/// A `LayoutObject` from `static/layouts/*.json`.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LayoutObject {
    #[serde(default)]
    pub keymap_show_top_row: bool,
    #[serde(default)]
    pub matrix_show_right_column: bool,
    #[serde(rename = "type")]
    pub kind: String,
    pub keys: HashMap<String, Vec<Vec<String>>>,
}

impl LayoutObject {
    /// `mirrorLayoutKeys` (the layout_mirror funbox).
    pub fn mirrored(mut self) -> Self {
        let reverse_index = [11usize, 10, 10, 10, 10];
        for (i, row) in ["row1", "row2", "row3", "row4", "row5"].iter().enumerate() {
            if let Some(keys) = self.keys.get_mut(*row) {
                let n = reverse_index[i].min(keys.len());
                keys[..n].reverse();
            }
        }
        self
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Geometry {
    width: Option<f64>,
    height: Option<f64>,
    x: Option<f64>,
    y: Option<f64>,
    rotation: Option<f64>,
}

/// `LayoutKey`.
#[derive(Debug, Clone, Default)]
struct LayoutKey {
    legend: Option<Vec<String>>,
    /// `layoutPosition` (row, col); the row is filled in by `build_row`.
    pos: Option<(Option<&'static str>, usize)>,
    indicator: bool,
    extra: bool,
    homing: bool,
    align_top: bool,
    geo: Geometry,
    /// `extraKeysOverride`.
    over: Option<Geometry>,
}

impl LayoutKey {
    fn w(mut self, v: f64) -> Self { self.geo.width = Some(v); self }
    fn h(mut self, v: f64) -> Self { self.geo.height = Some(v); self }
    fn x(mut self, v: f64) -> Self { self.geo.x = Some(v); self }
    fn y(mut self, v: f64) -> Self { self.geo.y = Some(v); self }
    fn rot(mut self, v: f64) -> Self { self.geo.rotation = Some(v); self }
    fn extra(mut self) -> Self { self.extra = true; self }
    fn homing(mut self) -> Self { self.homing = true; self }
    fn top(mut self) -> Self { self.align_top = true; self }
    fn over(mut self, f: impl FnOnce(Geometry) -> Geometry) -> Self {
        self.over = Some(f(Geometry::default()));
        self
    }
}

fn ow(mut g: Geometry, v: f64) -> Geometry { g.width = Some(v); g }
fn ox(mut g: Geometry, v: f64) -> Geometry { g.x = Some(v); g }
fn oy(mut g: Geometry, v: f64) -> Geometry { g.y = Some(v); g }

fn lp(col: usize) -> LayoutKey { LayoutKey { pos: Some((None, col)), ..Default::default() } }
fn leg(s: &str) -> LayoutKey { LayoutKey { legend: Some(vec![s.to_string()]), ..Default::default() } }
fn legs(s: &[&str]) -> LayoutKey { LayoutKey { legend: Some(s.iter().map(|s| s.to_string()).collect()), ..Default::default() } }
fn indicator() -> LayoutKey { LayoutKey { indicator: true, ..Default::default() } }

/// `addLayoutKeys(count, { start })`.
fn keys(count: usize, start: usize) -> Vec<LayoutKey> {
    (0..count).map(|i| lp(start + i)).collect()
}

/// `buildRow(row, keys)`.
fn build_row(row: &'static str, keys: Vec<LayoutKey>) -> Vec<LayoutKey> {
    keys.into_iter()
        .map(|mut k| {
            if let Some((r, c)) = k.pos {
                k.pos = Some((Some(r.unwrap_or(row)), c));
            }
            k
        })
        .collect()
}

/// `insertGap(gapCol, row)`.
fn insert_gap(gap: usize, row: &[LayoutKey]) -> Vec<LayoutKey> {
    row.iter()
        .enumerate()
        .map(|(i, k)| {
            let mut k = k.clone();
            if i == gap {
                k.geo.x = Some(1.0);
            }
            k
        })
        .collect()
}

fn cat(parts: Vec<Vec<LayoutKey>>) -> Vec<LayoutKey> {
    parts.into_iter().flatten().collect()
}

struct Symbols {
    ctrl: &'static str,
    shift: &'static str,
    alt: &'static str,
    meta: &'static str,
    backspace_short: &'static str,
    enter_short: &'static str,
}

/// `formatForDisplay` of the modifier names.
fn symbols() -> Symbols {
    let mac = web_sys::window().and_then(|w| w.navigator().user_agent().ok()).is_some_and(|ua| ua.contains("Mac"));
    Symbols {
        ctrl: if mac { "⌃" } else { "Ctrl" },
        shift: "⇧",
        alt: if mac { "⌥" } else { "Alt" },
        meta: if mac { "⌘" } else { "Win" },
        backspace_short: if mac { "⌫" } else { "Backspace" },
        enter_short: "↵",
    }
}

const HYPER: &str = "Monke";
const HYPER_SHORT: &str = "";
const ENTER: &str = "Enter";

fn staggered_bottom_row(s: &Symbols) -> Vec<LayoutKey> {
    vec![
        leg(s.ctrl).w(1.25).extra(),
        leg(s.meta).w(1.25).extra(),
        leg(s.alt).w(1.25).extra(),
        indicator().w(6.0).x(3.5).over(|g| ox(ow(g, 6.25), 0.0)),
        leg(s.alt).w(1.25).extra(),
        leg(s.meta).w(1.25).extra(),
        leg(HYPER).w(1.25).extra(),
        leg(s.ctrl).w(1.25).extra(),
    ]
}

fn home_row(start_extra: LayoutKey, first: LayoutKey, last_col: usize) -> Vec<LayoutKey> {
    let mut v = vec![start_extra, first];
    for col in 1..=last_col {
        let k = lp(col);
        v.push(if col == 3 || col == 6 { k.homing() } else { k });
    }
    v
}

fn staggered_ansi(s: &Symbols) -> Vec<Vec<LayoutKey>> {
    vec![
        build_row("row1", cat(vec![vec![lp(0).extra()], keys(12, 1), vec![leg("Backspace").w(2.0).extra()]])),
        build_row("row2", cat(vec![
            vec![leg("Tab").w(1.5).extra(), lp(0).x(0.5).over(|g| ox(g, 0.0))],
            keys(11, 1),
            vec![lp(12).w(1.5).extra()],
        ])),
        build_row("row3", cat(vec![
            home_row(leg("Caps").w(1.75).extra(), lp(0).x(1.0).over(|g| ox(g, 0.0)), 10),
            vec![leg(ENTER).w(2.25).extra()],
        ])),
        build_row("row4", cat(vec![
            vec![leg(s.shift).w(2.25).extra(), lp(0).x(1.5).over(|g| ox(g, 0.0))],
            keys(9, 1),
            vec![leg(s.shift).w(2.75).extra()],
        ])),
        staggered_bottom_row(s),
    ]
}

fn staggered_iso(s: &Symbols) -> Vec<Vec<LayoutKey>> {
    vec![
        build_row("row1", cat(vec![vec![lp(0).extra()], keys(12, 1), vec![leg("Backspace").w(2.0).extra()]])),
        build_row("row2", cat(vec![
            vec![leg("Tab").w(1.5).extra(), lp(0).x(0.5).over(|g| ox(g, 0.0))],
            keys(11, 1),
            vec![leg(ENTER).w(1.5).h(2.0).extra().top()],
        ])),
        build_row("row3", home_row(leg("Caps").w(1.75).extra(), lp(0).x(1.0).over(|g| ox(g, 0.0)), 11)),
        build_row("row4", cat(vec![
            vec![leg(s.shift).w(1.25).extra(), lp(0).x(0.25).over(|g| ox(g, 0.0))],
            keys(10, 1),
            vec![leg(s.shift).w(2.75).extra()],
        ])),
        staggered_bottom_row(s),
    ]
}

fn split_bottom_row(s: &Symbols) -> Vec<LayoutKey> {
    let b = staggered_bottom_row(s);
    cat(vec![
        b[0..3].to_vec(),
        vec![indicator().w(3.0).x(3.5).over(|g| ox(g, 0.0)), leg(" ").w(3.0).x(1.0).over(|g| ox(g, 1.25))],
        b[4..].to_vec(),
    ])
}

fn steno() -> Vec<Vec<LayoutKey>> {
    vec![
        vec![],
        vec![
            legs(&["s", "S"]).h(2.0), legs(&["t", "T"]), legs(&["p", "P"]), legs(&["h", "H"]), leg("*").h(2.0),
            legs(&["f", "F"]), legs(&["p", "P"]), legs(&["l", "L"]), legs(&["t", "T"]), legs(&["d", "D"]),
        ],
        vec![
            legs(&["k", "K"]).x(1.0), legs(&["w", "W"]), legs(&["r", "R"]), legs(&["r", "R"]).x(1.0),
            legs(&["b", "B"]), legs(&["g", "G"]), legs(&["s", "S"]), legs(&["z", "Z"]),
        ],
        vec![legs(&["a", "A"]).x(2.25), legs(&["o", "O"]), legs(&["e", "E"]).x(0.5), legs(&["u", "U"])],
    ]
}

fn steno_matrix() -> Vec<Vec<LayoutKey>> {
    vec![
        vec![],
        vec![
            legs(&["s", "S"]), legs(&["t", "T"]), legs(&["p", "P"]), legs(&["h", "H"]), leg("*"),
            legs(&["f", "F"]).x(1.0), legs(&["p", "P"]), legs(&["l", "L"]), legs(&["t", "T"]), legs(&["d", "D"]),
        ],
        vec![
            legs(&["s", "S"]), legs(&["k", "K"]), legs(&["w", "W"]), legs(&["r", "R"]), leg("*"),
            legs(&["r", "R"]).x(1.0), legs(&["b", "B"]), legs(&["g", "G"]), legs(&["s", "S"]), legs(&["z", "Z"]),
        ],
        vec![legs(&["a", "A"]).x(3.0), legs(&["o", "O"]), legs(&["e", "E"]).x(1.0), legs(&["u", "U"])],
    ]
}

fn matrix_bottom_row(s: &Symbols) -> Vec<LayoutKey> {
    vec![
        leg(s.ctrl).extra(),
        leg(s.meta).extra(),
        leg(s.alt).extra(),
        indicator().w(4.0).x(3.0).over(|g| ox(ow(g, 6.0), 0.0)),
        leg(s.alt).extra(),
        leg(HYPER_SHORT).extra(),
        leg(s.ctrl).extra(),
    ]
}

fn matrix(s: &Symbols) -> Vec<Vec<LayoutKey>> {
    vec![
        build_row("row1", cat(vec![vec![lp(0).extra()], keys(10, 1), vec![leg(s.backspace_short).extra()]])),
        build_row("row2", cat(vec![vec![leg("Tab").extra()], keys(10, 0), vec![lp(10).extra()]])),
        build_row("row3", cat(vec![
            vec![leg("Esc").extra()],
            keys(3, 0),
            vec![lp(3).homing(), lp(4), lp(5), lp(6).homing()],
            keys(3, 7),
            vec![lp(10).extra()],
        ])),
        build_row("row4", cat(vec![vec![leg(s.shift).extra()], keys(10, 0), vec![leg(s.enter_short).extra()]])),
        matrix_bottom_row(s),
    ]
}

fn split_matrix(s: &Symbols) -> Vec<Vec<LayoutKey>> {
    let m = matrix(s);
    let b = matrix_bottom_row(s);
    vec![
        insert_gap(6, &m[0]),
        insert_gap(6, &m[1]),
        insert_gap(6, &m[2]),
        insert_gap(6, &m[3]),
        cat(vec![b[0..3].to_vec(), vec![indicator().w(3.0).x(2.0).over(|g| ox(g, 0.0)), leg(" ").w(3.0).x(1.0)], b[4..].to_vec()]),
    ]
}

fn alice_bottom_row(s: &Symbols) -> Vec<LayoutKey> {
    vec![
        leg(s.ctrl).w(1.5).extra().x(1.0),
        leg(s.alt).w(1.5).extra().rot(10.0).x(1.0).y(0.25),
        leg(" ").w(3.0).rot(10.0).y(0.7).x(2.3).over(|g| ow(oy(ox(g, 0.0), 0.6), 2.0)),
        leg(s.meta).w(1.5).extra().rot(10.0).y(0.9),
        indicator().w(3.0).rot(-10.0).x(1.0).y(0.7).over(|g| ow(oy(ox(g, 0.65), 0.7), 2.75)),
        leg(s.alt).w(1.5).extra().rot(-10.0).y(0.3),
        leg(s.ctrl).w(1.5).extra().x(2.25),
    ]
}

fn alice_row1() -> Vec<LayoutKey> {
    build_row("row1", vec![
        leg("Esc").extra().x(0.4),
        lp(0).extra().x(0.15),
        lp(1),
        lp(2).y(-0.1),
        lp(3).rot(10.0).y(0.1),
        lp(4).rot(10.0).y(0.3),
        lp(5).rot(10.0).y(0.5),
        lp(6).rot(10.0).y(0.7),
        lp(7).rot(-10.0).y(0.6).x(0.15),
        lp(8).rot(-10.0).y(0.4),
        lp(9).rot(-10.0).y(0.2),
        lp(10).rot(-10.0),
        lp(11).y(-0.1),
        lp(12),
        leg("Backspace").w(2.0).extra(),
    ])
}

fn alice_row2(last: LayoutKey) -> Vec<LayoutKey> {
    build_row("row2", vec![
        leg("PgUp").extra().x(0.2),
        leg("Tab").w(1.5).extra().x(0.15),
        lp(0).x(0.15).over(|g| ox(g, 0.0)),
        lp(1).rot(10.0),
        lp(2).rot(10.0).y(0.2),
        lp(3).rot(10.0).y(0.4),
        lp(4).rot(10.0).y(0.6),
        lp(5).rot(-10.0).y(0.7).x(0.75),
        lp(6).rot(-10.0).y(0.5),
        lp(7).rot(-10.0).y(0.3),
        lp(8).rot(-10.0).y(0.1),
        lp(9).y(-0.1),
        lp(10),
        lp(11),
        last,
    ])
}

fn alice_row3(tail: Vec<LayoutKey>) -> Vec<LayoutKey> {
    build_row("row3", cat(vec![
        vec![
            leg("PgDn").extra(),
            leg("Caps").w(1.75).extra().x(0.15),
            lp(0).x(0.3).over(|g| ox(g, 0.0)),
            lp(1).rot(10.0).y(0.1),
            lp(2).rot(10.0).y(0.3),
            lp(3).rot(10.0).y(0.5).homing(),
            lp(4).rot(10.0).y(0.7),
            lp(5).rot(-10.0).y(0.7).x(1.15),
            lp(6).rot(-10.0).y(0.5).homing(),
            lp(7).rot(-10.0).y(0.3),
            lp(8).rot(-10.0).y(0.1),
            lp(9),
            lp(10),
        ],
        tail,
    ]))
}

fn alice(s: &Symbols) -> Vec<Vec<LayoutKey>> {
    vec![
        alice_row1(),
        alice_row2(lp(12).w(1.5).extra()),
        alice_row3(vec![leg(ENTER).w(2.25).extra()]),
        build_row("row4", vec![
            leg(s.shift).w(2.25).extra().x(1.0),
            lp(0).x(0.45).over(|g| ox(g, 0.0)),
            lp(1).rot(10.0).y(0.25),
            lp(2).rot(10.0).y(0.45),
            lp(3).rot(10.0).y(0.65),
            lp(4).rot(10.0).y(0.85),
            lp(4).rot(-10.0).y(0.8).x(0.7),
            lp(5).rot(-10.0).y(0.6),
            lp(6).rot(-10.0).y(0.4),
            lp(7).rot(-10.0).y(0.2),
            lp(8),
            lp(9),
            leg(s.shift).w(1.75).extra(),
            leg("fn").extra(),
        ]),
        alice_bottom_row(s),
    ]
}

fn alice_iso(s: &Symbols) -> Vec<Vec<LayoutKey>> {
    vec![
        alice_row1(),
        alice_row2(leg(ENTER).w(1.5).h(2.0).extra().top()),
        alice_row3(vec![lp(11)]),
        build_row("row4", vec![
            leg(s.shift).w(1.25).extra().x(1.0),
            lp(0).extra(),
            lp(1).x(0.45).over(|g| ox(g, 0.0)),
            lp(2).rot(10.0).y(0.25),
            lp(3).rot(10.0).y(0.45),
            lp(4).rot(10.0).y(0.65),
            lp(5).rot(10.0).y(0.85),
            lp(5).rot(-10.0).y(0.8).x(0.7),
            lp(6).rot(-10.0).y(0.6),
            lp(7).rot(-10.0).y(0.4),
            lp(8).rot(-10.0).y(0.2),
            lp(9),
            lp(10),
            leg(s.shift).w(1.75).extra(),
            leg("fn").extra(),
        ]),
        alice_bottom_row(s),
    ]
}

/// `keymapLayouts[style][type]`.
fn keymap_layout(style: KeymapStyle, iso: bool) -> Vec<Vec<LayoutKey>> {
    let s = symbols();
    match style {
        KeymapStyle::Staggered => if iso { staggered_iso(&s) } else { staggered_ansi(&s) },
        KeymapStyle::Split => {
            let base = if iso { staggered_iso(&s) } else { staggered_ansi(&s) };
            vec![
                insert_gap(7, &base[0]),
                insert_gap(6, &base[1]),
                insert_gap(6, &base[2]),
                insert_gap(if iso { 7 } else { 6 }, &base[3]),
                split_bottom_row(&s),
            ]
        }
        KeymapStyle::Steno => steno(),
        KeymapStyle::StenoMatrix => steno_matrix(),
        KeymapStyle::Matrix => matrix(&s),
        KeymapStyle::SplitMatrix => split_matrix(&s),
        KeymapStyle::Alice => if iso { alice_iso(&s) } else { alice(&s) },
    }
}

/// `KeyDefinition`.
#[derive(Debug, Clone, PartialEq)]
struct KeyDef {
    legends: [String; 4],
    geo: Geometry,
    indicator: bool,
    homing: bool,
    align_top: bool,
}

/// `buildLegends`.
fn build_legends(legends: Option<&[String]>) -> [String; 4] {
    let e = String::new;
    match legends {
        None => [e(), e(), e(), e()],
        Some([a]) => [a.clone(), a.clone(), e(), e()],
        Some([a, b]) => [a.clone(), b.clone(), e(), e()],
        Some([a, b, c]) => [a.clone(), b.clone(), c.clone(), e()],
        Some([a, b, c, d, ..]) => [a.clone(), b.clone(), c.clone(), d.clone()],
        Some([]) => [e(), e(), e(), e()],
    }
}

/// `convertLayoutToKeymap`.
fn convert(layout: &LayoutObject, style: KeymapStyle, show_all: bool) -> Vec<Vec<KeyDef>> {
    keymap_layout(style, layout.kind == "iso")
        .into_iter()
        .map(|row| {
            row.into_iter()
                .filter(|k| !(k.extra && !show_all))
                .map(|k| {
                    let legends = if k.indicator {
                        build_legends(Some(&[" ".to_string()]))
                    } else if let Some(l) = &k.legend {
                        // a plain string legend fills all four layers
                        if l.len() == 1 { [l[0].clone(), l[0].clone(), l[0].clone(), l[0].clone()] } else { build_legends(Some(l)) }
                    } else {
                        let found = k.pos.and_then(|(r, c)| layout.keys.get(r?)?.get(c));
                        build_legends(found.map(Vec::as_slice))
                    };
                    let mut geo = k.geo;
                    if show_all && let Some(o) = k.over {
                        geo.width = o.width.or(geo.width);
                        geo.height = o.height.or(geo.height);
                        geo.x = o.x.or(geo.x);
                        geo.y = o.y.or(geo.y);
                        geo.rotation = o.rotation.or(geo.rotation);
                    }
                    KeyDef { legends, geo, indicator: k.indicator, homing: k.homing, align_top: k.align_top }
                })
                .collect()
        })
        .collect()
}

/// `getKeymapLayout()`: `(layout to load, display name)`.
pub fn keymap_layout_name(c: &Config) -> (String, String) {
    let raw = if c.keymap_layout == "overrideSync" { c.layout.clone() } else { c.keymap_layout.clone() };
    let layout = if raw == "default" { "qwerty".to_string() } else { raw.clone() };
    (layout, raw.replace('_', " "))
}

fn is_symbol(s: &str) -> bool {
    let mut chars = s.chars();
    matches!((chars.next(), chars.next()), (Some(c), None) if !c.is_alphanumeric())
}

/// `<Keymap />`.
#[component]
pub fn Keymap() -> impl IntoView {
    let ui = use_context::<Ui>().unwrap();
    let cfg = ui.config;
    let shift = RwSignal::new(false);
    let alt = RwSignal::new(false);
    let caps = RwSignal::new(false);
    let mods = move |e: &web_sys::KeyboardEvent| {
        shift.set(e.shift_key());
        alt.set(e.alt_key());
        caps.set(e.get_modifier_state("CapsLock"));
    };
    let h1 = window_event_listener(ev::keydown, move |e| mods(&e));
    let h2 = window_event_listener(ev::keyup, move |e| mods(&e));
    on_cleanup(move || {
        h1.remove();
        h2.remove();
    });
    let mac = web_sys::window().and_then(|w| w.navigator().user_agent().ok()).is_some_and(|ua| ua.contains("Mac"));

    // (index, symbolIndex)
    let layer = move || -> (i32, Option<usize>) {
        let shifted = if mac { shift.get() || caps.get() } else { shift.get() != caps.get() };
        match cfg.with(|c| c.keymap_legend_style) {
            KeymapLegendStyle::Blank => (-1, None),
            KeymapLegendStyle::Lowercase => (0, None),
            KeymapLegendStyle::Uppercase => (1, Some(0)),
            KeymapLegendStyle::Dynamic => {
                if shift.get() && alt.get() {
                    (3, None)
                } else if alt.get() {
                    (2, None)
                } else {
                    (if shifted { 1 } else { 0 }, Some(if shift.get() { 1 } else { 0 }))
                }
            }
        }
    };

    let keyboard = Memo::new(move |_| {
        let layout = ui.keymap_layout.get()?;
        let (style, keys) = cfg.with(|c| (c.keymap_style, c.keymap_keys));
        let show_all = keys == KeymapKeys::Full || layout.matrix_show_right_column;
        Some((convert(&layout, style, show_all), layout.keymap_show_top_row))
    });
    let show_first_row = move |top_row: bool| {
        cfg.with(|c| {
            (ui.words_have_numbers.get() && c.keymap_mode == KeymapMode::Next)
                || c.keymap_keys == KeymapKeys::Full
                || c.keymap_keys == KeymapKeys::MinimalNumrow
                || (c.keymap_keys == KeymapKeys::Minimal && top_row)
        })
    };
    let zoom = move || {
        let s = cfg.with(|c| c.keymap_size);
        let z = |m: f64| engine::format::js_number_to_string(s.min(m));
        format!(
            "--kb-zoom-xxs: {}; --kb-zoom-xs: {}; --kb-zoom-sm: {}; --kb-zoom-md: {}; --kb-zoom-lg: {}; --kb-zoom-xl: {}; --kb-zoom-2xl: {};",
            z(0.5), z(0.7), z(1.0), z(1.3), z(1.7), z(2.2), z(2.9)
        )
    };
    let cl = StoredValue::new(use_context::<crate::app::CommandLineOpener>());

    view! {
        <Show when=move || cfg.with(|c| c.keymap_mode != KeymapMode::Off)>
            <div data-ui-element="keymap" class="keymap">
                {move || match keyboard.get() {
                    None => view! { <div>"Loading..."</div> }.into_any(),
                    Some((rows, top_row)) => view! {
                        <div class="keymapZoom" style=zoom>
                            {rows.into_iter().enumerate().map(|(n, row)| {
                                view! {
                                    <div class="keymapRow" class:hidden=move || n == 0 && !show_first_row(top_row)>
                                        {row.into_iter().map(|key| key_view(ui, key, layer, cl.get_value())).collect_view()}
                                    </div>
                                }
                            }).collect_view()}
                        </div>
                    }.into_any(),
                }}
            </div>
        </Show>
    }
}

fn key_view(
    ui: Ui,
    key: KeyDef,
    layer: impl Fn() -> (i32, Option<usize>) + Copy + Send + Sync + 'static,
    cl: Option<crate::app::CommandLineOpener>,
) -> impl IntoView {
    let cfg = ui.config;
    let legends = key.legends.clone();
    let label = {
        let legends = legends.clone();
        move || {
            let (index, symbol_index) = layer();
            if index < 0 {
                return String::new();
            }
            let mut label = legends[index as usize].clone();
            if let Some(si) = symbol_index
                && (is_symbol(&legends[index as usize]) || is_symbol(&legends[si]))
            {
                label = legends[si].clone();
            }
            label
        }
    };
    let steno = move || cfg.with(|c| matches!(c.keymap_style, KeymapStyle::Steno | KeymapStyle::StenoMatrix));
    let is_next = {
        let legends = legends.clone();
        move || {
            cfg.with(|c| c.keymap_mode == KeymapMode::Next)
                && !steno()
                && ui.keymap_highlight.with(|h| h.as_ref().is_some_and(|h| legends.iter().any(|l| l == h)))
        }
    };
    // react mode: the pressed key flashes main (or error) and fades back
    let flash = {
        let legends = legends.clone();
        move || -> Option<(u32, bool)> {
            if steno() || cfg.with(|c| c.keymap_mode != KeymapMode::React) {
                return None;
            }
            ui.keymap_flash.with(|f| legends.iter().find_map(|l| f.get(l).copied()))
        }
    };
    let animation = {
        let flash = flash.clone();
        move || match flash() {
            Some((tick, correct)) if tick > 0 => {
                let correct = correct || cfg.with(|c| c.blind_mode);
                format!("keyFlash{}{} 250ms ease-out", if correct { "" } else { "Error" }, tick % 2)
            }
            _ => String::new(),
        }
    };
    let g = key.geo;
    let style = format!(
        "height: {}rem; width: {}rem; margin-left: {}rem; margin-top: {}rem;{}",
        engine::format::js_number_to_string(g.height.unwrap_or(1.0) * 2.0),
        engine::format::js_number_to_string(g.width.unwrap_or(1.0) * 2.0),
        engine::format::js_number_to_string(g.x.unwrap_or(0.0) * 2.0),
        engine::format::js_number_to_string(g.y.unwrap_or(0.0) * 2.0),
        g.rotation.map(|r| format!(" transform: rotate({}deg);", engine::format::js_number_to_string(r))).unwrap_or_default()
    );
    let small = {
        let label = label.clone();
        move || label().chars().count() >= 2
    };
    let indicator = key.indicator;
    let homing = key.homing;
    view! {
        <div class="keymapKey"
            class:top=key.align_top
            class:textEmXs=small
            class:next=is_next
            style=style
            style:animation=animation
        >
            {move || if indicator && cfg.with(|c| c.keymap_legend_style != KeymapLegendStyle::Blank) {
                let cl = cl.clone();
                view! {
                    <button type="button" tabindex="-1" class="textButton layoutIndicator"
                        on:click=move |_| if let Some(cl) = &cl { (cl.0)("keymapLayout") }>
                        {move || cfg.with(|c| keymap_layout_name(c).1)}
                    </button>
                }.into_any()
            } else {
                view! {
                    {label.clone()}
                    {homing.then(|| view! { <div class="homing"></div> })}
                }.into_any()
            }}
        </div>
    }
}
