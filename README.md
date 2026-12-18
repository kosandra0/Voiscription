# Voiscription

<p align="center"><img src="docs/logo-loop.gif" width="160" alt="Voiscription logo"></p>

<p align="center"><strong>Website: <a href="https://kosandra0.github.io/Voiscription/">kosandra0.github.io/Voiscription</a></strong><br>Download, version history, features, privacy and contact, all in one place.</p>

Voice typing and AI transcription for Windows. Speak in any app and your words are typed where your cursor is.
**Android:** Voiscription for Android phones is downloaded from the [website](https://kosandra0.github.io/Voiscription/#android), with its own update log. The Android app is not in this repository's releases.
Record audio, transcribe audio and video files, and clean up transcripts with AI. Transcribe offline on your PC without
an account, or use your own API keys with a cloud provider.

Built with Tauri 2 (Rust) and React. Designed to stay light on older PCs (developed and tested on an Intel Pentium
G3240 with 8 GB RAM).

## Features

- **Voice typing anywhere.** Press `Ctrl+Shift+Space` (toggle) or hold `Ctrl+Alt+Space` (push-to-talk) and speak.
  Words appear live and are typed into the app that had focus. Choose how text is inserted:
  - **Live:** each confirmed phrase is typed as you speak.
  - **When I stop:** the whole text is typed once, at the end.
  - **Preview only:** nothing is typed into other apps.

  `Esc`, or a key you choose, ends dictation at once and types the words recognised so far. A small floating widget
  (`Ctrl+Shift+V`, adjustable size, with or without the words) shows the live text without taking focus. *Pause* stops listening
  without ending the session.
- **Noise cancellation** (Settings > Microphone): removes background noise on your PC, and can turn down voices much quieter than
  yours. A preview plays the same few seconds without and with it.
- **Translator:** speak in one language and get the text in another, for voice typing and for files. 58 languages. Needs a
  cloud provider with a text model.
- **Smart formatting** (cloud): punctuation, full grammar correction and misheard words corrected from the context, phrase by
  phrase, before the text is typed. Choose *Small fixes* to keep your own wording, or turn it off. The recognised words are
  always kept.
- **Your choice of who corrects and translates:** the provider that transcribes, your ChatGPT plan, Claude or another one, also after
  offline recognition. It gets only the text.
- **Your choice of letters:** the language's own script, or English letters ("Main abhi so raha hun"). Letters, translation and
  correction can be changed while you speak.
- **Listens again** (Gemini): each phrase is heard a second time, to find misheard words and to follow your tone and accent. It works
  with any writer: a ChatGPT plan or Claude gets both versions as text, never the sound. It uses more of your limits and can be turned off.
- **Sentences go on after a pause:** a full stop typed too early is taken back when you continue.
- **Learns from you, on your PC:** words you correct in the Library, and the names and languages you use often. You can see and
  delete everything it learned.
- **Stops by itself** after 2 minutes without speech (adjustable).
- **Types into administrator apps** as well, if you allow Voiscription to start as administrator.
- **Recording Studio:** lossless WAV recording with pause/resume, live level meter, playback, rename, favourites and
  one-click transcription. Save a copy as MP3, M4A or FLAC. FFmpeg is not included; WAV works without it. A recording interrupted by a crash or power
  loss is repaired at the next start and listed as *(recovered)*.
- **Transcribe files:** MP3, M4A, WAV, FLAC, OGG, MP4, MOV, MKV and more. Long files are split at quiet points and
  processed part by part. Failed jobs resume from the failed part.
- **Goes on at a limit** (Gemini): when the free limit of one model is used up, a file continues with the next one. Finished parts are kept,
  and *Retry* can use another provider.
- **Speakers** (Gemini): meetings, interviews and calls are written as "Speaker 1: …", "Speaker 2: …"; put in the real names in the
  Library.
- **Statistics:** words, time, speed, languages and the apps you dictate into, for the last hour up to all time. They count while
  you speak. Numbers only, on your PC.
- **Library and editor:** language labels, search, filters by date, provider and source, favourites and folders; edit transcripts
  (saved by itself), play the sound from any timed line, transcribe again; read the same words in English
  letters; translate them into 58 languages and switch between all versions; export TXT and Markdown. SRT and
  VTT export is available when the provider returned real timestamps, in the original script or in English letters.
- **AI enhancement:** grammar correction, translation, clean-up, filler removal, tone changes, notes, email, summary, action items or a custom
  instruction. The result appears side by side with the original. The original is always kept.
- **Offline transcription, no API key:** voice typing and files on your own PC with the Vosk speech engine. Download one
  small model when you need it (most are 30 to 60 MB, plus a 14 MB engine once): English (India), English (US), Hindi and 25
  more languages.
- **Cloud providers (bring your own key):**

  | Provider | Voice typing | Files | Text enhancement | Cost |
  |---|---|---|---|---|
  | Google Gemini | yes | yes | yes | Free tier for the transcription models, then usage-based |
  | OpenAI | yes | yes | yes | Usage-based |
  | Qwen Cloud | yes | yes | yes | Limited trial, then usage-based |
  | Groq | no | yes | yes | Free tier with limits, then usage-based |
  | Cloudflare Workers AI | no | yes | yes | A free amount every day, then usage-based |
  | Hugging Face | no | yes | yes | Usage-based; a PRO account includes a small credit |
  | OpenRouter | no | no | yes | Free models with daily limits; others usage-based |
  | Anthropic Claude | no | no | yes | Usage-based |
  | ChatGPT plan (sign-in, no key; preview by OpenAI, text only) | no | no | yes | Included in your plan's limits |

  *Text enhancement* includes correcting and translating what you dictate and your files.

  Costs were checked on 2026-12-12 and 2026-12-13 and can change; the app links to each provider's pricing page. The app shows
  separately whether a key is saved, the connection works, a live session was confirmed and speech was recognised.
- **Guide:** a page in the app that explains everything, with a search.
- **Tells you when the internet is gone:** the AI providers cannot work then, and offline speech models go on.
- **Update Log** and **About:** every build's changes, and who makes the app, inside the app.
- **Appearance:** nine glass themes, dark and light; accent colours; five styles of window buttons, including traffic lights;
  rounded corners for the window and for what is inside it, 0 to 24 px; a sidebar that collapses to icons; density; text size;
  animation on/off and speed.
- **Low-resource mode:** turns on automatically on low-memory PCs. It uses one FFmpeg thread, one file at a time, slower
  meter updates and no decorative animation.

## Account and sync (optional)

Sign in with email, Google, GitHub, Discord or Spotify under **Cloud** to keep transcripts, statistics and settings the same on your
PCs. Two-step login with an authenticator app is available. API keys and audio are never uploaded, and the app works fully without an
account. See the [privacy policy](https://kosandra0.github.io/Voiscription/privacy).

## Windows may warn about the installer

The installer is not signed with a paid code signing certificate yet, so Windows SmartScreen can say that the publisher is unknown. Download it
only from this page's [Releases](https://github.com/kosandra0/Voiscription/releases); the source code is public and each release lists the
checksum of its installer.

## Requirements

- Windows 10 or 11 (64-bit) with the Microsoft Edge WebView2 Runtime (included with current Windows; the installer
  can download it).
- A microphone.
- For transcription: either a downloaded speech model (no account) or an API key from a supported cloud provider.
- Optional: [FFmpeg](https://ffmpeg.org/download.html) for non-WAV media files. It is not included. Put
  `ffmpeg.exe` and `ffprobe.exe` on your PATH or choose their folder in **Settings → Media**.

## Getting started

The installer is not code-signed, so Windows SmartScreen may show a warning the first time. Choose **More info**, then **Run
anyway**. The SHA-256 checksums are on the release page.

1. Download the newest `Voiscription_<version>_x64-setup.exe` from [Releases](https://github.com/kosandra0/Voiscription/releases) and run it (per-user install, no admin rights needed).
2. Open **AI Providers**. Either download a speech model under **Speech models on this PC**, or choose **Connect** on a
   provider, paste your API key and save it. **Test live session** checks voice typing without sending audio.
3. Under **Models in use**, choose what **Voice typing** and **Files and recordings** use.
4. Click into any text box (Notepad, a browser, Word) and press `Ctrl+Shift+Space`. Speak, then press it again to
   stop.

Closing the window keeps Voiscription in the system tray so shortcuts keep working. Use the tray icon's **Quit** to
exit. An active recording is saved before the app exits.

## Privacy in short

- API keys and the ChatGPT sign-in are stored in **Windows Credential Manager**. They are never stored in the database, settings or logs,
  and are never sent to the UI.
- With an offline model, audio never leaves your PC. With a cloud provider, audio is sent only to the provider you
  chose, and only while you dictate or transcribe.
- Claude only ever receives text.
- Recordings, transcripts and settings stay on your PC, unless you sign in and turn sync on. Audio is never uploaded.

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
| Speech engine and models (if downloaded) | `%APPDATA%\com.voiscrption.desktop\speech\` |
| Temporary job audio | app cache folder; removed after each job and at startup |
| API keys | Windows Credential Manager, generic credentials `Voiscrption/api-key/<provider>`; ChatGPT sign-in: `Voiscrption/sign-in/chatgpt/…` (the old spelling of the name is kept in these stored names, so that saved keys keep working) |

## More documentation

- [Known limitations](docs/KNOWN_LIMITATIONS.md)
- [Privacy and provider notes](docs/PRIVACY_AND_PROVIDER_NOTES.md)
- [Third-party notices](THIRD_PARTY_NOTICES.md)
