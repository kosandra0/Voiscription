# Voiscrption

Voice typing and AI transcription for Windows. Speak in any app and your words are typed where your cursor is.
Record audio, transcribe audio and video files, and clean up transcripts with AI, all using your own API keys.

Built with Tauri 2 (Rust) and React. Designed to stay light on older PCs (developed and tested on an Intel Pentium
G3240 with 8 GB RAM).

## Features

- **Voice typing anywhere.** Press `Ctrl+Shift+Space` (toggle) or hold `Ctrl+Alt+Space` (push-to-talk) and speak.
  Words appear live and are typed into the app that had focus. Choose how text is inserted:
  - **Live:** each confirmed phrase is typed as you speak.
  - **When I stop:** the whole text is typed once, at the end.
  - **Preview only:** nothing is typed into other apps.

  `Esc` cancels while dictating. A small floating widget (`Ctrl+Shift+V`) shows the live text without taking focus.
- **Recording Studio:** lossless WAV recording with pause/resume, live level meter, playback, rename, favourites and
  one-click transcription. FFmpeg is not included; WAV works without it. A recording interrupted by a crash or power
  loss is repaired at the next start and listed as *(recovered)*.
- **Transcribe files:** MP3, M4A, WAV, FLAC, OGG, MP4, MOV, MKV and more. Long files are split at quiet points and
  processed part by part. Failed jobs resume from the failed part.
- **Library and editor:** search, filter, favourites and folders; edit transcripts; export TXT and Markdown. SRT and
  VTT export is available when the provider returned real timestamps.
- **AI enhancement:** clean-up, filler removal, tone changes, notes, email, summary, action items or a custom
  instruction. The result appears side by side with the original. The original is always kept.
- **Providers (bring your own key):**
  - OpenAI: live and file transcription, text enhancement.
  - Google Gemini: live and file transcription, text enhancement.
  - Anthropic Claude: text enhancement only.

  Models are configurable. Each provider shows whether its connection was tested, when, and the last error.
- **Appearance:** dark, light or match Windows; five accent colours; corner radius from 0 to 24 px; density; text
  size; animation on/off and speed.
- **Low-resource mode:** turns on automatically on low-memory PCs. It uses one FFmpeg thread, one file at a time, slower
  meter updates and no decorative animation.

## Requirements

- Windows 10 or 11 (64-bit) with the Microsoft Edge WebView2 Runtime (included with current Windows; the installer
  can download it).
- A microphone.
- An API key from OpenAI and/or Google Gemini for transcription. Anthropic is optional, for enhancement.
- Optional: [FFmpeg](https://ffmpeg.org/download.html) for non-WAV media files. It is not included. Put
  `ffmpeg.exe` and `ffprobe.exe` on your PATH or choose their folder in **Settings → Media**.

## Getting started

1. Install with the `Voiscrption_1.0.0_x64-setup.exe` installer (per-user install, no admin rights needed).
2. Open **AI Providers**, paste an API key, then click **Test connection**.
3. Choose a provider for **Voice typing** and for **File transcription**.
4. Click into any text box (Notepad, a browser, Word) and press `Ctrl+Shift+Space`. Speak, then press it again to
   stop.

Closing the window keeps Voiscrption in the system tray so shortcuts keep working. Use the tray icon's **Quit** to
exit. An active recording is saved before the app exits.

## Privacy in short

- API keys are stored in **Windows Credential Manager**. They are never stored in the database, settings or logs,
  and are never sent to the UI.
- Audio is sent to the provider you chose, and only while you dictate or transcribe.
- Claude only ever receives text.
- Recordings, transcripts and settings stay on your PC.

See [docs/PRIVACY_AND_PROVIDER_NOTES.md](docs/PRIVACY_AND_PROVIDER_NOTES.md) for details.

## Building from source

Prerequisites:
- Node.js 20 or newer, with npm.
- Rust stable with the MSVC toolchain.
- The Visual Studio C++ Build Tools.

```powershell
npm install
npm test                         # frontend unit tests (Vitest)
cd src-tauri; cargo test; cd ..  # backend unit tests
npm run tauri dev                # run in development
npm run tauri build              # release build + NSIS installer in src-tauri/target/release/bundle/nsis/
```

## Data locations

| What | Where |
|---|---|
| Library database, settings | `%APPDATA%\com.voiscrption.desktop\voiscrption.db` |
| Recordings (default) | `%APPDATA%\com.voiscrption.desktop\recordings\` (changeable in Settings) |
| Logs (no transcript text, no keys) | `%APPDATA%\com.voiscrption.desktop\logs\` |
| Temporary job audio | app cache folder; removed after each job and at startup |
| API keys | Windows Credential Manager, generic credentials `Voiscrption/api-key/<provider>` |

## More documentation

- [Known limitations](docs/KNOWN_LIMITATIONS.md)
- [Privacy and provider notes](docs/PRIVACY_AND_PROVIDER_NOTES.md)
- [Third-party notices](THIRD_PARTY_NOTICES.md)
