# Privacy and provider notes

## What stays on your PC

- **Recordings:** WAV files in your recordings folder.
- **Transcripts, edits, enhanced versions, folders and favourites:** a local SQLite database
  (`%APPDATA%\com.voiscrption.desktop\voiscrption.db`).
- **Settings:** the same database.
- **Offline transcription:** audio is processed on your PC and is not uploaded. The speech engine and models are downloaded
  only after you confirm, from the Vosk project's official addresses, and their checksums are verified.
- **Provider status:** when a key, a connection or a live session was last verified, and the last error. No audio or words.
- **Logs:** `%APPDATA%\com.voiscrption.desktop\logs\`, capped at about 2 MB. Logs record events and error types.
  They never contain transcript text, audio or API keys. Provider error messages are scrubbed of anything that
  looks like a key before they are shown or logged.
- **Language labels:** worked out on your PC from the text when the provider does not name the language.
- **What Voiscription learned:** pairs of misheard and meant words, names and languages you use often, in the same database. You
  can see, delete and switch this off under *What Voiscription has learned from you*.
- **Transcription speed** per model, for the time estimate. Numbers only.
- **Statistics:** for each dictation and transcript the date, number of words, duration, languages, provider and the name of the
  app the text was typed into (for example "Google Chrome"). Never the words, the window title or the address of a page. You can
  turn it off and delete it on the *Statistics* page.
- **Voice typing timing metrics:** milliseconds and counts only, never words. The last 20 sessions are kept in
  memory and are not saved to disk.

If you turn off *Save dictations to the library*, dictated text is not stored at all. **Clear history** in the
Library deletes every transcript; recordings (audio files) are kept until you delete them.

## API keys

- Stored with Windows Credential Manager as generic credentials named `Voiscrption/api-key/<provider>`
  (openai, gemini, anthropic, groq, openrouter, qwen, huggingface, cloudflare), protected by your Windows account.
- The Cloudflare **account ID** is part of the address of every request. It is not a secret and is kept in the settings.
- Never written to the database, settings, logs or exports. The interface only learns whether a key exists.
- Sent only to the provider it belongs to, over HTTPS/WSS, using Windows' TLS stack (SChannel).
- **ChatGPT sign-in:** you sign in on OpenAI's page in your browser; the app never sees the password. Voiscription keeps a renewable
  sign-in token and a random number for this PC in Windows Credential Manager (`Voiscrption/sign-in/chatgpt/…`). Short-lived access
  tokens stay in memory. **Sign out** deletes the token and tells OpenAI to end it.
- **Remove key** deletes the credential. Choices that depended on it are cleared.

## Account and cloud sync (optional, 1.8.0)

Nothing about an account happens unless you sign in, and nothing of your data is sent until you turn **Sync with my account** on.
The account service is Supabase (database in Mumbai, India).

- **Sent when sync is on:** transcripts with their timed parts and translations; statistics; the list of recordings (names, lengths,
  sizes, dates); settings such as theme, languages, custom words and how text is corrected.
- **Never sent:** API keys and the ChatGPT sign-in, audio, file and folder paths, logs, microphone and shortcut settings, the choice of
  AI services.
- **Sign-in:** with email and password, Google, GitHub, Discord or Spotify, in your browser. The session is kept in Windows Credential
  Manager; the interface never sees it. Passwords are not stored by the app.
- **Who can read it:** each account reaches only its own rows (row level security). With two-step login on, a sign-in without the code
  reaches nothing. The owner of the service can see the database, as with any online service; data is not end-to-end encrypted.
- **Connecting accounts:** when two accounts both hold data you choose which stays; a copy of the other is first written to the
  `backups` folder next to the database.
- **Removing it:** *Cloud > Your data* downloads a copy, deletes the stored data, or deletes the account.
- **New versions:** the app asks GitHub once a day for the latest release. Nothing about you or your PC is sent. It installs by itself
  only if you turn *Update automatically* on; the download is checked against a signature.

## What is sent to providers, and when

| Action | Sent | To |
|---|---|---|
| Test connection | Your key (as authentication) and a request for the model list. Qwen: a connection that is opened and closed. No audio or text. | The provider being tested |
| Test live session | Your key and the session settings (model, language, custom words). The session is closed once confirmed. No audio. | The live provider you chose |
| Copy diagnostics | Nothing. The report goes to your clipboard and contains no keys, audio, transcript text or file paths. | – |
| English letters in the Library | Nothing for Indian scripts: they are written on your PC. For other scripts, and with *Improve with AI*, the text of the original. Never audio. | The AI enhancement provider you chose |
| About page | Nothing. A link opens your browser. | – |
| Noise cancellation and its preview | Nothing: both work on this PC. The preview is kept in memory only. | – |
| Voice typing | Microphone audio (cleaned first, if noise cancellation is on), from when you start until you stop or cancel. Your languages and custom words, and names and words it learned. | The live provider you chose (Gemini, OpenAI or Qwen). Nobody, with an offline model |
| Smart formatting (on by default, can be turned off), translation and English letters | Each recognised phrase as text, with up to 600 characters of the text before it, the languages you usually speak, and a short list of words and names it learned. With *Listen again* (on by default), also the audio of that phrase. | The live provider that transcribed it, or the one you chose under *Correct and translate with*. If that one is slow or at its limit, the text also goes to the live provider. Audio only to Gemini, and only if Gemini transcribed it; another writer gets Gemini's two versions as text. After an offline model: nobody, unless you choose a provider there |
| Transcribe a file or recording | Speech-only audio, converted to 16 kHz mono and split into parts. Languages, custom words and learned words. With translation, correction or English letters on, the finished text is sent once more, to the same provider or to the one under *Correct and translate with*. With *Tell speakers apart* and Gemini, a few seconds of each voice from earlier parts go along with every further part. The voice samples are kept in memory for the job only. | The file provider you chose (Gemini, OpenAI, Qwen, Groq, Cloudflare or Hugging Face). Nobody, with an offline model |
| Continue with ChatGPT | The name of the app, a random number for this PC and the permissions it asks for. | OpenAI |
| Translate in the Library | The text of the transcript version you chose. Never audio. | The AI enhancement provider you chose |
| Check of the internet connection | Nothing. Voiscription asks Windows. | – |
| AI enhancement | Only the text shown in the "Original" box the chosen instruction, and a short list of learned words. Never audio. | The enhancement provider you chose (Claude, OpenAI, ChatGPT plan, Gemini, Qwen, Groq, OpenRouter, Cloudflare or Hugging Face) |

Nothing is uploaded in the background. Audio is not sent while the app is idle, while you record in the Studio, or
during a microphone test.

Temporary converted audio for file jobs is stored in the app cache folder. It is deleted after each job (if
*Delete temporary audio after transcription* is on) and at every app start.

Each provider's own data-use and retention policy applies to what you send them. Check your account settings
with the provider. Google states that content sent on the Gemini API's free tier is used to improve its products, and that
content on the paid tier is not (read 2026-12-12). OpenRouter passes text, and Hugging Face text and audio, to the model's host, which has its own policy.

Voiscription does not use chat subscriptions of Claude or Gemini: Anthropic does not permit other apps to offer a sign-in with a Claude plan
(https://code.claude.com/docs/en/legal-and-compliance, read 2026-12-12), and a Gemini app plan does not include API access. A ChatGPT plan can be used for
text through OpenAI's official sign-in, which does not allow audio. Voiscription never automates the websites of these services and cannot see your chats.

## Provider details used by v1.6.0

Checked against the providers' official documentation between 2026-12-11 and 2026-12-13. See `KNOWN_LIMITATIONS.md` for what
has been exercised with real accounts.

### OpenAI
- File transcription: `POST https://api.openai.com/v1/audio/transcriptions` (multipart).
  - Default model: `gpt-transcribe`; custom words are sent as `keywords[]`, the language as `languages[]`.
  - `whisper-1` is requested with `verbose_json` plus segment timestamps, for SRT/VTT export.
  - Parts are at most 10 minutes of 16 kHz mono 16-bit audio, about 19 MB, under OpenAI's 25 MB file limit.
- Live transcription: `wss://api.openai.com/v1/realtime?intent=transcription`.
  - Transcription session with `audio/pcm` at 24 kHz, model `gpt-live-transcribe`, server turn detection off.
  - Voiscription detects pauses locally and commits each phrase itself.
- Enhancement: `POST /v1/responses`.
- ChatGPT plan: OAuth sign-in at `auth.openai.com` (PKCE, answer to `127.0.0.1` on this PC), then `GET /v1/models` and
  `POST /v1/responses` with `store: false`.

### Google Gemini
- Live transcription: Live API WebSocket
  (`…GenerativeService.BidiGenerateContent`).
  - The key is passed as the `key` query parameter.
  - Model `gemini-transcribe-live-1`, input transcription in verbatim mode, 16 kHz PCM.
  - Voiscription detects pauses itself (`automaticActivityDetection.disabled`) and sends `activityStart` and `activityEnd` around each
    phrase. Sound that comes while a phrase is being finished is kept and sent with the next one.
  - Supports session resumption when the server sends `goAway`. After an error it reconnects and resends unanswered audio.
- Second hearing of a phrase, when another provider writes: `gemini-transcribe-1` (up to 200 phrases a day), then `gemini-3.5-flash-lite`.
- Smart formatting, translation and English letters: `gemini-3.5-flash-lite` with minimal reasoning, then your chosen text model when that one is at its limit; `models/{model}:generateContent`.
- File transcription: `models/{model}:generateContent` with inline audio, default `gemini-transcribe-1` with
  `audioTranscriptionConfig` (verbatim, word times, speakers). At a limit, the next of `gemini-3.6-flash` and
  `gemini-3.5-flash-lite` goes on. Enhancement: the same address with text, default `gemini-3.6-flash`. Parts are at most
  5 minutes (about 9.6 MB), under the 20 MB inline limit. The key is sent in the `x-goog-api-key` header.

### Qwen Cloud
- Live transcription: WebSocket `/api-ws/v1/inference` on the host of the region you select, 16 kHz PCM.
- File transcription and enhancement: HTTPS to the same region. Text only, no timestamps.

### Groq
- File transcription: `POST https://api.groq.com/openai/v1/audio/transcriptions` with segment timestamps.
- Enhancement: Groq's chat completions endpoint.

### Cloudflare Workers AI
- Address: `https://api.cloudflare.com/client/v4/accounts/{account ID}/ai/…`
- File transcription: `run/@cf/openai/whisper-large-v3-turbo`, parts of 2 minutes inside the JSON request, with segment timestamps.
- Enhancement: `v1/chat/completions`. Connection test: `models/search`.

### Hugging Face
- File transcription: `POST https://router.huggingface.co/v1/audio/transcriptions`, parts of 5 minutes. Timestamps are asked for; if the host
  of the model has none, the text comes without them.
- Enhancement: `v1/chat/completions` at the same address. Connection test: `huggingface.co/api/whoami-v2`, then the public model lists. Your account
  name is in that answer; the app does not read or keep it.

### OpenRouter
- Enhancement only, through its chat completions endpoint. `:free` models need a key and have daily limits.

### Anthropic Claude
- Text only (enhancement, correcting, translating): `POST https://api.anthropic.com/v1/messages`.
  - Headers: `anthropic-version: 2026-10-21`; default model `claude-opus-5-5` with low effort.
  - Uses the server-side refusal fallback on models that support it.
- The transcript is passed inside `<transcript>` tags and treated as data, so instructions spoken in a recording are
  not followed.
- If Claude declines a request, you see a clear message and nothing is saved.
