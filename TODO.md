# Remaining work

## Current implementation

- [x] Add chat message text selection so users can copy and paste message content.
- [x] Make chat links clickable and normalize Imgur album links to direct image URLs.
- [ ] Inline image thumbnails: implemented in `src/images.rs` (allowlisted HTTPS hosts, size limits, bounded cache); needs a build and a runtime check.
- [x] Keep note packet processing and audio scheduling off the UI thread; limit visual queue intake and due-event processing to 2,048 events per UI frame.
- [x] Increase visible piano note blips from 8 to 20 per key (was 64), using a bounded deque so dense runs fill more of each note column without unbounded draw work.
- [x] Add active voice count, latest/peak callback duration, and callback overrun count to the F10 graph.
- [x] Add voice stealing at the 512 voice cap: retain louder notes; for equal gains, retain newer notes.
- [x] Statically review the capped voice selection and retrigger release behavior under flood conditions.
- [ ] Runtime check SF2: drop a `.sf2` in `sf2/`, pick it in Sound Select, pick a voice, play; restart and confirm it restores. (First build will add `rustysynth` to Cargo.lock.)
- [ ] Validate the voice cap and callback metrics under a note flood at runtime.
- [x] Update the F9 editor to show only keys and values that exist in `localStorage.json`, while preserving unknown keys.
- [x] Preserve malformed `localStorage.json` from automatic overwrite and expose an explicit replace/repair action in F9.
- [x] Improve the F9 editor with grouped key/value cards and multiline JSON fields.
- [ ] Confirm saved token auto-connects at startup and localStorage preferences persist correctly. (Code fixed: opt-out token no longer saved, malformed storage no longer resets config, reconnects use the newest token. Needs a runtime check.)
- [ ] Fix startup CPU usage and retain the frontend appearance, including font fallback, player count position, chat layers, and reply styling. (Fixed a background fade that stalled and forced 60 FPS repaints. Needs CPU measurement and a visual check.)
- [x] Resolve the `nanomp3` dependency in Cargo metadata/lockfile. Do not run `cargo check` or a build unless the user asks.

## Deferred until after the current fixes

- [x] Add an SF2 section to sound selection (code done; the SF2 playback runtime check is listed under the current items). Picker shows only when `sf2/` has a `.sf2`; pick a soundfont, then a bank:program voice. Keys are rendered from the SoundFont with `rustysynth` into the normal sample bank, and the choice is saved in config (`sf2_file`, `sf2_bank`, `sf2_patch`) and restored at startup.
- [x] Fix the bottom UI button and chat input positions (chat input font 13px as in `#chat`; button row pitch is now per theme: 26px grid gap for the modern look, 28px / fixed 112px buttons for GoldenDays; needs a visual check).
- [ ] Create a theme system that can theme both the piano canvas and the UI. (`src/theme.rs`: selector under Client Settings > Theme, saved in `config.json` as `theme`. All parts are written but nothing is built or run yet; needs a visual check of all three themes.)
  - [x] **NextFrontend** (all of it only active under this theme): flat canvas from `renderer.ts`; bundled DejaVu Sans as the only UI font; `.dialog` `#111`/`#aaa` with a 60px glow; modal backdrop `rgb(24,24,24)` at 50%, with a real backdrop blur (`src/blur.rs`, about 6px radius, `STRENGTH` constant to tune; GL paint callback, needs GLSL 1.40 or ES 3.00, otherwise silently unblurred); the room box opens the `#room-list` modal (sort by popularity/name/capacity saved as `room_sort`, `+ New Room`, Close, green rows from 3 players, gold marker on the most popular room). The room-list bot counts come from `https://mppnet.r1blox.xyz/listUsers` in the web client and are not implemented, so "most popular" is the room with the most players in `ls` (the lobby while no room has players). Not built or run: needs a check that the blur works on your GL driver.
  - [x] **GoldenDays**: bottom bar `#9a9`, room selector/list, translucent 112px buttons, dialogs `#cdc`/`#9a9`, notifications `#fea` (including sound selector rows, MIDI rows and pointer), black 16px cursor labels without tags, `#names` at 80% width; canvas unchanged. Chat and participant menu are identical in mpp16 and the default CSS, so nothing changed there. The yellow submit button text is white. Dialog text is white with a `#444` 1px shadow and notification text `#444` with a `#ccc` shadow, as in the CSS (labels get an offset shadow copy via `add_text_shadows`). Per `script.js` (not just the CSS): the bottom bar and body gradient follow the room colours (`color2` defaults to colour - 0x40), and the default is black/black; `#9a9` only shows before the script runs, so the bar is not forced green. Dialog section titles use `a { color: #f46 }`, the CSS's red. Tags/VANISH/AFK badges are hidden in the names row and cursor labels, since the 2016 client had none.
  - [x] Theme/highlight/language dropdowns open on the dialog's layer (egui's `ComboBox` popup renders behind modal dialogs).

## Settings, markdown and animations (written, not built or run)
- [ ] Chat markdown (`src/markdown.rs`, wired into `chat_job`): hidden spoilers are drawn as a dark box of approximate width and revealed while the pointer is over the message (the web client reveals per spoiler). Toggle: `markdown` setting.
- [ ] Settings dialog is tabbed (Chat, Piano, Appearance, Misc, Account) with a title bar, sliding tab underline and "Changes apply right away." footer; every change is saved immediately. Appearance holds the theme, the NextFrontend UI colour (swatches + hex, `accent`) and display options. No MIDI/Audio/Performance tabs since there are no such settings yet.
- [ ] NextFrontend dialogs: 85% translucent, rounded, title bar with close button, flat controls tinted by the accent colour; the yellow submit button stays.
- [ ] Animations (`src/anim.rs`): from the web CSS: 0.25s button hover/press tween, 0.15s list row hover, yellow submit hover (already there); added: dialogs/backdrop/notifications/dropdowns ease in, sliding tab underline, checkboxes tick animation, accent swatch hover.
