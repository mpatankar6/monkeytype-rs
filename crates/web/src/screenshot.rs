//! Port of `test/screenshot.ts` and `utils/screenshot.ts`. Upstream renders
//! the page with the `modern-screenshot` package; this does the same thing
//! natively: clone the element with its computed styles inlined (and the
//! `::before`/`::after` boxes Font Awesome draws with), embed the fonts it
//! uses, draw the SVG `foreignObject` onto a canvas, and crop with padding.

use std::collections::HashSet;

use js_sys::{Array, Promise, Reflect};
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    Blob, CanvasRenderingContext2d, CssFontFaceRule, CssStyleSheet, Element, HtmlCanvasElement, HtmlElement, HtmlImageElement,
};

fn window() -> web_sys::Window {
    web_sys::window().expect("window")
}

fn document() -> web_sys::Document {
    window().document().expect("document")
}

/// Every computed property as an inline `style` value.
fn computed_css(style: &web_sys::CssStyleDeclaration) -> String {
    let mut out = String::new();
    for i in 0..style.length() {
        let name = style.item(i);
        if let Ok(value) = style.get_property_value(&name)
            && !value.is_empty()
        {
            out.push_str(&name);
            out.push(':');
            out.push_str(&value);
            out.push(';');
        }
    }
    out
}

/// Copies computed styles from `src` onto `dst` (same shape), drops hidden
/// elements, and collects pseudo element rules and font families.
fn inline_styles(src: &Element, dst: &Element, pseudo_css: &mut String, families: &mut HashSet<String>, counter: &mut u32) {
    let win = window();
    if let Ok(Some(style)) = win.get_computed_style(src) {
        if let Ok(family) = style.get_property_value("font-family") {
            for f in family.split(',') {
                families.insert(f.trim().trim_matches('"').trim_matches('\'').to_string());
            }
        }
        let _ = dst.set_attribute("style", &computed_css(&style));
        for pseudo in ["::before", "::after"] {
            if let Ok(Some(ps)) = win.get_computed_style_with_pseudo_elt(src, pseudo) {
                let content = ps.get_property_value("content").unwrap_or_default();
                if !content.is_empty() && content != "none" && content != "normal" {
                    *counter += 1;
                    let class = format!("mtss{counter}");
                    let _ = dst.class_list().add_1(&class);
                    if let Ok(family) = ps.get_property_value("font-family") {
                        for f in family.split(',') {
                            families.insert(f.trim().trim_matches('"').trim_matches('\'').to_string());
                        }
                    }
                    pseudo_css.push_str(&format!(".{class}{pseudo}{{{}}}", computed_css(&ps)));
                }
            }
        }
    }
    let src_children = src.children();
    let dst_children = dst.children();
    // walk backwards so removing hidden clones keeps the indexes in step
    for i in (0..src_children.length()).rev() {
        let (Some(s), Some(d)) = (src_children.item(i), dst_children.item(i)) else { continue };
        let hidden = s.class_list().contains("hidden")
            || win.get_computed_style(&s).ok().flatten().and_then(|cs| cs.get_property_value("display").ok()).as_deref() == Some("none");
        if hidden {
            d.remove();
        } else {
            inline_styles(&s, &d, pseudo_css, families, counter);
        }
    }
}

async fn fetch_data_url(url: &str) -> Option<String> {
    let resp: web_sys::Response = JsFuture::from(window().fetch_with_str(url)).await.ok()?.dyn_into().ok()?;
    if !resp.ok() {
        return None;
    }
    let buf = JsFuture::from(resp.array_buffer().ok()?).await.ok()?;
    let bytes = js_sys::Uint8Array::new(&buf).to_vec();
    let mime = if url.ends_with(".woff2") { "font/woff2" } else if url.ends_with(".woff") { "font/woff" } else { "application/octet-stream" };
    Some(format!("data:{mime};base64,{}", base64(&bytes)))
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// The `@font-face` rules for the families in use, with their files inlined.
async fn embedded_fonts(families: &HashSet<String>) -> String {
    let mut css = String::new();
    let sheets = document().style_sheets();
    for i in 0..sheets.length() {
        let Some(sheet) = sheets.item(i).and_then(|s| s.dyn_into::<CssStyleSheet>().ok()) else { continue };
        let base = sheet.href().ok().flatten().unwrap_or_else(|| document().url().unwrap_or_default());
        let Ok(rules) = sheet.css_rules() else { continue };
        for j in 0..rules.length() {
            let Some(rule) = rules.item(j).and_then(|r| r.dyn_into::<CssFontFaceRule>().ok()) else { continue };
            let style = rule.style();
            let family = style.get_property_value("font-family").unwrap_or_default();
            let family = family.trim().trim_matches('"').trim_matches('\'').to_string();
            if !families.contains(&family) {
                continue;
            }
            let src = style.get_property_value("src").unwrap_or_default();
            // the first url(...) in src
            let Some(start) = src.find("url(") else { continue };
            let rest = &src[start + 4..];
            let Some(end) = rest.find(')') else { continue };
            let raw = rest[..end].trim().trim_matches('"').trim_matches('\'');
            let Ok(url) = web_sys::Url::new_with_base(raw, &base) else { continue };
            let Some(data) = fetch_data_url(&url.href()).await else { continue };
            let weight = style.get_property_value("font-weight").unwrap_or_default();
            let font_style = style.get_property_value("font-style").unwrap_or_default();
            css.push_str(&format!(
                "@font-face{{font-family:\"{family}\";src:url({data});font-weight:{};font-style:{};}}",
                if weight.is_empty() { "normal".into() } else { weight },
                if font_style.is_empty() { "normal".into() } else { font_style },
            ));
        }
    }
    css
}

async fn load_image(src: &str) -> Result<HtmlImageElement, String> {
    let img = HtmlImageElement::new().map_err(|_| "image")?;
    let promise = Promise::new(&mut |resolve, reject| {
        img.set_onload(Some(&resolve));
        img.set_onerror(Some(&reject));
    });
    img.set_src(src);
    JsFuture::from(promise).await.map_err(|_| "Error creating screenshot canvas".to_string())?;
    Ok(img)
}

/// `captureElement(src, padding)`: the element as a PNG blob.
pub async fn capture(target: &HtmlElement, padding: f64) -> Result<Blob, String> {
    let rect = target.get_bounding_client_rect();
    let (w, h) = (rect.width().ceil(), rect.height().ceil());
    let clone: Element = target.clone_node_with_deep(true).map_err(|_| "clone")?.unchecked_into();
    let mut pseudo_css = String::new();
    let mut families = HashSet::new();
    let mut counter = 0;
    inline_styles(target, &clone, &mut pseudo_css, &mut families, &mut counter);
    let _ = clone.set_attribute(
        "style",
        &format!("{}margin:0;width:{w}px;height:{h}px;", clone.get_attribute("style").unwrap_or_default()),
    );
    let fonts = embedded_fonts(&families).await;
    let xhtml = web_sys::XmlSerializer::new().map_err(|_| "serializer")?.serialize_to_string(&clone).map_err(|_| "serialize")?;
    let style = format!("{fonts}{pseudo_css}").replace('&', "&amp;").replace('<', "&lt;");
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\"><foreignObject x=\"0\" y=\"0\" width=\"100%\" height=\"100%\"><div xmlns=\"http://www.w3.org/1999/xhtml\"><style>{style}</style>{xhtml}</div></foreignObject></svg>"
    );
    let data_url = format!("data:image/svg+xml;charset=utf-8,{}", String::from(js_sys::encode_uri_component(&svg)));
    let img = load_image(&data_url).await?;

    let dpr = window().device_pixel_ratio().max(1.0);
    let canvas: HtmlCanvasElement = document().create_element("canvas").map_err(|_| "canvas")?.unchecked_into();
    canvas.set_width(((w + padding * 2.0) * dpr).round() as u32);
    canvas.set_height(((h + padding * 2.0) * dpr).round() as u32);
    let ctx: CanvasRenderingContext2d = canvas
        .get_context("2d")
        .ok()
        .flatten()
        .ok_or("Failed to get canvas context for screenshot")?
        .unchecked_into();
    ctx.set_image_smoothing_enabled(true);
    let _ = ctx.scale(dpr, dpr);
    // backgroundColor: the theme's bg
    let bg = document()
        .document_element()
        .and_then(|e| window().get_computed_style(&e).ok().flatten())
        .and_then(|s| s.get_property_value("--bg-color").ok())
        .unwrap_or_else(|| "#323437".into());
    ctx.set_fill_style_str(bg.trim());
    ctx.fill_rect(0.0, 0.0, w + padding * 2.0, h + padding * 2.0);
    // a local custom background sits behind the result
    if let Some(bg_img) = document().query_selector(".customBackground img").ok().flatten().and_then(|e| e.dyn_into::<HtmlImageElement>().ok())
        && bg_img.src().starts_with("data:")
    {
        let r = bg_img.get_bounding_client_rect();
        let opacity = window().get_computed_style(&bg_img).ok().flatten().and_then(|s| s.get_property_value("opacity").ok()).and_then(|o| o.parse::<f64>().ok()).unwrap_or(1.0);
        ctx.set_global_alpha(opacity);
        let _ = ctx.draw_image_with_html_image_element_and_dw_and_dh(&bg_img, r.left() - rect.left() + padding, r.top() - rect.top() + padding, r.width(), r.height());
        ctx.set_global_alpha(1.0);
    }
    ctx.draw_image_with_html_image_element_and_dw_and_dh(&img, padding, padding, w, h).map_err(|_| "Error creating screenshot canvas")?;

    let promise = Promise::new(&mut |resolve, _reject| {
        let cb = Closure::once_into_js(move |blob: JsValue| {
            let _ = resolve.call1(&JsValue::NULL, &blob);
        });
        let _ = canvas.to_blob_with_type(cb.unchecked_ref(), "image/png");
    });
    let blob = JsFuture::from(promise).await.map_err(|_| "blob")?;
    blob.dyn_into::<Blob>().map_err(|_| "Failed to generate image data (blob is null)".to_string())
}

/// `copyImageToClipboard`: falls back to opening the image in a new tab.
pub async fn copy_to_clipboard(blob: &Blob) -> Result<(), String> {
    let attempt = async {
        let ctor = Reflect::get(&window(), &"ClipboardItem".into()).map_err(|_| ())?;
        let record = js_sys::Object::new();
        Reflect::set(&record, &blob.type_().into(), blob).map_err(|_| ())?;
        let item = Reflect::construct(ctor.unchecked_ref::<js_sys::Function>(), &Array::of1(&record)).map_err(|_| ())?;
        let clipboard = window().navigator().clipboard();
        let write = Reflect::get(&clipboard, &"write".into()).map_err(|_| ())?;
        let promise: Promise = write.unchecked_ref::<js_sys::Function>().call1(&clipboard, &Array::of1(&item)).map_err(|_| ())?.unchecked_into();
        JsFuture::from(promise).await.map_err(|_| ())
    };
    if attempt.await.is_ok() {
        return Ok(());
    }
    let url = web_sys::Url::create_object_url_with_blob(blob).map_err(|_| "Failed to open screenshot in new tab")?;
    let _ = window().open_with_url(&url);
    Err("Could not copy screenshot to clipboard. Opening in new tab instead (make sure popups are allowed)".into())
}

/// `download({ data, filename })`.
pub fn download(blob: &Blob, filename: &str) -> Result<(), String> {
    let url = web_sys::Url::create_object_url_with_blob(blob).map_err(|_| "url")?;
    let a: web_sys::HtmlAnchorElement = document().create_element("a").map_err(|_| "a")?.unchecked_into();
    a.set_href(&url);
    a.set_download(filename);
    let body = document().body().ok_or("body")?;
    let _ = body.append_child(&a);
    a.click();
    a.remove();
    let _ = web_sys::Url::revoke_object_url(&url);
    Ok(())
}
