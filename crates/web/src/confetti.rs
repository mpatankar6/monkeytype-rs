//! Port of `elements/confetti.ts` and the parts of the `canvas-confetti`
//! package it uses (the default options, squares and circles, one shared
//! full-window canvas, 60 frames per second).

use std::cell::RefCell;
use std::f64::consts::PI;

use wasm_bindgen::{closure::Closure, JsCast};
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement};

struct Fetti {
    x: f64,
    y: f64,
    wobble: f64,
    wobble_speed: f64,
    velocity: f64,
    angle_2d: f64,
    tilt_angle: f64,
    color: (u8, u8, u8),
    circle: bool,
    tick: f64,
    total_ticks: f64,
    decay: f64,
    random: f64,
    tilt_sin: f64,
    tilt_cos: f64,
    wobble_x: f64,
    wobble_y: f64,
    gravity: f64,
}

struct State {
    canvas: HtmlCanvasElement,
    ctx: CanvasRenderingContext2d,
    fettis: Vec<Fetti>,
    running: bool,
    last_frame: f64,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn rand() -> f64 {
    js_sys::Math::random()
}

/// `hexToRgb` of canvas-confetti.
fn hex_to_rgb(s: &str) -> (u8, u8, u8) {
    let mut v: String = s.trim().trim_start_matches('#').chars().filter(char::is_ascii_hexdigit).collect();
    if v.len() < 6 {
        v = v.chars().flat_map(|c| [c, c]).collect();
    }
    let p = |i: usize| v.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).unwrap_or(0);
    (p(0), p(2), p(4))
}

/// One `confetti({ particleCount, angle, spread, origin: { x }, colors })` call,
/// with the defaults for the rest (y 0.5, startVelocity 45, decay 0.9,
/// gravity 1, ticks 200, square and circle shapes).
fn fire(state: &mut State, count: usize, angle: f64, spread: f64, origin_x: f64, colors: &[(u8, u8, u8)]) {
    let (w, h) = (state.canvas.width() as f64, state.canvas.height() as f64);
    let (start_x, start_y) = (w * origin_x, h * 0.5);
    let rad_angle = angle * (PI / 180.0);
    let rad_spread = spread * (PI / 180.0);
    let start_velocity = 45.0;
    for i in 0..count {
        state.fettis.push(Fetti {
            x: start_x,
            y: start_y,
            wobble: rand() * 10.0,
            wobble_speed: (rand() * 0.1 + 0.05).min(0.11),
            velocity: start_velocity * 0.5 + rand() * start_velocity,
            angle_2d: -rad_angle + (0.5 * rad_spread - rand() * rad_spread),
            tilt_angle: (rand() * 0.5 + 0.25) * PI,
            color: colors[i % colors.len().max(1)],
            circle: rand() < 0.5,
            tick: 0.0,
            total_ticks: 200.0,
            decay: 0.9,
            random: rand() + 2.0,
            tilt_sin: 0.0,
            tilt_cos: 0.0,
            wobble_x: 0.0,
            wobble_y: 0.0,
            gravity: 3.0,
        });
    }
}

/// `updateFetti`: moves and draws one, false once it's done.
fn update(ctx: &CanvasRenderingContext2d, f: &mut Fetti) -> bool {
    f.x += f.angle_2d.cos() * f.velocity;
    f.y += f.angle_2d.sin() * f.velocity + f.gravity;
    f.velocity *= f.decay;
    f.wobble += f.wobble_speed;
    f.wobble_x = f.x + 10.0 * f.wobble.cos();
    f.wobble_y = f.y + 10.0 * f.wobble.sin();
    f.tilt_angle += 0.1;
    f.tilt_sin = f.tilt_angle.sin();
    f.tilt_cos = f.tilt_angle.cos();
    f.random = rand() + 2.0;
    let progress = f.tick / f.total_ticks;
    f.tick += 1.0;
    let x1 = f.x + f.random * f.tilt_cos;
    let y1 = f.y + f.random * f.tilt_sin;
    let x2 = f.wobble_x + f.random * f.tilt_cos;
    let y2 = f.wobble_y + f.random * f.tilt_sin;
    let (r, g, b) = f.color;
    ctx.set_fill_style_str(&format!("rgba({r}, {g}, {b}, {})", 1.0 - progress));
    ctx.begin_path();
    if f.circle {
        let _ = ctx.ellipse(f.x, f.y, (x2 - x1).abs() * 0.6, (y2 - y1).abs() * 0.6, PI / 10.0 * f.wobble, 0.0, 2.0 * PI);
    } else {
        ctx.move_to(f.x.floor(), f.y.floor());
        ctx.line_to(f.wobble_x.floor(), y1.floor());
        ctx.line_to(x2.floor(), y2.floor());
        ctx.line_to(x1.floor(), f.wobble_y.floor());
    }
    ctx.close_path();
    ctx.fill();
    f.tick < f.total_ticks
}

fn frame(now: f64) {
    let again = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let Some(st) = s.as_mut() else { return false };
        // 60 frames per second, whatever the display's rate
        if now - st.last_frame < 1000.0 / 60.0 - 1.0 {
            return true;
        }
        st.last_frame = now;
        let (w, h) = (st.canvas.width() as f64, st.canvas.height() as f64);
        st.ctx.clear_rect(0.0, 0.0, w, h);
        let ctx = st.ctx.clone();
        st.fettis.retain_mut(|f| update(&ctx, f));
        if st.fettis.is_empty() {
            st.running = false;
            st.canvas.remove();
            *s = None;
            return false;
        }
        true
    });
    if again {
        request_frame();
    }
}

fn request_frame() {
    let cb = Closure::once_into_js(frame);
    if let Some(w) = web_sys::window() {
        let _ = w.request_animation_frame(cb.unchecked_ref());
    }
}

fn with_state(f: impl FnOnce(&mut State)) {
    let Some(window) = web_sys::window() else { return };
    let Some(doc) = window.document() else { return };
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.is_none() {
            let Some(canvas) = doc.create_element("canvas").ok().and_then(|c| c.dyn_into::<HtmlCanvasElement>().ok()) else { return };
            let _ = canvas.set_attribute("style", "position: fixed; top: 0px; left: 0px; pointer-events: none; z-index: 100; width: 100%; height: 100%;");
            if let Some(body) = doc.body() {
                let _ = body.append_child(&canvas);
            }
            let Some(ctx) = canvas.get_context("2d").ok().flatten().and_then(|c| c.dyn_into::<CanvasRenderingContext2d>().ok()) else { return };
            *s = Some(State { canvas, ctx, fettis: Vec::new(), running: false, last_frame: 0.0 });
        }
        let Some(st) = s.as_mut() else { return };
        // setCanvasWindowSize
        let px = |v: Result<wasm_bindgen::JsValue, _>| v.ok().and_then(|v| v.as_f64()).unwrap_or(0.0) as u32;
        st.canvas.set_width(px(window.inner_width()));
        st.canvas.set_height(px(window.inner_height()));
        f(st);
        if !st.running {
            st.running = true;
            request_frame();
        }
    });
}

/// `showConfetti()`: a short burst from both sides in the theme's colors.
/// `slow_timer` is `isSlowTimer()`.
pub fn show(slow_timer: bool) {
    if slow_timer {
        return;
    }
    let Some(window) = web_sys::window() else { return };
    let Some(body) = window.document().and_then(|d| d.body()) else { return };
    let Ok(Some(style)) = window.get_computed_style(&body) else { return };
    let colors: Vec<_> = ["--main-color", "--text-color", "--sub-color"]
        .iter()
        .map(|v| hex_to_rgb(&style.get_property_value(v).unwrap_or_default()))
        .collect();
    let until = js_sys::Date::now() + 125.0;
    burst(colors, until);
}

fn burst(colors: Vec<(u8, u8, u8)>, until: f64) {
    with_state(|st| {
        fire(st, 5, 60.0, 75.0, 0.0, &colors);
        fire(st, 5, 120.0, 75.0, 1.0, &colors);
    });
    if js_sys::Date::now() < until {
        let cb = Closure::once_into_js(move || burst(colors, until));
        if let Some(w) = web_sys::window() {
            let _ = w.request_animation_frame(cb.unchecked_ref());
        }
    }
}
