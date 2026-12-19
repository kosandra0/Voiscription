// The text of the Guide page. {toggle}, {talk}, {widget} and {cancel} are replaced with the user's own shortcuts.
import type { Page } from "../store";

export interface Topic {
  title: string;
  /** Paragraphs. */
  text?: string[];
  /** Things to do, in this order. */
  steps?: string[];
  /** Facts without an order. */
  points?: string[];
  /** The page where this is done. */
  go?: { page: Page; label: string };
}

export interface Section {
  id: string;
  title: string;
  intro: string;
  topics: Topic[];
}

export const GUIDE: Section[] = [
  {
    id: "start",
    title: "Start here",
    intro: "Five minutes from a fresh installation to your first dictated sentence.",
    topics: [
      {
        title: "What Voiscription does",
        text: [
          "It turns speech into text in three ways. Voice Typing writes what you say into any program: a chat, a document, a browser. Recording Studio records you and can write the recording down. Transcribe Files does the same for audio and video files you already have.",
          "Everything that was recognised is kept in the Library on your PC, where you can read, correct, translate and export it.",
        ],
      },
      {
        title: "Choose who recognises your speech",
        text: ["Voiscription needs a speech engine. You can have both kinds and switch at any time."],
        points: [
          "Google Gemini (recommended). Most accurate, understands many languages in one sentence, has a free tier. Needs internet and a free API key.",
          "Offline, on this PC. Free, private, no account. Less accurate, one language per model, and no punctuation.",
          "OpenAI and Qwen also work for voice typing with an API key. For files there are Groq, Cloudflare and Hugging Face as well. OpenAI and Hugging Face cost money.",
        ],
        go: { page: "providers", label: "Open AI Providers" },
      },
      {
        title: "Connect Gemini with a free key",
        steps: [
          "Open AI Providers and find Google Gemini. Press Connect.",
          "Press Get a key. Your browser opens Google AI Studio. Sign in with a Google account.",
          "Press Create API key there, and copy the key.",
          "Paste it into Voiscription and press Save. The connection is tested at once, without sending any audio.",
          "At the top of the page, under Models in use, choose Google Gemini for Voice typing and for Files and recordings.",
        ],
        text: ["The key is like a password: do not send it to anybody. Voiscription keeps it in Windows Credential Manager and never shows it again."],
        go: { page: "providers", label: "Open AI Providers" },
      },
      {
        title: "Or work offline",
        steps: [
          "Open AI Providers and go down to Speech models on this PC.",
          "Search for your language and press Download. Most models have 30 to 60 MB. The first time, a 14 MB speech engine comes with it.",
          "Press Use for voice typing and files at the top of the page.",
        ],
        go: { page: "providers", label: "Open AI Providers" },
      },
      {
        title: "Dictate your first sentence",
        steps: [
          "Open Notepad, or click into any other text box.",
          "Press {toggle}. The small widget appears. Wait until it says Listening.",
          "Say a sentence and pause. It is typed where your cursor is.",
          "Press {toggle} again to stop.",
        ],
        go: { page: "voice", label: "Open Voice Typing" },
      },
    ],
  },
  {
    id: "voice",
    title: "Voice Typing",
    intro: "Speak instead of typing, in any Windows program.",
    topics: [
      {
        title: "Start, stop and end at once",
        points: [
          "{toggle} starts and stops. When you stop, the last words are still finished and typed.",
          "{cancel} ends at once and types what has been recognised so far. Press it again to stop all waiting. It works only while voice typing runs, so other programs keep the key the rest of the time.",
          "Hold {talk} while you speak, and let go to finish. Turn this on with Enable hold-to-talk.",
          "Pause stops listening without ending voice typing, for a telephone call perhaps. Go on continues. The button is in the widget and on the Voice Typing page.",
          "The microphone button on this page, the widget and the menu of the tray icon do the same.",
          "Voice typing stops by itself after two minutes of silence, or after 15 minutes of pause. You can change the first time.",
        ],
        go: { page: "voice", label: "Open Voice Typing" },
      },
      {
        title: "Where and when the words are typed",
        points: [
          "Put the text in: the app you are using, or only in Voiscription, where you can copy it.",
          "When: each phrase as you speak, or everything once at the end.",
          "If I switch to another app: decide whether the text follows you or stays with the first window.",
          "Copy to clipboard if typing fails: some programs do not accept typed text. Then press Ctrl+V to insert it.",
        ],
        text: ["Grey italic words on the page and in the widget are still being recognised. Only confirmed words are typed."],
      },
      {
        title: "Speak so that it understands you",
        points: [
          "Speak at your normal speed, in whole sentences. Single words are hard to recognise without their sentence.",
          "Pause for a moment at the end of a thought. That is when a phrase is sent, corrected and typed.",
          "Keep the microphone a hand's width from your mouth. The level bar should move clearly while you speak, and stay low when you are silent.",
          "Turn off music and the sound of videos, or use a headset.",
          "In a noisy place, turn on Noise cancellation under Settings, Microphone: Focus on my voice if people are talking, Remove noise for a fan or hiss. Record a preview there to hear what it does.",
          "Add names and special terms under Custom words, one per line.",
          "If you speak one language only and it is misheard, name it under Languages you speak. If you mix languages with Gemini, leave it on Automatic.",
        ],
        go: { page: "settings", label: "Test the microphone" },
      },
      {
        title: "Smart formatting: grammar, punctuation, misheard words",
        text: [
          "After a phrase is recognised, a text model reads it and repairs it before it is typed. Full grammar writes correct sentences: \"yesterday I go to market\" becomes \"Yesterday I went to the market.\" Small fixes keeps your wording.",
        ],
        points: [
          "Listen again before writing lets Gemini hear the phrase a second time. It finds most misheard words and uses more of your limit. With a ChatGPT plan or Claude as the writer, only Gemini gets the sound; the writer compares both versions.",
          "Best quality first asks your chosen, stronger model before the quick one. Leave it off if the text arrives late.",
          "The words as they were recognised are always kept in the Library as Original.",
        ],
        go: { page: "voice", label: "Open Voice Typing" },
      },
      {
        title: "Write Hindi in Hindi, or in English letters",
        text: [
          "Write in: Original script gives every language its own letters, also when you change language in the middle of a sentence: मुझे chicken biryani खाना है, but I do not want it now.",
          "Write in: English letters writes everything with the English alphabet: Mujhe chicken biryani khana hai, but I do not want it now.",
        ],
      },
      {
        title: "Speak one language, write another",
        steps: ["Open Voice Typing.", "Under Translate into, choose the language you want to write.", "Speak in any language. The text is typed in the one you chose.", "Choose Do not translate to go back."],
        text: ["You can change this while you speak. The Library keeps the original and the translation."],
        go: { page: "voice", label: "Open Voice Typing" },
      },
      {
        title: "The floating widget",
        points: [
          "A small bar that stays on top and never takes the cursor away from your program. Show or hide it with {widget}.",
          "It shows the time, your words and the sound level. Drag it wherever you like.",
          "Change its size, from 60 to 130 percent, on the Voice Typing page. Small widget leaves out the words, so that it covers less.",
        ],
      },
      {
        title: "Type into programs that run as administrator",
        text: [
          "Windows does not let a normal program type into one that runs as administrator. Turn on Type into administrator apps, and Voiscription starts as administrator too. Windows asks you to allow it each time. While it does, files cannot be dragged in from Explorer: use Choose files.",
        ],
      },
    ],
  },
  {
    id: "shortcuts",
    title: "Keyboard shortcuts",
    intro: "They work in every program, also when the Voiscription window is closed.",
    topics: [
      {
        title: "Your shortcuts now",
        points: ["Start or stop voice typing: {toggle}", "Hold to talk: {talk}", "Show or hide the widget: {widget}", "End voice typing at once: {cancel}"],
        go: { page: "voice", label: "Change shortcuts" },
      },
      {
        title: "Change one",
        steps: ["Open Voice Typing and go to Shortcuts.", "Click the shortcut.", "Press the new keys together, for example Alt and the dot of the number pad.", "Backspace removes a shortcut. Esc leaves it as it was."],
        points: [
          "Letters, numbers, the number pad, arrows and signs need Ctrl, Alt or Win with them. F1 to F24 and media keys work alone.",
          "The keys of the number pad are different from those above the letters, so you can use both.",
          "Keys of the number pad work only while Num Lock is on.",
          "If a message says that another program uses the shortcut, choose a different one.",
        ],
      },
    ],
  },
  {
    id: "files",
    title: "Files and recordings",
    intro: "Turn meetings, calls, lectures, voice messages and videos into text.",
    topics: [
      {
        title: "Transcribe a file",
        steps: [
          "Open Transcribe Files. Check Transcribe with: Gemini is the most accurate.",
          "Drop the file on the page, or press Choose files. You can add several.",
          "Follow the progress in the queue. You can go on working, but do not quit Voiscription: the queue is not kept.",
          "Press Open transcript when it is done.",
        ],
        points: [
          "WAV files work at once. For MP3, M4A, MP4, MKV and others, the free program FFmpeg is needed. Choose its folder in Settings under Media.",
          "Long files are split at quiet moments and sent part by part.",
        ],
        go: { page: "files", label: "Open Transcribe Files" },
      },
      {
        title: "A file stops with a limit or quota message",
        text: [
          "The free tier of Gemini allows a certain number of requests per minute and per day, counted for each model. Voiscription changes to the next Gemini model by itself when one is used up, and waits when the limit is only per minute.",
        ],
        steps: [
          "Nothing is lost: finished parts are kept.",
          "If every model is used up for the day, the message tells you when the limits start again. Press Retry then.",
          "To go on at once, choose another provider under Transcribe with, for example Offline, and press Retry.",
        ],
      },
      {
        title: "Who said what",
        steps: ["Turn on Tell speakers apart on the Transcribe Files page.", "Transcribe the recording with Gemini.", "Open it in the Library. Press a speaker's name to put in the real one. It changes everywhere in the text."],
        text: ["Very similar voices and people who talk at the same time can be mixed up."],
      },
      {
        title: "Record yourself or a meeting",
        steps: ["Open Recording Studio and press the record button.", "Pause and go on as you need. Stop when you are done.", "Press Transcribe beside the recording. When it is ready, the same place has a button that opens the text.", "To send a recording to somebody, save a copy as MP3 with the download button beside it."],
        text: ["It records the microphone, not the sound of the PC. Recordings are WAV files on your PC. If the PC stops during a recording, it is repaired at the next start. Ask people before you record them."],
        go: { page: "studio", label: "Open Recording Studio" },
      },
    ],
  },
  {
    id: "library",
    title: "Library",
    intro: "Everything you dictated, recorded and transcribed.",
    topics: [
      {
        title: "Find, read and correct",
        points: [
          "Search looks through titles and texts. Filter by date, provider and source; use favourites and folders to keep order.",
          "Click into the text to correct it. Changes are saved by themselves. If you correct a misheard word, Voiscription remembers it and writes it correctly next time.",
          "Original shows the words as they were recognised; the other version is the corrected one.",
          "Play opens the recording or file behind the text. Under Timed segments, click a time to hear that place.",
          "Transcribe again makes a new transcript with the provider chosen now. The old one stays.",
        ],
        go: { page: "library", label: "Open Library" },
      },
      {
        title: "Translate a transcript",
        steps: ["Open the transcript.", "Choose a language and press Translate.", "Switch between the original and the translations with the buttons above the text."],
        text: ["The provider chosen for AI Enhancement translates it. 58 languages are offered."],
      },
      {
        title: "Read Hindi and other languages in English letters",
        steps: ["Open the transcript.", "Press English letters above the text. The same words appear in English letters, not translated.", "For nicer spelling, press Improve with AI."],
        text: ["Hindi, Bengali, Odia, Tamil and other Indian scripts are written on your PC at once. Arabic, Russian, Korean and others need the provider chosen for AI Enhancement."],
      },
      {
        title: "Export",
        points: [
          "TXT and Markdown for every transcript, its English letters and every translation.",
          "SRT and VTT subtitles when the provider gave the times: offline models, Groq, Cloudflare, OpenAI Whisper and gemini-transcribe-1. Choose Original or English letters first.",
        ],
      },
      {
        title: "What Voiscription learns from you",
        text: [
          "It notes the words you correct, and the names and languages you use often. The list is at the bottom of the Voice Typing page. You can add a correction yourself, forget single entries, forget everything, or turn learning off. The list stays on your PC; a short part of it goes along as a hint to the provider you chose.",
        ],
        go: { page: "voice", label: "Open Voice Typing" },
      },
    ],
  },
  {
    id: "enhance",
    title: "AI Enhancement",
    intro: "Change a whole text after it was written.",
    topics: [
      {
        title: "What it can do",
        points: ["Correct grammar, remove filler words, change the tone.", "Make notes, an email, a summary or a list of tasks from it.", "Translate it.", "Follow your own instruction, in any language: \"Turn this into a polite reply to my teacher.\""],
        go: { page: "enhance", label: "Open AI Enhancement" },
      },
      {
        title: "How to use it",
        steps: ["Choose a transcript, or type or paste a text.", "Choose what to do and press the button.", "Compare the result with the original beside it.", "Accept it to save it with the transcript, or copy it. Nothing is saved until you accept."],
      },
    ],
  },
  {
    id: "providers",
    title: "Providers, plans and limits",
    intro: "Who does which part of the work, and what it costs.",
    topics: [
      {
        title: "Which provider for what",
        points: [
          "Voice typing: Gemini. It is live, mixes languages and has a free tier.",
          "Files and recordings: Gemini with gemini-transcribe-1. It knows speakers and times and has a free limit of its own.",
          "Correcting and translating: Gemini is quick. A ChatGPT plan writes very well, spares your Gemini limits and takes a few seconds longer.",
          "Private or without internet: the offline models.",
        ],
      },
      {
        title: "Use your ChatGPT plan",
        steps: [
          "Open AI Providers, find ChatGPT plan and press Connect, then Continue with ChatGPT.",
          "Sign in in your browser and allow it.",
          "Under Models in use, choose ChatGPT plan for Text enhancement.",
          "On the Voice Typing and Transcribe Files pages, choose it under Correct and translate with.",
        ],
        text: ["OpenAI does not let a ChatGPT plan take audio in other apps. Another engine therefore turns your speech into text first, and your plan corrects and translates that text. The models shown are those of your plan."],
        go: { page: "providers", label: "Open AI Providers" },
      },
      {
        title: "Use Claude",
        text: [
          "Claude corrects and translates text; it does not take audio. It needs an API key from the Claude Console, which is paid by use. Signing in with a Claude Pro or Max plan is not possible, because Anthropic does not permit other apps to offer it.",
        ],
        steps: ["Create a key in the Claude Console and connect it under AI Providers.", "The models your key can use are then listed under Models.", "Choose Claude for Text enhancement, or under Correct and translate with."],
        go: { page: "providers", label: "Open AI Providers" },
      },
      {
        title: "Use Cloudflare Workers AI",
        text: ["Whisper for files and open text models, with a free amount every day: about 3.5 hours of audio. No live voice typing."],
        steps: [
          "Under AI Providers, find Cloudflare Workers AI, press Connect and then Get a key. Sign in or make a free account.",
          "In the Cloudflare dashboard choose Use REST API. Create a Workers AI API token and copy it.",
          "Copy the account ID from the same page.",
          "Paste both into Voiscription and press Save. The connection is tested without sending audio.",
          "Choose Cloudflare for Files and recordings, or for Text enhancement.",
        ],
        go: { page: "providers", label: "Open AI Providers" },
      },
      {
        title: "Use Hugging Face",
        text: ["One token for many open models. A free account has no credit included, so you need a PRO account or credit."],
        steps: [
          "Under AI Providers, find Hugging Face, press Connect and then Get a key. The right permission is already chosen on that page.",
          "Create the token, copy it, paste it into Voiscription and press Save.",
          "Choose Hugging Face for Files and recordings, or for Text enhancement.",
        ],
        go: { page: "providers", label: "Open AI Providers" },
      },
      {
        title: "How much you can do for free with Gemini",
        points: [
          "Each model has its own limit, and the limit belongs to your key, not to the app. Every user has their own.",
          "gemini-transcribe-1, for files: 300 requests a day. One request is up to 5 minutes of sound, so many hours of files a day fit. Voice typing uses up to 200 of them for the second hearing.",
          "Google does not publish the free limits of the other models. Pro models have the smallest ones and can be used up after a few requests.",
          "At a limit, a file goes on with the next model and voice typing with another one. The limits start again at midnight in California.",
        ],
      },
      {
        title: "Change the model",
        steps: ["Open AI Providers.", "Under Models in use, press the model of a task.", "Choose another one. The list shows what your key can use and what is free."],
      },
      {
        title: "About costs",
        text: ["Voiscription is free and takes no money. The providers have free limits or charge your own account. Each card under AI Providers links to the official prices. The app does not know how much of your limit is left."],
      },
    ],
  },
  {
    id: "look",
    title: "Look and settings",
    intro: "Make it yours. Changes apply at once and are saved by themselves.",
    topics: [
      {
        title: "Appearance",
        points: ["Nine glass themes, dark and light, and accent colours. The widget and the menu of the tray icon follow them.", "Rounded corners from 0 to 24 pixels, for the window and for what is inside it.", "Five styles of window buttons, text size, spacing and animations.", "The button beside the logo folds the sidebar to its icons."],
        go: { page: "settings", label: "Open Settings" },
      },
      {
        title: "The tray icon",
        points: ["Closing the window keeps Voiscription beside the clock, so that the shortcuts go on working. Change this in Settings under General.", "Click the icon to open the window.", "Right-click it for the menu: start voice typing, show the widget, open this guide or the settings, and quit."],
      },
      {
        title: "On a slow PC",
        text: ["Low-resource mode turns on by itself when there is little memory. It does one file at a time and leaves out decorative animation. You can set it in Settings under Performance."],
        go: { page: "settings", label: "Open Settings" },
      },
      {
        title: "Statistics",
        text: ["See how many words you spoke, how fast, in which languages and in which programs, from the last hour to all time. Only numbers are kept, on your PC. You can delete them or turn counting off."],
        go: { page: "statistics", label: "Open Statistics" },
      },
    ],
  },
  {
    id: "cloud",
    title: "Account and cloud",
    intro: "Optional: keep your data in an account and use it on your other PCs.",
    topics: [
      {
        title: "Sign in and turn on sync",
        steps: ["Open Cloud in the menu.", "Choose Google, GitHub, Discord or Spotify, or use your email.", "Turn on Sync with my account. Nothing is sent before that."],
        go: { page: "cloud", label: "Open Account Management" },
      },
      {
        title: "Connect another sign-in",
        text: ["Under Sign-in methods, choose the other one. If it already has data of its own, you are asked which data to keep. The other is deleted from the cloud, after a copy was saved on your PC."],
      },
      {
        title: "Start Voiscription with Windows",
        steps: ["Open Settings and find General and privacy.", "Turn on Start with Windows.", "The next time you sign in to Windows, Voiscription opens in the tray, ready for voice typing. The window stays closed until you open it."],
      },
      {
        title: "Set your name and profile picture",
        steps: ["Click the round avatar at the top right of the dashboard, or open Account Management in the menu.", "Under Profile, type your display name and press Save name. The dashboard then says, for example, \"Good morning, Asha\".", "Press Choose a picture and pick an image from your PC. It is cropped to a square and kept on this PC only. Remove picture brings back the letter."],
      },
      {
        title: "See the welcome pages again",
        steps: ["Open Settings > General and privacy.", "Press Show the welcome pages again.", "Sign in, choose a name or skip both. Your data is not changed."],
      },
      {
        title: "Sign in with an email and a password too",
        steps: ["Open Cloud and find the Password box.", "Type a password of at least 8 characters twice and press Save password.", "You can now sign in with the email address of the account and this password. The same box changes it later."],
      },
      {
        title: "Two-step login",
        steps: ["Open Cloud and choose Turn on under Two-step login.", "Scan the code with Google Authenticator or a similar app.", "Enter the 6 digits it shows."],
        text: ["Without that app you cannot sign in to the account any more, so keep the phone safe."],
      },
    ],
  },
  {
    id: "privacy",
    title: "Your privacy",
    intro: "What leaves your PC, and what never does.",
    topics: [
      {
        title: "What is sent, and where",
        points: [
          "Offline models: nothing is sent.",
          "Cloud providers: your voice goes to the one you chose, only while you dictate or transcribe.",
          "The provider under Correct and translate with gets the text, never your voice.",
          "On Gemini's free tier, Google states that it may use the content to improve its products. Do not dictate secrets with it.",
          "With sync turned on: transcripts, translations, statistics, the list of recordings and some settings (including your display name and profile picture) go to your account. Never audio, API keys or file locations.",
        ],
      },
      {
        title: "What stays on your PC",
        points: ["Recordings, transcripts, statistics, settings and what was learned.", "API keys and sign-ins, in Windows Credential Manager. They are never shown again and never written to a log."],
      },
      {
        title: "Be careful with passwords",
        text: ["Do not dictate while a password box is selected. Voiscription recognises only the classic Windows kind, not those in browsers."],
      },
    ],
  },
  {
    id: "help",
    title: "When something does not work",
    intro: "The usual causes, and what to do.",
    topics: [
      {
        title: "Nothing is recognised",
        steps: ["Open Settings and test the microphone. The bar must move when you speak. If a stereo microphone stays quiet, try only its left or right side.", "Check Windows Settings > Privacy > Microphone: desktop apps need permission.", "Choose the right input device. A headset is often a second one.", "Open AI Providers and press Test connection."],
        go: { page: "settings", label: "Open Settings" },
      },
      {
        title: "No internet connection",
        text: [
          "When the connection is lost, a message appears at the top of the window. Gemini, OpenAI, a ChatGPT plan and the other AI providers work over the internet, so they have to wait. Speech models on this PC go on working: press Work offline in the message if you have downloaded one.",
          "Finished parts of a file are kept. Press Retry when you are connected again.",
        ],
        go: { page: "providers", label: "Download a speech model" },
      },
      {
        title: "Words are recognised but not typed",
        points: ["Click into the text box before you start. Voiscription types only into the window that has the cursor.", "The program may run as administrator: see Type into administrator apps.", "Some games and remote desktops refuse typed text. Use the clipboard: Ctrl+V."],
      },
      {
        title: "It writes wrong words",
        points: ["Say whole sentences, closer to the microphone, with less noise, or turn on Noise cancellation in Settings.", "Turn on Listen again before writing.", "Add names under Custom words, and correct misheard words in the Library once.", "If the page suggests a newer Gemini model, use it."],
      },
      {
        title: "Hindi comes out in English letters, or the other way round",
        points: ["Check Write in: Original script or English letters.", "Smart formatting must be on: it repairs the letters.", "With Gemini, leave Languages you speak on Automatic if you mix languages."],
        go: { page: "voice", label: "Open Voice Typing" },
      },
      {
        title: "The text comes late",
        points: ["Turn off Best quality first.", "Set Correct and translate with to the same provider. A ChatGPT plan needs a few seconds for each phrase.", "Turn off Listen again before writing.", "A slow connection delays every phrase."],
      },
      {
        title: "A message about limits",
        text: ["Your provider's free limit is used up for now. Voice typing goes on with the recognised words, without corrections, or with another model. Limits per minute end by themselves; daily ones start again once a day. A second provider under Correct and translate with helps to spare them."],
      },
      {
        title: "Report a problem",
        text: ["After a failed session, press Copy diagnostics on the Voice Typing page. The text contains facts about the connection, but no keys, no audio and no words."],
        go: { page: "voice", label: "Open Voice Typing" },
      },
    ],
  },
];

/** All words of a topic, for the search. */
export function topicText(t: Topic): string {
  return [t.title, ...(t.text ?? []), ...(t.steps ?? []), ...(t.points ?? [])].join(" ");
}

/** Sections with only the topics that contain every word of the query. A matching section title keeps all of its topics. */
export function searchGuide(query: string, guide: Section[] = GUIDE): Section[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return guide;
  const has = (text: string) => words.every((w) => text.toLowerCase().includes(w));
  return guide.map((s) => (has(s.title) ? s : { ...s, topics: s.topics.filter((t) => has(topicText(t))) })).filter((s) => s.topics.length);
}
