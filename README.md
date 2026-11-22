People are rewriting everything to Rust with agents without knowing Rust. I
assumed it couldn't possibly be that easy. And uh, it is in fact that easy...

# monkeytype-rs

A Rust port of [Monkeytype](https://github.com/monkeytypegame/monkeytype), ported from the
upstream commit in [`UPSTREAM_COMMIT`](UPSTREAM_COMMIT). Licensed GPL-3.0, like the original.

The goal is a 1:1 port: the same page, pixel for pixel. The typing test is a line-by-line port of
upstream's TypeScript, checked against upstream's own unit tests (ported to Rust). The page is a
[Leptos](https://leptos.dev) WebAssembly app that mirrors upstream's components, markup and
styles. Pages were verified by measuring element positions side by side against monkeytype.com.

## Run it

Nothing is installed globally: the build is a project-local `xtask`, and `rust-toolchain.toml`
pulls the nightly toolchain and the WebAssembly target on first build.

```bash
cargo xtask serve           # release build, http://127.0.0.1:8080
cargo xtask serve --debug   # faster builds
cargo xtask build           # just write dist/
cargo test --workspace      # the test suite
```

## Layout

| Path | What |
|---|---|
| `crates/engine` | The typing test, no browser code. |
| `crates/engine/src/events` | Event log and every result stat (`test/events/*.ts`). |
| `crates/engine/src/words` | Word generation, punctuation, lazy mode, British English, quotes (`words-generator.ts` and friends). |
| `crates/engine/src/funbox` | All funboxes: metadata, compatibility rules, word and CSS effects, pseudolang. |
| `crates/engine/src/session.rs` | Input handling, start/finish/fail, timer, restart (`input/*`, `test-logic.ts`, `test-timer.ts`). |
| `crates/engine/src/result.rs` | Result object and validity checks (`buildCompletedEvent`, `finish`). |
| `crates/engine/src/config.rs` | The full `Config` with upstream defaults and `overrideConfig` rules; serializes to upstream's JSON. |
| `crates/engine/src/search.rs` | Quote search (`search-service.ts`, with the Porter stemmer and OSA distance it uses). |
| `crates/engine/tests/*_spec.rs` | Upstream spec files, ported case by case. |
| `crates/web/src/app.rs` | App shell, header, test page, config bar, result screen, command line, footer. |
| `crates/web/src/controller.rs` | Glue between the engine and the page: restarts, layout, caret, routing. |
| `crates/web/src/settings.rs` | The settings page, generated from upstream's config metadata. |
| `crates/web/src/modals.rs`, `simple_modal.rs` | Upstream's modals. |
| `crates/web/src/keymap.rs`, `slim_select.rs`, `about.rs` | Keymap, SlimSelect dropdown, about page. |
| `web/static` | Upstream data and assets: languages, quotes, layouts, themes, sounds, fonts, Font Awesome. |
| `tools/js-diff` | Runs upstream JS on random inputs to produce bit-exact fixtures. |
| `xtask` | Build and dev server. |

## Status

Ported:

- **Typing test:** time, words, quote, zen and custom modes; punctuation and numbers; all 446
  languages and 87 quote files.
- **Input rules:** strict space, stop on error, delete on error, confidence, freedom, quick end,
  difficulty, min speed/accuracy/burst, bail out, composition (IME), lazy mode, layout emulation
  (239 layouts).
- **Stats:** wpm, raw, accuracy, consistency, character counts, chart data, AFK and validity checks.
- **Test page:** config bar, mode notices, line jumping, tape mode (letter and word), caret and
  pace caret styles, live timer and live stats in every style, keymap (all 7 styles, next-key
  highlight and react flashes), restart button.
- **Result screen:** main and secondary stats, chart with legend, words history with copy
  buttons and the burst heatmap, replay (play, pause, click a letter to seek), screenshots
  (copy to clipboard, shift-click to download, with upstream's watermark), practice words,
  repeat test.
- **Command line:** every setting, generated from upstream's config metadata, with upstream's
  search, single-list mode and theme previews.
- **Settings page:** every section and setting in upstream's order and layout, including the
  SlimSelect dropdowns, theme grid with favorites, font picker with local fonts, custom
  background (URL or local image) and keymap settings.
- **Modals:** custom text (with its text tools, saved texts and long "book mode" texts with
  progress, the words filter and the custom generator), quote search, practice words, share test
  settings, test duration, word amount, contact, support, mobile test settings, and the generic
  simple modal.
- **Other pages:** about page, URL routing (`/`, `/settings`, `/about`) with page titles, and
  shared test settings links (`?testSettings=`), compatible with monkeytype.com's.
- **Look and feel:** 187 themes (including the 52 with their own stylesheet), 43 fonts, Font
  Awesome 5.15.4 icons, notifications, footer, scroll-to-top, mobile layout.
- **Sounds:** click sounds 1–26, error sounds, time warning.
- **Funboxes:** all of them, with metadata and compatibility rules; word funboxes and CSS
  funboxes work in the test.
- **Storage:** config, custom text and saved custom texts are saved to localStorage in
  upstream's format.

Not yet ported:

- Accounts, saved results, leaderboards, and the about page's live stats: these need
  Monkeytype's backend.
- In tape mode, right-to-left languages and removing words that scroll out of view.
- Pseudolang word generation in the test (the generator itself is ported).
- Version history and the custom theme editor.
