//! Port of `controllers/sound-controller.ts` and `constants/sounds.ts`, using
//! the Web Audio API in place of Howler.

use std::{cell::RefCell, collections::HashMap};

use engine::config::{PlaySoundOnClick, PlaySoundOnError};
use wasm_bindgen::{prelude::*, JsCast};
use web_sys::{AudioBuffer, AudioContext, OscillatorType};

/// `soundsConfig`.
enum SoundConfig {
    Files(u32),
    Oscillator(OscillatorType),
    Scale(&'static [&'static str]),
}

fn sound_config(id: PlaySoundOnClick) -> Option<SoundConfig> {
    use PlaySoundOnClick::*;
    Some(match id {
        Off => return None,
        S1 | S2 | S3 | S6 | S7 => SoundConfig::Files(3),
        S4 | S5 => SoundConfig::Files(6),
        S8 => SoundConfig::Oscillator(OscillatorType::Sine),
        S9 => SoundConfig::Oscillator(OscillatorType::Sawtooth),
        S10 => SoundConfig::Oscillator(OscillatorType::Square),
        S11 => SoundConfig::Oscillator(OscillatorType::Triangle),
        S12 => SoundConfig::Scale(&["C", "D", "E", "G", "A"]),
        S13 => SoundConfig::Scale(&["C", "D", "E", "Gb", "Ab", "Bb"]),
        S14 | S16 => SoundConfig::Files(8),
        S15 => SoundConfig::Files(5),
        _ => SoundConfig::Files(10),
    })
}

/// `notes`: frequencies per octave (generated from upstream's table).
fn note_frequencies(note: &str) -> &'static [f64] {
    match note {
        "C" => &[16.35, 32.7, 65.41, 130.81, 261.63, 523.25, 1046.5, 2093.0, 4186.01],
        "Db" => &[17.32, 34.65, 69.3, 138.59, 277.18, 554.37, 1108.73, 2217.46, 4434.92],
        "D" => &[18.35, 36.71, 73.42, 146.83, 293.66, 587.33, 1174.66, 2349.32, 4698.64],
        "Eb" => &[19.45, 38.89, 77.78, 155.56, 311.13, 622.25, 1244.51, 2489.02, 4978.03],
        "E" => &[20.6, 41.2, 82.41, 164.81, 329.63, 659.26, 1318.51, 2637.02],
        "F" => &[21.83, 43.65, 87.31, 174.61, 349.23, 698.46, 1396.91, 2793.83],
        "Gb" => &[23.12, 46.25, 92.5, 185.0, 369.99, 739.99, 1479.98, 2959.96],
        "G" => &[24.5, 49.0, 98.0, 196.0, 392.0, 783.99, 1567.98, 3135.96],
        "Ab" => &[25.96, 51.91, 103.83, 207.65, 415.3, 830.61, 1661.22, 3322.44],
        "A" => &[27.5, 55.0, 110.0, 220.0, 440.0, 880.0, 1760.0, 3520.0],
        "Bb" => &[29.14, 58.27, 116.54, 233.08, 466.16, 932.33, 1864.66, 3729.31],
        "B" => &[30.87, 61.74, 123.47, 246.94, 493.88, 987.77, 1975.53, 3951.07],
        _ => &[],
    }
}

/// `codeToNote`: (note, octave offset).
fn code_to_note(code: &str) -> Option<(&'static str, usize)> {
    Some(match code {
        "KeyZ" => ("C", 0),
        "KeyS" => ("Db", 0),
        "KeyX" => ("D", 0),
        "KeyD" => ("Eb", 0),
        "KeyC" => ("E", 0),
        "KeyV" => ("F", 0),
        "KeyG" => ("Gb", 0),
        "KeyB" => ("G", 0),
        "KeyH" => ("Ab", 0),
        "KeyN" => ("A", 0),
        "KeyJ" => ("Bb", 0),
        "KeyM" => ("B", 0),
        "Comma" => ("C", 1),
        "KeyL" => ("Db", 1),
        "Period" => ("D", 1),
        "Semicolon" => ("Eb", 1),
        "Slash" => ("E", 1),
        "KeyQ" => ("C", 1),
        "Digit2" => ("Db", 1),
        "KeyW" => ("D", 1),
        "Digit3" => ("Eb", 1),
        "KeyE" => ("E", 1),
        "KeyR" => ("F", 1),
        "Digit5" => ("Gb", 1),
        "KeyT" => ("G", 1),
        "Digit6" => ("Ab", 1),
        "KeyY" => ("A", 1),
        "Digit7" => ("Bb", 1),
        "KeyU" => ("B", 1),
        "KeyI" => ("C", 2),
        "Digit9" => ("Db", 2),
        "KeyO" => ("D", 2),
        "Digit0" => ("Eb", 2),
        "KeyP" => ("E", 2),
        "BracketLeft" => ("F", 2),
        "Equal" => ("Gb", 2),
        "BracketRight" => ("G", 2),
        _ => return None,
    })
}

struct ScaleData {
    octave: usize,
    direction: i32,
}

#[derive(Default)]
struct Sounds {
    ctx: Option<AudioContext>,
    buffers: HashMap<String, AudioBuffer>,
    loading: HashMap<String, bool>,
    current_code: String,
    shift: bool,
    scales: HashMap<PlaySoundOnClick, ScaleData>,
}

thread_local! {
    static SOUNDS: RefCell<Sounds> = RefCell::new(Sounds::default());
}

fn ctx() -> Option<AudioContext> {
    SOUNDS.with(|s| {
        let mut s = s.borrow_mut();
        if s.ctx.is_none() {
            s.ctx = AudioContext::new().ok();
        }
        s.ctx.clone()
    })
}

/// The last keydown (`currentCode`, and the shift state for octaves).
pub fn set_key(code: &str, shift: bool) {
    SOUNDS.with(|s| {
        let mut s = s.borrow_mut();
        s.current_code = code.to_string();
        s.shift = shift;
    });
}

/// Fetch and decode a sound file, then call `then` with it.
fn with_buffer(path: String, then: impl FnOnce(AudioBuffer) + 'static) {
    if let Some(b) = SOUNDS.with(|s| s.borrow().buffers.get(&path).cloned()) {
        then(b);
        return;
    }
    if SOUNDS.with(|s| s.borrow().loading.contains_key(&path)) {
        return;
    }
    SOUNDS.with(|s| s.borrow_mut().loading.insert(path.clone(), true));
    wasm_bindgen_futures::spawn_local(async move {
        let Some(ctx) = ctx() else { return };
        let Some(window) = web_sys::window() else { return };
        let Ok(resp) = wasm_bindgen_futures::JsFuture::from(window.fetch_with_str(&path)).await else { return };
        let Ok(resp) = resp.dyn_into::<web_sys::Response>() else { return };
        let Ok(promise) = resp.array_buffer() else { return };
        let Ok(data) = wasm_bindgen_futures::JsFuture::from(promise).await else { return };
        let Ok(decode) = ctx.decode_audio_data(&data.unchecked_into()) else { return };
        let Ok(buffer) = wasm_bindgen_futures::JsFuture::from(decode).await else { return };
        let buffer: AudioBuffer = buffer.unchecked_into();
        SOUNDS.with(|s| s.borrow_mut().buffers.insert(path, buffer.clone()));
        then(buffer);
    });
}

fn play_file(path: String, volume: f64) {
    with_buffer(path, move |buffer| {
        let Some(ctx) = ctx() else { return };
        let (Ok(src), Ok(gain)) = (ctx.create_buffer_source(), ctx.create_gain()) else { return };
        src.set_buffer(Some(&buffer));
        gain.gain().set_value(volume as f32);
        let _ = src.connect_with_audio_node(&gain);
        let _ = gain.connect_with_audio_node(&ctx.destination());
        let _ = src.start();
    });
}

/// `playNote`/`playScale`: a decaying oscillator tone.
fn play_tone(frequency: f64, kind: OscillatorType, volume: f64, decay: f64, stop_after: f64) {
    let Some(ctx) = ctx() else { return };
    let (Ok(osc), Ok(gain)) = (ctx.create_oscillator(), ctx.create_gain()) else { return };
    osc.set_type(kind);
    gain.gain().set_value((volume / 10.0) as f32);
    let _ = osc.connect_with_audio_node(&gain);
    let _ = gain.connect_with_audio_node(&ctx.destination());
    osc.frequency().set_value(frequency as f32);
    let now = ctx.current_time();
    let _ = osc.start_with_when(now);
    let _ = gain.gain().set_target_at_time(0.0, now, decay);
    let _ = osc.stop_with_when(now + stop_after);
}

/// Load a click sound set ahead of time (upstream preloads on config change).
pub fn preload(id: PlaySoundOnClick) {
    if let Some(SoundConfig::Files(n)) = sound_config(id) {
        for i in 1..=n {
            with_buffer(format!("sounds/click{}/{i}.wav", id.as_str()), |_| {});
        }
    }
}

/// `playClick`.
pub fn play_click(id: PlaySoundOnClick, volume: f64) {
    match sound_config(id) {
        None => {}
        Some(SoundConfig::Files(n)) => {
            let i = (js_sys::Math::random() * n as f64).floor() as u32 + 1;
            play_file(format!("sounds/click{}/{i}.wav", id.as_str()), volume);
        }
        Some(SoundConfig::Oscillator(kind)) => {
            let (code, shift) = SOUNDS.with(|s| {
                let s = s.borrow();
                (s.current_code.clone(), s.shift)
            });
            let Some((note, offset)) = code_to_note(&code) else { return };
            let octave = 3 + usize::from(shift) + offset;
            let freq = note_frequencies(note).get(octave).copied().unwrap_or(0.0);
            play_tone(freq, kind, volume, 0.15, 0.5);
        }
        Some(SoundConfig::Scale(valid)) => {
            let freq = SOUNDS.with(|s| {
                let mut s = s.borrow_mut();
                let scale = s.scales.entry(id).or_insert(ScaleData { octave: 4, direction: 1 });
                if js_sys::Math::random() < 0.5 {
                    scale.octave = (scale.octave as i32 + scale.direction) as usize;
                }
                if scale.octave >= 6 {
                    scale.direction = -1;
                }
                if scale.octave <= 4 {
                    scale.direction = 1;
                }
                let note = valid[(js_sys::Math::random() * valid.len() as f64).floor() as usize];
                note_frequencies(note).get(scale.octave).copied().unwrap_or(0.0)
            });
            play_tone(freq, OscillatorType::Sine, volume, 0.3, 2.0);
        }
    }
}

/// `playError`.
pub fn play_error(id: PlaySoundOnError, volume: f64) {
    let files: &[&str] = match id {
        PlaySoundOnError::Off => return,
        PlaySoundOnError::S1 => &["sounds/error1/1.wav"],
        PlaySoundOnError::S2 => &["sounds/error2/1.wav"],
        PlaySoundOnError::S3 => &["sounds/error3/1.wav"],
        PlaySoundOnError::S4 => &["sounds/error4/1.wav", "sounds/error4/2.wav"],
    };
    let i = (js_sys::Math::random() * files.len() as f64).floor() as usize;
    play_file(files[i].to_string(), volume);
}

/// `playTimeWarning`.
pub fn play_time_warning(volume: f64) {
    play_file("sounds/timeWarning.wav".into(), volume);
}

/// `playFartReverb`.
pub fn play_fart_reverb(volume: f64) {
    play_file("sounds/fart-reverb.wav".into(), volume);
}

#[wasm_bindgen]
extern "C" {}
