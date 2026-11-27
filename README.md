People are rewriting everything to Rust with agents without knowing Rust. I
assumed it couldn't possibly be that easy. And uh, it is in fact that easy...

# monkeytype-rs

A Rust port of [Monkeytype](https://github.com/monkeytypegame/monkeytype), ported from the
upstream commit in [`UPSTREAM_COMMIT`](UPSTREAM_COMMIT). Licensed GPL-3.0, like the original.

The goal is a 1:1 port: the same page, pixel for pixel. The typing test is a line-by-line port of
upstream's TypeScript, checked against upstream's own unit tests (ported to Rust). The page is a
[Leptos](https://leptos.dev) WebAssembly app that mirrors upstream's components, markup and
styles. Pages were verified by measuring element positions side by side against monkeytype.com.

Accounts run on a Rust port of upstream's backend (`crates/server`, [axum](https://github.com/tokio-rs/axum)):
the same endpoints and request and response shapes as upstream's API contracts, served under
`/api` next to the app. Two things differ from monkeytype.com: accounts are plain email and
password instead of Firebase, and data is stored in SQLite instead of MongoDB and Redis, so the
server is a single binary with nothing else to install.

## Run it

Nothing is installed globally: the build is a project-local `xtask`, and `rust-toolchain.toml`
pulls the nightly toolchain and the WebAssembly target on first build.

```bash
cargo xtask serve           # release build, app and API on http://127.0.0.1:8080
cargo xtask serve --debug   # faster builds
cargo xtask build           # just write dist/
cargo test --workspace      # the test suite
```

`serve` keeps accounts and results in `monkeytype.db` at the repository root. To run the server
on its own (for example in production), build it and point it at a built `dist/`:

```bash
cargo run --release -p server -- --dist dist --db monkeytype.db --port 8080 --host 0.0.0.0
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
| `crates/web/src/account.rs` | API client, sign in and up, result saving, config sync, login page, header account menu. |
| `crates/web/src/account_page.rs` | The account page: profile, personal bests, activity calendar, filters, charts, stats, results table. |
| `crates/web/src/tags.rs` | Tags and presets: the settings sections, the result screen's tags, their modals and command line lists. |
| `crates/web/src/leaderboards.rs` | The leaderboards page: all-time, daily and weekly XP. |
| `crates/web/src/profile.rs` | Public profiles, the profile lookup, the profile card shared with the account page, and profile editing. |
| `crates/web/src/theme.rs`, `custom_theme.rs` | The theme controller (presets, auto switch, random themes, previews, the footer indicator) and the custom theme editor with saved custom themes. |
| `crates/web/src/account_settings.rs` | The account settings page (account, authentication, blocked users, ape keys, danger zone) and its modals. |
| `crates/server` | The backend: auth, `/users`, `/results`, `/configs`, `/presets`, `/ape-keys`, `/users/customThemes`, `/leaderboards`, `/configuration`, with upstream's result checks, personal bests, tag PBs, XP and streaks, fresh-token checks and Ape key authentication. |
| `crates/engine/src/object_hash.rs`, `xp.rs` | The result signature (the `object-hash` package) and XP and levels, shared by client and server. |
| `tools/tailwind` | Copies the Tailwind rules the ported pages use from monkeytype.com's stylesheet into `web/static/tailwind.css`. |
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
- **Friends:** friend requests (from the friends page or a profile), accepting, rejecting and
  blocking, the friends list with each friend's stats, blocked users in the account settings,
  the request notification on the account button, and friends-only leaderboards (all-time,
  daily and weekly XP, with friends ranks).
- **Alerts:** the bell's panel with the inbox (claiming xp and badge rewards, deleting mail),
  announcements and the notification history. Daily leaderboard placements are rewarded with
  xp by mail, as upstream does.
- **Badges and reports:** badges on profiles, leaderboards and the friends list, choosing your
  badge in the profile editor, user flags (banned, opted out, friend), and reporting users
  (without upstream's captcha).
- **Other pages:** about page (with the global typing stats and speed histogram), version
  history (upstream's GitHub releases), URL routing (`/`, `/settings`, `/about`, `/leaderboards`,
  `/profile/:name`, ...) with page titles, and
  shared test settings links (`?testSettings=`), compatible with monkeytype.com's.
- **Look and feel:** 187 themes (including the 52 with their own stylesheet), 43 fonts, Font
  Awesome 5.15.4 icons, notifications, footer, scroll-to-top, mobile layout.
- **Sounds:** click sounds 1–26, error sounds, time warning.
- **Funboxes:** all of them, with metadata and compatibility rules; word funboxes and CSS
  funboxes work in the test.
- **Storage:** config, custom text and saved custom texts are saved to localStorage in
  upstream's format.
- **Accounts:** sign up and log in (upstream's login page, with its field checks and name
  availability check), the header account button and menu, result saving with upstream's
  server-side checks (signature, test length, result spacing, duplicates, key data), personal
  bests and the result crown, XP and streaks, test activity, retrying a failed save, and syncing
  your config to your account.
- **Account page:** profile card with level and typing stats, personal best cards, activity
  calendar, filters (date, advanced filters, current settings, saved filter presets), history chart with averages and
  the speed trend, histogram, daily activity chart, all-time and last 10 stats, CSV export,
  the sortable results table, the personal bests table and each result's graph.
- **Tags:** creating, renaming, clearing PBs and deleting tags, activating them (settings,
  command line, the test page notice), tag PBs and crowns on the result screen, and editing a
  result's tags from the result screen or the results table.
- **Presets:** full and partial presets (setting groups), applying them from the settings page
  or the command line, editing and deleting.
- **Leaderboards:** all-time English time 15 and 60 (rebuilt every 15 minutes, like upstream),
  daily (every language and mode upstream allows, today and yesterday) and weekly XP (this week
  and last week), with your rank, "since you last checked", paging and the next update
  countdown. Results count once an account has typed for the configured minimum (upstream's
  live value: 2 hours).
- **Profiles:** public profiles (`/profile/:name`) with bio, keyboard, socials, leaderboard
  positions, personal bests and the activity calendar, the profile lookup, and editing your
  profile.
- **Themes:** presets and favorites, auto switch between a light and dark theme, random
  themes (on, favorite, light, dark, auto and custom, picked when you restart from the result
  screen or with "Next random theme"), command line previews, and the custom theme editor:
  color pickers, loading a preset's colors, share links (`?customTheme=`), and saving up to 20
  custom themes to your account.
- **Account settings:** updating your name, email and password, the streak hour offset, opting
  out of leaderboards, resetting personal bests, revoking all tokens, resetting and deleting the
  account (each behind a password check, like upstream's reauthentication), and Ape keys
  (generate, enable, rename, delete; endpoints that accept them take `Authorization: ApeKey ...`).

Not yet ported:

- Discord linking, the header XP bar animation, announcement banners and the captcha on
  reports.
- Google and GitHub sign in, email verification, password reset emails and the sign-up captcha.
- Upstream's anticheat module is closed source; like upstream in development mode, results are
  saved without it.
- In tape mode, right-to-left languages and removing words that scroll out of view.
- Pseudolang word generation in the test (the generator itself is ported).
