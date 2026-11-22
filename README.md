People are rewriting everything to Rust with agents without knowing Rust. I
assumed it couldn't possibly be that easy. And uh, it is in fact that easy...

# monkeytype-rs

A Rust port of [Monkeytype](https://github.com/monkeytypegame/monkeytype), ported from upstream
commit in [`UPSTREAM_COMMIT`](UPSTREAM_COMMIT). Licensed GPL-3.0, like the original.

The test logic is a line-by-line port of upstream's TypeScript, checked against upstream's own
unit tests (ported to Rust). The page is a Leptos (WebAssembly) app styled from upstream's SCSS.

## Run it

Nothing is installed globally. `rust-toolchain.toml` pulls the WebAssembly target on first build.

```bash
cargo xtask serve           # release build, http://127.0.0.1:8080
cargo xtask serve --debug   # faster builds
cargo xtask build           # just write dist/
cargo test -p engine        # the test suite
```

## Layout

| Path | What |
|---|---|
| `crates/engine` | The typing test, no browser code. |
| `crates/engine/src/events` | Event log and every result stat (`test/events/*.ts`). |
| `crates/engine/src/words` | Word generation, punctuation, lazy mode, British English, quotes (`words-generator.ts` and friends). |
| `crates/engine/src/session.rs` | Input handling, start/finish/fail, timer, restart (`input/*`, `test-logic.ts`, `test-timer.ts`). |
| `crates/engine/src/result.rs` | Result object and validity checks (`buildCompletedEvent`, `finish`). |
| `crates/engine/src/config.rs` | The full `Config` with upstream defaults; serializes to upstream's JSON. |
| `crates/engine/tests/*_spec.rs` | Upstream spec files, ported case by case. |
| `crates/web` | The page: test, config bar, result screen. |
| `web/static` | Upstream data: every language, quote file and font; theme colors as JSON. |
| `tools/js-diff` | Runs upstream JS on random inputs to produce bit-exact fixtures. |
| `xtask` | Build and dev server (replaces Trunk). |

## Status

Done (stage 1, the typing test):

- time, words, quote and zen modes; punctuation and numbers; all 446 languages; quotes
- upstream's input rules: strict space, stop on error, delete on error, confidence, freedom,
  quick end, difficulty, min burst/wpm/acc, bail out (shift+enter), composition (IME)
- wpm, raw, accuracy, consistency, character counts, chart data, AFK and validity checks
- line jumping, caret (smooth caret speeds and styles), result screen with chart, tab + enter restart
- live timer and live speed/acc/burst in every style (mini, text, bar, flash), timer color/opacity
- command line (esc / ctrl+shift+p): every setting with options, generated from upstream's
  config metadata; upstream's search; theme preview; upstream's `overrideConfig` rules
- custom text modal (simple/repeat/shuffle/random, word/time/section limits, pipe delimiter)
- sounds: click sounds 1–26 (samples, oscillators, scales), error sounds, time warning
- 184 themes (colors), 43 fonts, config and custom text saved to localStorage in upstream's format
- settings page generated from upstream's config metadata (sections, descriptions, options,
  theme grid, font picker, custom background with filters)
- words history on the result screen; pace caret (last/custom; pb/average need accounts);
  keyboard layout emulation (239 layouts); weak spot and practise words logic (engine)
- funboxes: all 48 with metadata and compatibility rules; word funboxes (random case, rot13,
  backwards, gibberish, ascii, specials, binary, hex, morse, IPv4/6, 58008, arrows, zipf, plus_n,
  weakspot, ...) and CSS funboxes (mirror, upside down, nausea, ...) work in the test

Not yet ported:

- other modals (quote search, word list, ...), layoutfluid / polyglot settings, pseudolang words
- keymap, tape mode, replay, result screen extras (practise words button, screenshot)
- accounts, saved results, leaderboards (backend)
- Font Awesome (the page uses inline SVG stand-ins for now)
