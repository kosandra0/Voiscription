// The Guide page on Android: what the phone app can do and how. The Windows guide is in guide.ts.
import type { Section } from "./guide";

export const ANDROID_GUIDE: Section[] = [
  {
    id: "start",
    title: "Start here",
    intro: "From a fresh installation to your first dictated sentence.",
    topics: [
      {
        title: "What Voiscription does on your phone",
        text: [
          "It turns speech into text. The floating dot writes what you say into any app: a chat, a note, a browser. Recording Studio records you and can write the recording down. Transcribe Files does the same for audio and video files on your phone.",
          "Everything that was recognised is kept in the Library on this phone, where you can read, correct, translate and export it. With an account it is also on your PC.",
        ],
      },
      {
        title: "Connect Gemini with a free key",
        steps: [
          "Open AI Providers and find Google Gemini. Tap Connect.",
          "Tap Get a key. Your browser opens Google AI Studio. Sign in with a Google account.",
          "Tap Create API key there, and copy the key.",
          "Paste it into Voiscription and tap Save. The connection is tested at once, without sending any audio.",
          "Under Models in use, choose Google Gemini for Voice typing and for Files and recordings.",
        ],
        text: ["The key is like a password: do not send it to anybody. Voiscription keeps it encrypted by Android on this phone and never shows it again."],
        go: { page: "providers", label: "Open AI Providers" },
      },
      {
        title: "Dictate your first sentence",
        steps: [
          "Open Voice Typing and turn on the Voiscription voice keyboard in Android's keyboard settings.",
          "Open any app and tap into a text box. Switch to the Voiscription keyboard with the keyboard icon at the bottom of the screen.",
          "Tap the microphone and speak. Tap it again to stop. Your words are written where the cursor is.",
          "The globe key takes you back to your usual keyboard.",
          "You can also show the floating dot (it needs Display over other apps). Tap a text box, tap the dot, choose Voiscription voice and speak. Your usual keyboard comes back by itself. In the direct-typing version you only tap the dot: turn on Voiscription typing once in Voice Typing.",
        ],
        go: { page: "voice", label: "Open Voice Typing" },
      },
    ],
  },
  {
    id: "dot",
    title: "The floating dot",
    intro: "Voice typing in every app.",
    topics: [
      {
        title: "Using the dot",
        points: [
          "Tap: start or stop voice typing.",
          "Under When you tap the dot, choose whether your words are typed into the text box or copied.",
          "Drag: move it. It rests at the nearer side of the screen.",
          "Hold: open Voiscription.",
          "While it listens it is a pill with moving bars; when it is done it becomes a dot again.",
          "To hide it, use Hide floating dot in Voice Typing, or Hide dot in its notification.",
        ],
        go: { page: "voice", label: "Open Voice Typing" },
      },
      {
        title: "Change how it looks",
        text: ["Under How the dot looks in Voice Typing choose a glass dot, a ring or a dot with a mic, its size and how visible it is. It always takes the colours of your theme."],
        go: { page: "voice", label: "Open Voice Typing" },
      },
      {
        title: "When the words do not appear",
        points: [
          "Check that the Voiscription voice keyboard is turned on, and choose it when the dot asks. Without it the dot copies your words: hold the text box and tap Paste.",
          "Some apps and games use their own keyboard. The text then stays in Voiscription, ready to copy.",
          "If Android says Access denied for Display over other apps: open Voiscription's App info, tap the three dots at the top right and choose Allow restricted settings (on vivo and iQOO: Remove setting restrictions). Then turn the permission on.",
          "Password fields are never written into.",
          "If the dot disappears after a while, allow Voiscription to run in the background in Battery settings. On Xiaomi phones also allow Autostart.",
        ],
      },
    ],
  },
  {
    id: "files",
    title: "Recordings and files",
    intro: "Record, or transcribe what you already have.",
    topics: [
      {
        title: "Record",
        text: ["Recording Studio records lossless WAV on this phone. Each recording has its own buttons below it; slide them sideways to reach Transcribe and the others."],
        go: { page: "studio", label: "Open Recording Studio" },
      },
      {
        title: "Transcribe a file",
        steps: [
          "Open Transcribe Files and tap the button to choose files.",
          "Pick audio or video: MP3, M4A, AAC, MP4, OGG, FLAC, WAV and others. The phone reads them itself.",
          "Follow the progress in the queue. The transcript goes to the Library.",
        ],
        go: { page: "files", label: "Open Transcribe Files" },
      },
    ],
  },
  {
    id: "library",
    title: "Library",
    intro: "Everything you said, in one place.",
    topics: [
      {
        title: "Read, correct and export",
        points: [
          "Tap a transcript to open it on its own page; All transcripts takes you back.",
          "PC or Mobile shows where it was made.",
          "Correct a misheard word and Voiscription remembers it.",
          "Export as text, Markdown or subtitles, and choose where to save it.",
        ],
        go: { page: "library", label: "Open Library" },
      },
    ],
  },
  {
    id: "cloud",
    title: "Account and sync",
    intro: "The same library on your phone and your PC.",
    topics: [
      {
        title: "What is synced",
        points: [
          "Transcripts, recordings and statistics are synced between your devices.",
          "Settings are not synced: the phone and each PC keep their own.",
          "API keys never leave the device they were saved on.",
        ],
      },
    ],
  },
  {
    id: "help",
    title: "Updates and help",
    intro: "New versions and where to ask.",
    topics: [
      {
        title: "New versions",
        text: ["Voiscription checks for a new Android version when it starts and tells you with a message and a notification. Update now opens the download on the Voiscription website; open the downloaded file to install it over this version. Your data stays."],
      },
      {
        title: "Report a problem",
        text: ["Write on the GitHub page of Voiscription (kosandra0/Voiscription) or use the contacts on the About page."],
        go: { page: "about", label: "Open About" },
      },
    ],
  },
];
