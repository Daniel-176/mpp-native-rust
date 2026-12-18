# Remaining work

## Current implementation

- [x] Add chat message text selection so users can copy and paste message content.
- [x] Make chat links clickable and normalize Imgur album links to direct image URLs.
- [ ] Inline image thumbnails: implemented in `src/images.rs` (allowlisted HTTPS hosts, size limits, bounded cache); needs a build and a runtime check.
- [x] Keep note packet processing and audio scheduling off the UI thread; limit visual queue intake and due-event processing to 2,048 events per UI frame.
- [x] Increase visible piano note blips from 8 to 64 per key, using a bounded deque so dense runs fill more of each note column without unbounded draw work.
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
- [ ] Fix the bottom UI button and chat input positions.
- [ ] Create a theme system that can theme both the piano canvas and the UI.
  - [ ] **NextFrontend**: base its canvas and visual styles on [mppnet-experimental](https://github.com/daniel176-forks/mppnet-experimental), using its improved canvas and `style.css` appearance. Exclude features outside `frontend-main`'s scope.
  - [ ] **GoldenDays**: base the UI on [mpp16's `screen.css`](https://github.com/Daniel-176/mpp16/blob/main/mpp2016/screen.css); keep the piano canvas unchanged, following [mpp16's `script.js`](https://github.com/Daniel-176/mpp16/blob/main/mpp2016/script.js).
