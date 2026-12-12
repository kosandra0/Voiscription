# Known limitations (v1.0.0)

## Not yet verified against the real provider services

Version 1.0.0 was built and tested without access to real API keys. The following were implemented from the
providers' official documentation and covered by request/response unit tests, but **have not been exercised
against the live services**:

- OpenAI live transcription (Realtime API, transcription session, `gpt-live-transcribe`).
- Gemini live transcription (Live API, `gemini-transcribe-live-1`), including session resumption after the
  ~10-minute connection limit.
- File transcription with OpenAI and Gemini.
- Text enhancement with Claude, OpenAI and Gemini.
- Model listing used by **Test connection**.

Expect possible protocol issues the first time each provider is used. The app reports provider errors in plain
language and never saves a fake result.

## Text insertion (voice typing)

- Windows does not let a normal app type into an app running **as administrator** (UIPI). In that case nothing is
  typed. The text is copied to the clipboard if *Copy to clipboard if typing fails* is on.
- Password detection only recognises classic Windows password boxes (`ES_PASSWORD`). Password fields inside
  browsers and many modern apps cannot be detected. Don't dictate while a password field has focus.
- Some programs (games, remote-desktop windows, some terminals) may ignore or reorder simulated Unicode keystrokes.
- Text is typed only while the target window has focus. Voiscrption checks this immediately before typing. If you
  click into Voiscrption's main window, it gives focus back to your app. Windows can refuse that request; in that
  case nothing is typed and the text stays in Voiscrption (copy it from the Voice Typing page or the Library).
- While voice typing is active, `Esc` is reserved to cancel dictation, so it does not reach other apps until
  dictation stops.
- Typing happens only after a phrase is final, so there is a short delay after each pause.
- If a voice typing session ends with an error, nothing more is typed. Words already transcribed are kept in the
  library (if saving dictations is on) and, with *Copy to clipboard if typing fails* on, copied to the clipboard when
  some of them were not typed. A cancelled session is never saved or copied.

## Transcription

- **Timestamps / subtitles:** SRT and VTT export needs timestamps from the provider. OpenAI `whisper-1` returns them
  (that model is deprecated by OpenAI, with shutdown scheduled for 2027-02-26). `gpt-transcribe` and Gemini return
  text only, so subtitle export is disabled for those transcripts.
- **Gemini file model:** there is no default. `gemini-transcribe-1` is documented for Google Cloud project/region
  credentials rather than AI Studio API keys, so pick a model from the list your key returns.
- **FFmpeg is not included.** Without it, only WAV files and the app's own recordings can be transcribed.
- **The job queue is kept in memory.** Quitting cancels queued and running jobs. Finished transcripts are already
  saved; unfinished parts are discarded.
- A change to *Files transcribed at once* applies to the next file that starts; files already running are not
  interrupted. Low-resource mode always uses one at a time.
- Speaker labels (diarisation) are not supported in v1.0.0.

## Audio

- Only one feature can use the microphone at a time: recording, voice typing or the microphone test.
- On a busy or slow PC the audio driver can report short buffer glitches (xruns). These are counted and reported
  ("a little audio may be missing"); recording continues. This was observed on the reference Pentium G3240 PC
  with a debug build.
- Recordings are 16-bit mono WAV at the microphone's native rate. Other formats are not offered.
- If the app or PC stops during a recording, the next start repairs the file and lists it as *(recovered)*. Audio
  still in memory at the moment of the crash (a fraction of a second) is lost.

## Other

- Windows only. Tested on Windows 10 Enterprise 22H2 (build 19045).
- The installer is not code-signed, so Windows SmartScreen may warn on first run.
- No offline/local speech recognition: transcription always uses a cloud provider you configure.
- The app interface is English only. Transcription languages depend on the provider.
- While you record a new shortcut in Settings, Voiscrption's own global shortcuts are paused, until the field loses
  focus.
- The floating widget is created the first time it is shown, so its very first appearance takes a moment longer.
- Delete confirmations use Windows dialogs whose default button is the action (Enter deletes).
