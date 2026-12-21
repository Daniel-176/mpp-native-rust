# mpp-native

> ⚠ Vibecoded. This project was written almost entirely by an AI coding assistant (Claude), directed and tested by a human. The code hasn't had a careful line-by-line human review. Expect rough edges, and read the code before you trust it with anything important.

Native Rust client for Multiplayer Piano. No browser, no webview, no JS. It talks to the MPP WebSocket protocol directly and draws the same UI as the web frontend with egui.

## Run
```
cargo run --release
```
Linux needs ALSA dev headers to build (`libasound2-dev` / `alsa-lib`). Windows needs nothing extra.

## Chat markdown
Chat messages render `**bold**`, `*italic*`, `_italic_`, `__underline__`, `~~strike~~`, `` `code` `` (also ``` ``` ``` blocks) and `||spoilers||` (shown while the pointer is over the message), same syntax as mppnet-experimental. A backslash in front shows a marker literally. Turn it off under Settings > Chat.

## Themes
Settings > Appearance switches between Frontend (default), NextFrontend and GoldenDays. NextFrontend also has an accent colour.

## Emoji
Emoji in chat, names and room names are drawn with [Twemoji](https://github.com/jdecked/twemoji) (CC-BY 4.0, see `assets/twemoji/LICENSE-GRAPHICS.txt`). The PNGs are read from `assets/twemoji/` next to the executable / working directory and decoded on first use; an emoji without an image falls back to text.

## Chat images
Direct `.png`, `.jpg`, `.gif` and `.webp` links on a few allowlisted HTTPS hosts (see `src/images.rs`) are downloaded and shown as thumbnails; animations show their first frame. Loading one reveals your IP address to that host.

## Sounds
`sounds/mppclassic` is bundled. Packs are decoded on all CPU cores. To add more packs, copy folders from the web frontend's `client/sounds/` into `./sounds/` and pick them in **Sound Select**.

## SoundFonts (SF2)
Put `.sf2` files in `./sf2/`. When at least one exists, **Sound Select** gets a "SoundFonts (SF2)" section: click a soundfont, then pick a voice (bank:program). Each of the 88 keys is rendered once with [rustysynth](https://crates.io/crates/rustysynth) (mono, up to 5 s per held note, no reverb/chorus) and played through the normal sample engine, so voice limits and release behave like the sample packs. The choice is saved and restored on startup; picking a normal pack switches back.

## Controls
- Mouse on the piano, or the same computer-keyboard layout as the website (Shift = +1 octave, Ctrl = -1, Alt = +2)
- Arrow keys: transpose (left/right = semitone, up/down = octave)
- Enter: focus chat. Esc: close menus
- Click a name to open the user menu, click your own name to rename
- MIDI input via **MIDI In/Out**

## Token
On startup a dialog asks which token to join with (empty = no token). Nothing connects until you press CONNECT. The token is only stored if "Remember token" is ticked.

## Config
`~/.config/mpp-native/config.json` (Windows: `%APPDATA%\mpp-native\config.json`): server URL, token, volume, language, client settings.

## Notes
- The server's anti-bot challenge (`b` message) contains JS that a browser would run. This client does not run it: it answers with the plain handshake, plus your token if you set one in **Account**. If the server refuses you without a token, that is why.
- Not implemented: Synth, Virtual Piano layout, Discord login.
