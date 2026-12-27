# spksel

Read the selected text aloud on Windows with a global hotkey, using online neural voices (Edge TTS).

## Features

- **Global hotkey (<kbd>Alt</kbd> + <kbd>`</kbd>)**: Works in any application; copies the selection and restores your previous clipboard text.
- **Text cleanup**: Strips Markdown formatting, emojis, and list markers; replaces code blocks and bare URLs with short spoken placeholders.
- **Fast start**: Synthesizes and streams audio in chunks.
- **System tray icon**: Grey when idle, green while speaking; right-click to stop reading or quit.
- **Single binary**: No console window, single-instance lock, ~2 MB executable.

## Usage

1. Download `spksel.exe` from [Releases](https://github.com/CenwJen/spksel/releases) (or build from source).
2. Double-click `spksel.exe`. A grey icon appears in the system tray.
3. Select text in any app and press <kbd>Alt</kbd> + <kbd>`</kbd> to start reading.
4. Press <kbd>Alt</kbd> + <kbd>`</kbd> again (or right-click the tray icon → **Stop reading**) to stop.

## Configuration

Edit `src/config.rs` and rebuild:

- `VOICE`: Edge TTS voice name (default: `en-US-AriaNeural`, e.g. `zh-CN-XiaoxiaoNeural`)
- `RATE`: Speaking rate (e.g. `"+0%"`, `"+20%"`, `"-10%"`)
- `CODE_BLOCK_TEXT` / `LINK_TEXT`: Spoken placeholders for code blocks and URLs
- `FIRST_CHUNK` / `MAX_CHUNK`: Chunk sizes in characters

## Build from Source

Requires Windows and the Rust toolchain (MSVC):

```powershell
cargo build --release
```

The executable will be generated at `target/release/spksel.exe`.

## License

[MIT](LICENSE)
