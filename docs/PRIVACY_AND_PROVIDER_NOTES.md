# Privacy and provider notes

## What stays on your PC

- **Recordings:** WAV files in your recordings folder.
- **Transcripts, edits, enhanced versions, folders and favourites:** a local SQLite database
  (`%APPDATA%\com.voiscrption.desktop\voiscrption.db`).
- **Settings:** the same database.
- **Logs:** `%APPDATA%\com.voiscrption.desktop\logs\`, capped at about 2 MB. Logs record events and error types.
  They never contain transcript text, audio or API keys. Provider error messages are scrubbed of anything that
  looks like a key before they are shown or logged.
- **Voice typing timing metrics:** milliseconds and counts only, never words. The last 20 sessions are kept in
  memory and are not saved to disk.

If you turn off *Save dictations to the library*, dictated text is not stored at all. **Clear history** in the
Library deletes every transcript; recordings (audio files) are kept until you delete them.

## API keys

- Stored with Windows Credential Manager as generic credentials named `Voiscrption/api-key/openai`,
  `…/gemini` and `…/anthropic`, protected by your Windows account.
- Never written to the database, settings, logs or exports. The interface only learns whether a key exists.
- Sent only to the provider it belongs to, over HTTPS/WSS, using Windows' TLS stack (SChannel).
- **Remove key** deletes the credential. Choices that depended on it are cleared.

## What is sent to providers, and when

| Action | Sent | To |
|---|---|---|
| Test connection | Your key (as authentication) and a request for the model list. No audio or text. | The provider being tested |
| Voice typing | Microphone audio, from when you start until you stop or cancel. Your language and custom words, if set. | The live provider you chose (OpenAI or Gemini) |
| Transcribe a file or recording | Speech-only audio, converted to 16 kHz mono and split into parts. Language and custom words. | The file provider you chose (OpenAI or Gemini) |
| AI enhancement | Only the text shown in the "Original" box and the chosen instruction. Never audio. | The enhancement provider you chose (Claude, OpenAI or Gemini) |

Nothing is uploaded in the background. Audio is not sent while the app is idle, while you record in the Studio, or
during a microphone test.

Temporary converted audio for file jobs is stored in the app cache folder. It is deleted after each job (if
*Delete temporary audio after transcription* is on) and at every app start.

Each provider's own data-use and retention policy applies to what you send them. Check your account settings with
OpenAI, Google and Anthropic.

## Provider details used by v1.0.0

Checked against the providers' official documentation on 2026-12-11. These were **not yet exercised with real keys**
(see `KNOWN_LIMITATIONS.md`).

### OpenAI
- File transcription: `POST https://api.openai.com/v1/audio/transcriptions` (multipart).
  - Default model: `gpt-transcribe`; custom words are sent as `keywords[]`, the language as `languages[]`.
  - `whisper-1` is requested with `verbose_json` plus segment timestamps, for SRT/VTT export.
  - Parts are at most 10 minutes of 16 kHz mono 16-bit audio, about 19 MB, under OpenAI's 25 MB file limit.
- Live transcription: `wss://api.openai.com/v1/realtime?intent=transcription`.
  - Transcription session with `audio/pcm` at 24 kHz, model `gpt-live-transcribe`, server turn detection off.
  - Voiscrption detects pauses locally and commits each phrase itself.
- Enhancement: `POST /v1/responses`.

### Google Gemini
- Live transcription: Live API WebSocket
  (`…GenerativeService.BidiGenerateContent`).
  - The key is passed as the `key` query parameter.
  - Model `gemini-transcribe-live-1`, input transcription in verbatim mode, 16 kHz PCM.
  - Supports session resumption when the server sends `goAway`.
- File transcription and enhancement: `models/{model}:generateContent` with inline audio. Parts are at most
  5 minutes (about 9.6 MB), under the 20 MB inline limit. The key is sent in the `x-goog-api-key` header.

### Anthropic Claude
- Enhancement only: `POST https://api.anthropic.com/v1/messages`.
  - Headers: `anthropic-version: 2026-10-21`; default model `claude-opus-5-5` with low effort.
  - Uses the server-side refusal fallback on models that support it.
- The transcript is passed inside `<transcript>` tags and treated as data, so instructions spoken in a recording are
  not followed.
- If Claude declines a request, you see a clear message and nothing is saved.
