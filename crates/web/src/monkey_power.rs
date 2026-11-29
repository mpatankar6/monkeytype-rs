//! Port of `elements/monkey-power.ts`: sparks from the caret on every typed
//! character, and (levels 3 and 4) the page shaking.

use std::cell::RefCell;

use engine::config::MonkeyPowerLevel;
use wasm_bindgen::{closure::Closure, JsCast};
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, HtmlElement};

const GRAVITY: f64 = 1000.0;
const DRAG: f64 = 0.05;
const PARTICLE_SIZE: f64 = 4.0;
const PARTICLE_FADE: f64 = 0.6;
const PARTICLE_INIT_VEL: f64 = 1500.0;
const PARTICLE_BOUNCE_MOD: f64 = 0.3;
const PARTICLE_CREATE_COUNT: (f64, f64) = (6.0, 3.0);
const SHAKE_AMOUNT: f64 = 10.0;

struct Particle {
    x: f64,
    y: f64,
    color: String,
    alpha: f64,
    prev: (f64, f64),
    vel: (f64, f64),
}

#[derive(Default)]
struct Ctx {
    particles: Vec<Particle>,
    canvas: Option<(HtmlCanvasElement, CanvasRenderingContext2d)>,
    rendering: bool,
    last_frame: f64,
    reset_timeout: Option<i32>,
    /// `requestDebouncedAnimationFrame`: the latest call's arguments.
    pending: Option<(bool, bool, MonkeyPowerLevel, bool)>,
}

thread_local! {
    static CTX: RefCell<Ctx> = RefCell::new(Ctx::default());
}

fn rand() -> f64 {
    js_sys::Math::random()
}

fn now() -> f64 {
    js_sys::Date::now()
}

fn set_timeout(ms: i32, f: impl FnOnce() + 'static) -> Option<i32> {
    let cb = Closure::once_into_js(f);
    web_sys::window()?.set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), ms).ok()
}

fn style(el: &HtmlElement, props: &[(&str, &str)]) {
    let s = el.style();
    for (k, v) in props {
        let _ = s.set_property(k, v);
    }
}

fn body() -> Option<HtmlElement> {
    web_sys::window()?.document()?.body()
}

fn html() -> Option<HtmlElement> {
    web_sys::window()?.document()?.document_element()?.dyn_into().ok()
}

/// `init()`: the full-window canvas, kept at the window's size.
pub fn init() {
    let Some(window) = web_sys::window() else { return };
    let Some(doc) = window.document() else { return };
    let Some(canvas) = doc.create_element("canvas").ok().and_then(|c| c.dyn_into::<HtmlCanvasElement>().ok()) else { return };
    let _ = canvas.set_attribute("style", "position:fixed;top:0;left:0;pointer-events:none;z-index:999999");
    let size = |c: &HtmlCanvasElement| {
        let w = web_sys::window();
        let px = |v: Option<wasm_bindgen::JsValue>| v.and_then(|v| v.as_f64()).unwrap_or(0.0) as u32;
        c.set_height(px(w.as_ref().and_then(|w| w.inner_height().ok())));
        c.set_width(px(w.as_ref().and_then(|w| w.inner_width().ok())));
    };
    size(&canvas);
    let resized = canvas.clone();
    let on_resize = Closure::<dyn Fn()>::new(move || size(&resized));
    let _ = window.add_event_listener_with_callback("resize", on_resize.as_ref().unchecked_ref());
    on_resize.forget();
    if let Some(b) = doc.body() {
        let _ = b.append_child(&canvas);
    }
    let Some(context) = canvas.get_context("2d").ok().flatten().and_then(|c| c.dyn_into::<CanvasRenderingContext2d>().ok()) else { return };
    CTX.with(|c| c.borrow_mut().canvas = Some((canvas, context)));
}

fn update_particle(p: &mut Particle, dt: f64, w: f64, h: f64) {
    p.prev = (p.x, p.y);
    p.x += p.vel.0 * dt;
    p.y += p.vel.1 * dt;
    if p.x > w {
        p.vel.0 *= -PARTICLE_BOUNCE_MOD;
        p.x = w - (p.x - w) * PARTICLE_BOUNCE_MOD;
    } else if p.x < 0.0 {
        p.vel.0 *= -PARTICLE_BOUNCE_MOD;
        p.x *= -PARTICLE_BOUNCE_MOD;
    }
    if p.y > h {
        p.vel.1 *= -PARTICLE_BOUNCE_MOD;
        p.y = h - (p.y - h) * PARTICLE_BOUNCE_MOD;
    } else if p.y < 0.0 {
        p.vel.1 *= -1.0;
        p.y *= -1.0;
    }
    p.vel.1 += GRAVITY * dt;
    p.vel.0 *= 1.0 - DRAG * dt;
    p.alpha *= 1.0 - PARTICLE_FADE * dt;
}

fn render() {
    let again = CTX.with(|c| {
        let mut c = c.borrow_mut();
        let Some((canvas, cx)) = c.canvas.clone() else { return false };
        c.rendering = true;
        let time = now();
        let dt = (time - c.last_frame) / 1000.0;
        c.last_frame = time;
        let (w, h) = (canvas.width() as f64, canvas.height() as f64);
        cx.clear_rect(0.0, 0.0, w, h);
        let particles = std::mem::take(&mut c.particles);
        let mut keep = Vec::with_capacity(particles.len());
        for mut p in particles {
            if p.alpha < 0.1 {
                continue;
            }
            update_particle(&mut p, dt, w, h);
            cx.set_global_alpha(p.alpha);
            cx.set_stroke_style_str(&p.color);
            cx.set_line_width(PARTICLE_SIZE);
            cx.begin_path();
            cx.move_to(p.prev.0.round(), p.prev.1.round());
            cx.line_to(p.x.round(), p.y.round());
            cx.stroke();
            keep.push(p);
        }
        c.particles = keep;
        if c.particles.is_empty() {
            cx.clear_rect(0.0, 0.0, w, h);
            c.rendering = false;
            false
        } else {
            true
        }
    });
    if again {
        request_frame(render);
    }
}

fn request_frame(f: impl FnOnce() + 'static) {
    let cb = Closure::once_into_js(f);
    if let Some(w) = web_sys::window() {
        let _ = w.request_animation_frame(cb.unchecked_ref());
    }
}

/// `reset(immediate)`: the page settles back.
pub fn reset(immediate: bool) {
    // upstream drops the timeout before clearing it, so the pending reset still runs
    if CTX.with(|c| c.borrow_mut().reset_timeout.take()).is_none() {
        return;
    }
    if let Some(b) = body() {
        style(&b, &[("transition", "all .25s, transform 0.8s"), ("transform", "translate(0,0)")]);
    }
    set_timeout(if immediate { 0 } else { 1000 }, || {
        if let Some(b) = body() {
            style(&b, &[("transition", "all .25s, transform .05s")]);
        }
        if let Some(h) = html() {
            style(&h, &[("overflow", "inherit"), ("overflow-y", "scroll")]);
        }
    });
}

/// `randomColor()`: each channel in hex, unpadded.
fn random_color() -> String {
    color_from(rand(), rand(), rand())
}

fn color_from(r: f64, g: f64, b: f64) -> String {
    let c = |v: f64| format!("{:x}", (v * 256.0).floor() as u32);
    format!("#{}{}{}", c(r), c(g), c(b))
}

fn css_var(name: &str) -> String {
    let Some(b) = body() else { return String::new() };
    web_sys::window()
        .and_then(|w| w.get_computed_style(&b).ok().flatten())
        .and_then(|s| s.get_property_value(name).ok())
        .map(|v| v.trim().to_string())
        .unwrap_or_default()
}

/// `addPower(good, extra)`, once per animation frame (the latest call wins).
pub fn add_power(good: bool, extra: bool, level: MonkeyPowerLevel, blind: bool, slow_timer: bool) {
    if level == MonkeyPowerLevel::Off || slow_timer {
        return;
    }
    let scheduled = CTX.with(|c| c.borrow_mut().pending.replace((good, extra, level, blind)).is_some());
    if !scheduled {
        request_frame(run_power);
    }
}

fn run_power() {
    let Some((good, extra, level, blind)) = CTX.with(|c| c.borrow_mut().pending.take()) else { return };
    let good = good || blind;
    // shake
    if matches!(level, MonkeyPowerLevel::L3 | MonkeyPowerLevel::L4) {
        if let Some(h) = html() {
            style(&h, &[("overflow", "hidden")]);
        }
        let shake = || (SHAKE_AMOUNT - rand() * SHAKE_AMOUNT).round();
        if let Some(b) = body() {
            style(&b, &[("transform", &format!("translate({}px, {}px)", shake(), shake()))]);
        }
        if let Some(t) = CTX.with(|c| c.borrow_mut().reset_timeout.take())
            && let Some(w) = web_sys::window()
        {
            w.clear_timeout_with_handle(t);
        }
        let t = set_timeout(2000, || reset(false));
        CTX.with(|c| c.borrow_mut().reset_timeout = t);
    }
    // sparks from the caret
    let doc = web_sys::window().and_then(|w| w.document());
    let caret = doc.and_then(|d| d.get_element_by_id("caret")).and_then(|e| e.dyn_into::<HtmlElement>().ok());
    let (x, y) = caret
        .map(|c| {
            let r = c.get_bounding_client_rect();
            (r.left(), r.top() + c.offset_height() as f64 / 2.0)
        })
        .unwrap_or((0.0, 0.0));
    let count = ((PARTICLE_CREATE_COUNT.0 + rand() * PARTICLE_CREATE_COUNT.1) * if extra { 2.0 } else { 1.0 }).round() as usize;
    let random = matches!(level, MonkeyPowerLevel::L2 | MonkeyPowerLevel::L4);
    let themed = if good { css_var("--caret-color") } else { css_var("--error-color") };
    CTX.with(|c| {
        let mut c = c.borrow_mut();
        for _ in 0..count {
            let color = if random { random_color() } else { themed.clone() };
            c.particles.push(Particle {
                x,
                y,
                color,
                alpha: 1.0,
                prev: (x, y),
                vel: (
                    PARTICLE_INIT_VEL - rand() * PARTICLE_INIT_VEL * 2.0,
                    PARTICLE_INIT_VEL - rand() * PARTICLE_INIT_VEL * 2.0,
                ),
            });
        }
    });
    // startRender
    let start = CTX.with(|c| {
        let mut c = c.borrow_mut();
        if c.rendering {
            return false;
        }
        c.last_frame = now();
        true
    });
    if start {
        render();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn particle(x: f64, y: f64, vel: (f64, f64)) -> Particle {
        Particle { x, y, color: String::new(), alpha: 1.0, prev: (x, y), vel }
    }

    #[test]
    fn random_colors_are_unpadded_hex() {
        assert_eq!(color_from(0.0, 0.0, 0.0), "#000");
        assert_eq!(color_from(0.999, 0.5, 0.05), "#ff80c");
    }

    #[test]
    fn particles_fall_drag_and_fade() {
        let mut p = particle(100.0, 100.0, (100.0, 0.0));
        update_particle(&mut p, 0.1, 1000.0, 1000.0);
        assert_eq!(p.prev, (100.0, 100.0));
        assert_eq!((p.x, p.y), (110.0, 100.0));
        assert_eq!(p.vel.1, GRAVITY * 0.1);
        assert!((p.vel.0 - 100.0 * (1.0 - DRAG * 0.1)).abs() < 1e-9);
        assert!((p.alpha - (1.0 - PARTICLE_FADE * 0.1)).abs() < 1e-9);
    }

    #[test]
    fn walls_and_floor_absorb_but_the_ceiling_does_not() {
        // right wall: reflected, slowed to 30%
        let mut p = particle(990.0, 500.0, (200.0, 0.0));
        update_particle(&mut p, 0.1, 1000.0, 1000.0);
        assert_eq!(p.x, 1000.0 - 10.0 * PARTICLE_BOUNCE_MOD);
        assert_eq!(p.vel.0, -200.0 * PARTICLE_BOUNCE_MOD * (1.0 - DRAG * 0.1));
        // ceiling: a full bounce
        let mut p = particle(500.0, 5.0, (0.0, -100.0));
        update_particle(&mut p, 0.1, 1000.0, 1000.0);
        assert_eq!(p.y, 5.0);
        assert_eq!(p.vel.1, 100.0 + GRAVITY * 0.1);
        // floor: slowed like the walls
        let mut p = particle(500.0, 995.0, (0.0, 100.0));
        update_particle(&mut p, 0.1, 1000.0, 1000.0);
        assert_eq!(p.y, 1000.0 - 5.0 * PARTICLE_BOUNCE_MOD);
        assert_eq!(p.vel.1, -100.0 * PARTICLE_BOUNCE_MOD + GRAVITY * 0.1);
    }
}
