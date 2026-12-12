// The in-app update log. User-facing wording only: no paths, names or internal records.
// Newest first. Times are India Standard Time.

export interface Release {
  version: string;
  build: number;
  date: string;
  title: string;
  added?: string[];
  improved?: string[];
  fixed?: string[];
  /** What is still unproven or missing in this build. */
  known?: string[];
}

export const RELEASES: Release[] = [
  {
    version: "1.3.0",
    build: 11,
    date: "2026-12-12",
    title: "Glass design, speakers in recordings, statistics and changes while you speak",
    added: [
      "Change your mind while you speak: original script or English letters, translation and correction now switch at once, also for the sentence you are speaking. No need to stop and start again.",
      "Speakers: recordings of meetings, interviews and calls are written as \"Speaker 1: …\", \"Speaker 2: …\", with Gemini. Voiscrption carries voice samples through a long file, so the same person keeps the same number. You can put in the real names in the Library.",
      "Listen again before writing: with Gemini, the text model hears each phrase as well as reading it. It finds misheard words, keeps Hindi and other languages as you said them, and follows your tone and accent. This uses more of your Gemini limits and can be turned off.",
      "Statistics: a page of its own with words, time, speed, languages and the apps you dictate into, by name. Only numbers are kept, on this PC, and you can delete them.",
      "Nine glass themes: Midnight, Lagoon, Dusk, Forest, Rosewood, Ember, Daylight, Mist and Blossom. Each has its own accent colour, or choose another one.",
      "Window buttons in five styles: Windows, traffic lights, glass pill, minimal, or the original Windows bar.",
      "Rounded corners for the window itself, from 0 to 24 px.",
      "A button next to the logo collapses the sidebar to its icons, for more room. Voiscrption remembers it.",
    ],
    improved: [
      "If you pause in the middle of a sentence and go on, the sentence goes on too: the full stop that was typed too early is taken back, if you have not touched the keyboard or mouse since.",
      "Your own instruction in AI Enhancement is now followed completely, for example \"turn this into professional English\". The box is larger and has examples.",
      "Translation keeps the feeling and the manner of what you said.",
      "The whole app has a calmer glass look with better contrast.",
    ],
    fixed: [
      "Recordings could lose moments of sound on a busy PC, with the message \"The computer could not keep up for a moment\". The microphone now has much more room, so short delays no longer cost sound.",
      "Lists and the player for recordings have the colours of the theme.",
      "The page \"Voiscrption could not start\" could appear while Windows was still asking for administrator rights.",
    ],
    known: [
      "Speakers, listening again and your own instructions were tested with simulated answers only, not yet with a real account.",
      "Very similar voices, or people talking over each other, can get the wrong speaker number.",
      "Statistics know the app only for text dictated from this version on.",
    ],
  },
  {
    version: "1.2.0",
    build: 10,
    date: "2026-12-12",
    title: "Translator, full grammar correction, and an app that learns from you",
    added: [
      "Translator: speak in your own language and have the text written in another one. Choose from 58 languages under \"Translate into\" on the Voice Typing page, or for files on the Transcribe Files page. The Library keeps the original too.",
      "Write in English letters: choose \"English letters\" to get \"Main abhi so raha hun\" instead of Devanagari. It works for Hindi, Bengali, Odia, Marathi and every other language.",
      "Full grammar correction: Voiscrption writes what you meant in correct sentences, in any language. Choose \"Small fixes\" to keep your own wording.",
      "Misheard words are corrected from the sentence around them.",
      "Voiscrption learns from you. Correct a misheard word in the Library and it remembers it. It also learns the names and languages you use often. You can see, change and forget everything it learned.",
      "Voice typing stops by itself after 2 minutes without speech. You can change the time or turn this off.",
      "Files show about how much time is left, once a model has finished its first part. Files in the queue are now at the top of the page.",
      "AI Enhancement: correct grammar and misheard words, translate, write in English letters or in the original script.",
      "Gemini 3.5 Transcribe Live can be chosen for voice typing.",
    ],
    improved: [
      "AI Enhancement is built to answer in seconds: less waiting for the model to think, and long texts are worked on in parts side by side. It shows the time while you wait and how long it took.",
      "\"Transcribe with\" on the Voice Typing and Transcribe Files pages switches between offline and cloud. You do not need to remove the offline model.",
      "File transcripts can be corrected or translated automatically when they are ready.",
      "Chinese and Japanese sentences are joined without a space between them.",
    ],
    fixed: [
      "Language labels: Hindi written in English letters is no longer taken for Spanish, French or Indonesian, and short Spanish sentences are found. Older file transcripts get the corrected labels too.",
      "AI Enhancement could take minutes for one sentence. If the chosen Gemini model is slow or busy, the quick Gemini model now helps out, and no request waits without a limit.",
    ],
    known: [
      "Translation and grammar correction need a cloud provider with a text model. Offline models cannot do them.",
      "Translation, full correction and English letters were tested with simulated answers only, not yet with a real account.",
      "A text model can still get a word wrong. The recognised words are always kept in the Library.",
    ],
  },
  {
    version: "1.1.0",
    build: 9,
    date: "2026-12-12",
    title: "New app icon",
    improved: ["Voiscrption has a new logo: in the app, the taskbar, the system tray and the installer."],
  },
  {
    version: "1.1.0",
    build: 8,
    date: "2026-12-12",
    title: "Offline voice typing, more providers and voice typing that keeps going",
    added: [
      "Offline voice typing and file transcription on this PC. No account and no API key: download a speech model for your language once (most are 30 to 60 MB, plus a 14 MB engine the first time). 28 models: English (India), English (US), Hindi and 25 more languages.",
      "Smart formatting for cloud voice typing: each phrase gets punctuation, quotation marks around what somebody says, and small grammar fixes before it is typed. If the result is slow or is not the same phrase, your words are typed as recognised. You can turn it off.",
      "Type into administrator apps, such as an administrator PowerShell: an option that starts Voiscrption as administrator. Windows asks you each time.",
      "The Library shows which languages each transcript is in.",
      "Choose where your words go: the selected text box in any app, or Voiscrption only. It is on the Voice Typing page and in Settings.",
      "Your own shortcuts can be set on the Voice Typing page too, not only in Settings.",
      "Three more cloud providers: Groq for files and text, Qwen Cloud for voice typing, files and text, and OpenRouter for text, including its free models.",
      "AI Providers & Models page with search, filters, cost labels, a model picker and links to each provider's official pages.",
      "Test live session: checks that a provider accepts a voice typing session without sending any audio.",
      "Copy diagnostics: a plain-text report about the last session with no keys, audio or words from your transcript.",
      "Five separate status levels for live providers, from \"key saved\" to \"speech test completed\", each with its time.",
      "Try again, and switch to another ready provider, when voice typing stops because of a problem.",
      "This Update Log.",
    ],
    improved: [
      "\"Listening\" and the timer appear only when the provider is ready. Until then you see which step is running, and what you say is kept on this PC.",
      "If a provider does not answer, voice typing stops after a fixed time and says how far it got.",
      "You can name several expected languages, for example Hindi and English, so that switching while you speak is followed better.",
      "Lighter in the background: windows hidden in the tray stop drawing and give memory back to Windows, and live text no longer redraws the whole page.",
      "Everything you dictate is saved to the library, also when you cancel or a session stops because of a problem. You can turn this off.",
      "Voice typing that starts from the Voiscrption window follows you: click into a text box and your words are typed there.",
      "If Windows blocks typing into an administrator app, Voiscrption says so and copies the text for you when you stop.",
      "Voice typing reconnects when the provider ends a connection that has reached its time limit.",
      "Corner radius has a live preview, its value beside the slider and its own Reset button.",
      "Violet is the accent colour for new installations. Your saved colour does not change.",
      "Models whose purpose is unknown are listed separately and can no longer be picked by accident.",
    ],
    fixed: [
      "AI Enhancement with Gemini failed with \"Developer instruction is not enabled\", because an agent model that cannot edit text had been chosen. Such models are no longer offered, and Gemini 3.6 Flash is used instead.",
      "Voice typing stopped when Gemini was overloaded (\"high demand\", code 1011). It now reconnects several times and sends the unanswered audio again. Words are lost only if the provider stays unavailable.",
      "Hold to talk typed nothing, because the session closed before the text of a short phrase arrived. It now waits for the text and types it when you release the keys.",
      "Hold to talk stopped at once while an administrator app was in front, because Windows hides the keys from normal apps. It now says so.",
      "The widget's Open button did nothing when another window was in front.",
      "Gemini voice typing could wait for about 15 seconds and then stop, because the app ignored messages sent as binary data.",
      "Words already confirmed stay on screen when a session ends with an error.",
    ],
    known: [
      "Gemini voice typing has worked in real use. The other cloud providers have not been tested with real accounts.",
      "Smart formatting has been tested only with simulated answers, not with a real account. Language labels are partly estimates and can be wrong for very short texts.",
      "The speed and accuracy of offline models have been measured only for English. There is no offline Bengali or standard Arabic model.",
    ],
  },
  {
    version: "1.0.0",
    build: 7,
    date: "2026-12-12",
    title: "Large libraries and job limits",
    improved: [
      "\"Files transcribed at once\" takes effect without restarting the app.",
      "Timed segments of a transcript are built only when you open them.",
    ],
  },
  {
    version: "1.0.0",
    build: 6,
    date: "2026-12-12",
    title: "Readable errors",
    improved: ["Gemini live errors are told apart: wrong key, quota, model access or connection."],
    fixed: ["The floating widget hid an error after about a second. It now stays for eight seconds."],
  },
  {
    version: "1.0.0",
    build: 5,
    date: "2026-12-12",
    title: "Voice typing accuracy and accessibility",
    improved: [
      "Text fields, lists and switches have clearly visible outlines in both themes.",
      "The live preview shows phrases in the order they are typed.",
    ],
    fixed: [
      "Unconfirmed words could come back after the phrase was confirmed, and delay the end of a session.",
      "Confirmed words could be lost when a session ended with an error.",
      "The narrow sidebar showed a sideways scrollbar in very small windows.",
    ],
  },
  {
    version: "1.0.0",
    build: 4,
    date: "2026-12-11",
    title: "New look and lower memory use",
    added: [
      "Recordings interrupted by a crash or power cut are recovered.",
      "Provider status separates a saved key from a tested connection.",
    ],
    improved: [
      "Redesigned dark and light themes, with every corner following your corner radius setting.",
      "The floating widget is created only when needed. Memory in use when idle fell from about 404 MB to 342 MB.",
      "Dialogs keep keyboard focus inside and return it when they close.",
    ],
    fixed: [
      "Importing several files where one was invalid left the others queued while showing an error.",
      "The widget shortcut could show the widget but not hide it.",
      "Recording a shortcut that was already in use triggered it.",
      "Dialogs moved the cursor back to the first field while you were working.",
      "A busy button could be pressed twice.",
    ],
  },
  {
    version: "1.0.0",
    build: 3,
    date: "2026-12-11",
    title: "Safer typing",
    fixed: [
      "Text is typed only if the intended window still has focus at that moment. Otherwise it stays in the app.",
      "A provider error during voice typing was shown twice.",
      "In \"Insert when stopped\" mode, words were lost if the session ended with an error.",
    ],
  },
  {
    version: "1.0.0",
    build: 2,
    date: "2026-12-11",
    title: "First version",
    added: [
      "Voice typing into any Windows app with a global shortcut, hold-to-talk and a floating widget.",
      "Recording Studio with pause, playback and automatic saving.",
      "Transcription of audio and video files, with progress, cancel and retry.",
      "Library with search, favourites, editing and export to text, Markdown, SRT and VTT.",
      "AI Enhancement that never changes your original text.",
      "OpenAI, Google Gemini and Anthropic Claude with your own API keys, stored in Windows Credential Manager.",
      "Themes, accent colours, corner radius, density and animation settings.",
    ],
    fixed: [
      "The window went blank after switching pages.",
      "A short microphone glitch no longer stops a recording.",
      "A failed shortcut start is now shown on the widget when the window is hidden.",
    ],
  },
];
