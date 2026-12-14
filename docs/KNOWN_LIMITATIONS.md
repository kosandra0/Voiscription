# Known limitations (v1.6.0)

## Account, sync and updates (1.8.0)

- Signing in, syncing, connecting accounts and two-step login are tested against a stand-in service and, for the database rules, with
  made-up users. They have **not** been tried end to end with real accounts.
- Recordings' audio is not synced, and recordings made on another PC are not shown here: only their names are kept in the account.
- Statistics removed on one PC stay on the other PCs that already have them.
- Confirmation and password emails: the free email sender of the account service reaches only a few addresses. A mail service has to be
  set up before email sign-up works for everybody. Google, GitHub, Discord and Spotify do not need it.
- Signing in with Spotify works only for the accounts listed in the Spotify developer app (at most 5). Google shows a warning until its
  app is published.
- The free plan of the account service pauses after 7 days without use and holds 500 MB.
- Data in the account is not end-to-end encrypted.
- **Start with Windows** adds an entry for the current user only (no administrator rights). With "Run as administrator" also on, Windows asks
  for permission every time you sign in. Turning the setting off removes the entry.
- Voice typing with some providers: if no words at all come back 8 seconds after a pause, the connection is renewed and the last words are sent
  again. This was added because text sometimes appeared only after speaking again; it has not been measured with every provider.
- Signing in with Spotify can fail with "Error getting user email from external provider" while the Spotify app is in development mode: the
  Spotify account must be listed under User Management in the Spotify developer dashboard and needs an email address. Each way of signing in
  writes what happened to `sign-in.log` in the log folder.
- **Windows warning:** Windows SmartScreen may say that the publisher of the installer is unknown. The installer is not signed with a paid code
  signing certificate, and a new program has no reputation yet. Download it only from the official Releases page. The source code is public.
- Updating from 1.7.0 to 1.8.0 is done by hand; automatic updates work from 1.8.0 on.

## Not yet verified against the real provider services

- **Verified in real use:** with Gemini: voice typing, translation while dictating, file transcription, and AI Enhancement of a
  short text.
- **Not exercised with a real account:** everything with OpenAI, Qwen, OpenRouter, Claude, Cloudflare and Hugging Face, and transcribing or
  correcting with Groq. They follow the providers' official documentation and are covered by request/response tests with simulated servers. On
  2026-12-13 the app reached the real address of each of them with a made-up key, and each refused the key as expected. That proves the
  address and the form of the request, not that a transcript comes back.
- **How accurate voice typing is** was measured in 1.6.0 with computer voices in artificial room noise (English, Spanish and both mixed), not with
  people. Clear phrases came back without a mistake; very fast, quiet speech in strong noise still had wrong words. No engine is always right.

- **Noise cancellation** (1.7.0) removes noise; it cannot pull one voice out of another that is as loud at the microphone. *Focus on my voice*
  turns down sound at least about 13 dB quieter than you, once you have spoken. Measured with computer voices and the offline English model:
  recognition while you speak was about the same with and without it. With others talking in your pauses, *Focus on my voice*
  gave fewer errors than no cancellation, but *Remove noise* gave far more, because it makes their speech clearer too. It was not measured with a cloud provider or with people.
- **Tried with a real Gemini account in 1.3.0:** changes while you speak, sentences that go on after a pause, Hindi, your own
  instruction, and speakers in a 3-minute call with two people. Long meetings with many people are untested.
- **Used with a real account since 1.5.0:** a 17-minute call with `gemini-transcribe-1` after another Gemini model had reached its limit, its
  translation, its subtitles, and correcting phrases with a ChatGPT plan.
- **Text came late in 1.3.0** (10 to 20 seconds after the last sentence). 1.4.0 tells Gemini when you pause and waits less for the
  text model. This was tested with simulated answers; the time with a real account has not been measured.
- **Continue with ChatGPT** was used with a real account for AI enhancement in 1.4.0. It is a preview by OpenAI for open-source apps,
  and OpenAI does not say in which countries it works. **It takes no audio**, so a ChatGPT plan cannot transcribe voice typing, files or
  recordings. It can correct and translate them.
- **Signing in with a Claude plan is not possible.** Anthropic does not permit other apps to offer it. Claude works with an API key,
  for text only: Claude does not take audio.

The app reports provider errors in plain language and never saves a fake result.

## Smart formatting, translation and English letters

- It needs a text model: that of the provider that transcribes (Gemini and Qwen have one set; for OpenAI choose one under AI
  Providers), or the one chosen under *Correct and translate with*. After offline models it is used only if you choose one there.
- A ChatGPT plan or Claude needs a few seconds for each phrase. After 4 seconds Gemini is asked too, if it recognises the speech;
  after 7.5 seconds the phrase is typed as recognised.
- **Letters:** each phrase is checked for Hindi, Bengali and other Indian languages in English letters, and asked about once more if
  needed. The check knows common words, so a phrase of rare words only can slip through.
- Offline models cannot translate by themselves. Voice typing then does not start and says why. English letters work offline for Indian
  scripts only, with simple letter rules, so some spellings differ from what you would type.
- Each phrase waits for the text model, usually about a second. After about 2 seconds a second model is asked too, and after about 4
  seconds (8 when translating) the phrase is typed as recognised. A phrase that could not be translated is typed as you said it, with a message.
- Each phrase is translated with the text before it, not with what you say next. Long sentences split by a pause can read less
  smoothly than a translation of the whole text. *Translate* on the AI Enhancement page handles the whole text at once.
- **Listen again** needs Gemini as the speech engine. The audio of each phrase is sent a second time, which uses more of your limits and can
  take a moment longer. If it is slow, the phrase is corrected without it. With another writer, `gemini-transcribe-1` listens for up to 200 phrases a
  day, then `gemini-3.5-flash-lite`, which is a little less exact.
- **Changes while you speak** apply to translation, letters and correction, from the phrase being written on. Text that is already
  typed stays as it is. Another provider, model or language is used from the next start.
- **A sentence that goes on after a pause:** the full stop is taken back only in the same window and only if you have not used the
  keyboard or mouse since. Otherwise the text goes on as a new sentence. Offline models write no full stops.
- It uses extra requests, which count towards the provider's limits. A model at its limit rests and another one is used. If all are
  at their limit, your words are typed as recognised, and a message says so at most once an hour.
- A text model can still change a word you did not want changed. The recognised words are kept as *Original* in the Library.

## AI Enhancement

- A line of text should take a few seconds; the provider's speed decides. With Gemini, if your chosen model has not answered
  after about 3 seconds (a little longer for long texts) or is busy, `gemini-3.5-flash-lite` is asked too and the first answer is
  used. The page says which model answered. This can use one more request.
- Long texts are worked on in parts, three at a time, except for notes, emails, summaries, action items and your own
  instruction, which need the whole text at once.
- A request ends after 20 seconds to 3 minutes, depending on the length of the text.

## Languages

- With Gemini, leave the language on *Automatic* if you mix languages. Naming one helps if you speak only that one. The provider
  decides which script it writes; smart formatting repairs it.
- Language labels in the Library come from the provider when it names the language, otherwise from an estimate on your PC.
  Very short or mixed texts can be labelled wrongly or not at all.

## Learning

- It learns from words you correct in the Library, and from names and languages that come up in several dictations. It does not
  train the speech model: what it learned is given to the provider as hints, and *Always* corrections are replaced on your PC.
- It does not see corrections you make in other apps.

## Offline transcription

- The models are small. They work well for clear dictation but are less accurate than cloud models. Their text has no
  punctuation or capital letters.
- Each model understands one language. Custom words are not used.
- English (India) and English (US) ran about three times faster than real time on the reference Pentium G3240, measured
  with one synthetic speech clip. Speed and accuracy with **Hindi speech have not been measured**; it may fall behind on
  older PCs.
- If the PC cannot keep up, the app shows how far behind it is. Audio waits in memory and is not dropped silently.
- 28 models are offered. Each was loaded and run once with a short English clip, which proves that it works but says nothing
  about its accuracy. Some (for example Japanese, French, Chinese and Gujarati) may be slower than speech on an older PC.
- There is no offline Bengali, Ukrainian, Swedish or standard Arabic model: none exists, its licence is not stated, or it
  needs too much space.

## Providers

- Qwen keys work only in the region where they were created. Its long-file models need a public web address for the file,
  so they cannot be used here.
- Groq, OpenRouter, Hugging Face and Cloudflare have no live voice typing in this app.
- Hugging Face passes each request to a host with limits of its own. Timestamps depend on that host.
- Cloudflare: only Whisper Large v3 Turbo is used for files; its other speech models need another form of request.
- The app does not know your remaining free quota and does not estimate charges.

## Text insertion (voice typing)

- Windows does not let a normal app type into an app running **as administrator** (UIPI). Turn on *Type into administrator
  apps* to start Voiscription as administrator; Windows asks you each time. Without it nothing is typed there, and the text
  is copied to the clipboard if *Copy to clipboard if typing fails* is on.
- Hold to talk does not work while an administrator app is in front, unless Voiscription runs as administrator too. Windows
  hides the keys. The app says so; the start/stop shortcut still works.
- While Voiscription runs as administrator, files cannot be dragged into it from Explorer (use *Choose files*). Opening it
  a second time shows a message that points to its tray icon.
- Password detection only recognises classic Windows password boxes (`ES_PASSWORD`). Password fields inside
  browsers and many modern apps cannot be detected. Don't dictate while a password field has focus.
- Some programs (games, remote-desktop windows, some terminals) may ignore or reorder simulated Unicode keystrokes.
- Text is typed only while the target window has focus. Voiscription checks this immediately before typing. If you
  click into Voiscription's main window, it gives focus back to your app. Windows can refuse that request; in that
  case nothing is typed and the text stays in Voiscription (copy it from the Voice Typing page or the Library).
- While voice typing is active, the cancel key (`Esc`, or the one you chose) does not reach other apps.
- **Words typed before the provider confirmed them:** after a pause of about 2 to 3 seconds without an answer, and when you cancel, the
  words recognised so far are typed. If the provider corrects them later, only new words are added; typed ones stay.
- Typing happens after a phrase ends, so there is a short delay after each pause.
- If a voice typing session ends with an error, nothing more is typed. Words already transcribed are kept in the
  library (if saving dictations is on) and, with *Copy to clipboard if typing fails* on, copied to the clipboard when
  some of them were not typed. A cancelled session is saved to the library.
- When a provider drops the connection or is overloaded, Voiscription reconnects several times and sends the audio that had
  no answer again (up to 60 seconds). If the provider stays unavailable, the session ends with the reason.

## Transcription

- **Time left** for files is an estimate from earlier files with the same model. It is not shown before the first part is done,
  and it depends on the provider's speed.
- **Subtitles** are divided and joined so that they can be read: at most two lines of about 42 letters, shown for a second or longer where there is
  room. When one is divided, the time in the middle is estimated from the length of the text.
- **Timestamps / subtitles:** SRT and VTT export needs timestamps from the provider. Offline models, Groq, Cloudflare and OpenAI
  `whisper-1` return them (`whisper-1` is deprecated by OpenAI, with shutdown scheduled for 2027-02-26), and so does
  `gemini-transcribe-1`. `gpt-transcribe` and the other Gemini models return text only, so subtitle export is disabled for those transcripts.
- **Gemini file model:** the default for new installations is `gemini-transcribe-1`; an earlier choice is kept, and the page offers the
  new one. When a model is at its limit, the next one goes on, so one transcript can come from two models. The Library names both. Agent models such as `antigravity-preview` are not offered because they refuse these requests.
- **Daily limits** of Gemini start again at midnight US Pacific time. The time in the message is calculated for your time zone and can be
  an hour off in summer.
- **FFmpeg is not included.** Without it, only WAV files and the app's own recordings can be transcribed.
- **The job queue is kept in memory.** Quitting cancels queued and running jobs. Finished transcripts are already
  saved; unfinished parts are discarded.
- A change to *Files transcribed at once* applies to the next file that starts; files already running are not
  interrupted. Low-resource mode always uses one at a time.
- **Speakers:** Gemini tells them apart by ear; the app sends it a few seconds of each known voice with every further part, so the
  numbers stay the same through a long file. Very similar voices, people talking over each other and noisy rooms lead to mistakes,
  and the more people there are, the more likely they become. It remembers up to 20 voices. With OpenAI, speakers are named only
  with a "diarize" model and only in recordings short enough for one part. Other providers and offline models write one text.

## Audio

- Only one feature can use the microphone at a time: recording, voice typing or the microphone test.
- If the PC is so busy that the microphone's half-second buffer overflows, a little sound is lost. This is counted and reported
  ("a little audio may be missing"); recording continues. Before 1.3.0 the buffer was much smaller, and this happened on the
  reference PC. In 1.3.0 a 44-second recording with three programs using all of the CPU had no gap.
- Recordings are 16-bit mono WAV at the microphone's native rate. A copy can be saved as MP3, M4A or FLAC; that needs FFmpeg.
- **Playing a file in the Library** uses the player of the Windows web view. It knows MP3, M4A, WAV, FLAC, OGG, MP4 and WebM, but not for
  example AVI or WMA. A file that was moved or deleted cannot be played or transcribed again.
- If the app or PC stops during a recording, the next start repairs the file and lists it as *(recovered)*. Audio
  still in memory at the moment of the crash (a fraction of a second) is lost.

## Other

- **A paused voice typing session stays connected** and sends silence, which counts towards the limits of providers that bill by time. It ends
  after 15 minutes (or after your own time without speech, if that is longer).
- **No internet connection** is what Windows reports. Behind a strict firewall or VPN, Windows can be wrong; the message can be closed, and
  voice typing is refused only when there is no network at all.
- **Shortcuts with the number pad** work while Num Lock is on. Keys that Windows does not pass on, such as Fn, cannot be used.

- **Statistics** know the app only for text dictated with 1.3.0 or later. "Time saved" compares with typing 40 words a minute.
- With rounded corners the window has no shadow. Choose *Original Windows bar* for the frame that Windows draws.
- Windows only. Tested on Windows 10 Enterprise 22H2 (build 19045).
- The installer is not code-signed, so Windows SmartScreen may warn on first run.
- The app interface is English only. Transcription languages depend on the provider.
- While you record a new shortcut in Settings, Voiscription's own global shortcuts are paused, until the field loses
  focus.
- The floating widget is created the first time it is shown, so its very first appearance takes a moment longer.
- **Translations in the Library** are made by the AI enhancement provider in parts. A part that fails stays in the original language,
  and the app says how many. SRT and VTT export is for the original and for English letters.
- **English letters in the Library:** your PC spells Indian scripts with simple letter rules, so some words look different from what you would
  type. *Improve with AI* corrects that in the text, not in the subtitles. If you edit the original, the version offers to be made again.
