// Generated from the in-app update log (released versions only). Do not edit by hand.
window.VOISCRIPTION_RELEASES = [
 {
  "version": "1.12.0",
  "build": 26,
  "date": "2026-12-19",
  "title": "Learned words on all your devices, and no made-up program code",
  "added": [
   "What Voiscription has learned from you (corrections, names and terms, languages you speak) now syncs through your account, so your PC and your phone know the same words. A word you remove on one device is removed on the others. Turn sync on under Cloud."
  ],
  "fixed": [
   "In a pause, the speech model could invent lines of program code such as \"for (int i = 0; ...\", and they were typed. Voiscription now recognises such text and leaves it out; the words you said before it stay."
  ],
  "known": [
   "If you dictate program code on purpose and the speech model writes it with brackets and symbols, it is left out too."
  ],
  "installer": "Voiscription_1.12.0_x64-setup.exe"
 },
 {
  "version": "1.11.0",
  "build": 25,
  "date": "2026-12-19",
  "title": "Six new themes, living waves, all-time totals and the PC/Mobile tag",
  "added": [
   "Six new themes: Aurora, Nebula, Ocean and Graphite (dark), Mint and Lavender (light). Choose them in Settings under Appearance.",
   "The library shows where each transcript was made: PC or Mobile. Voiscription for Android is available on the website, with its own update log."
  ],
  "improved": [
   "The Dashboard shows everything since you started: words, total time, transcripts and days active, the same numbers as \"All time\" in Statistics. The small chart still shows the last days.",
   "The soft lines at the bottom of the window now flow and swell slowly like waves. They stay still when animations are off or in low-resource mode.",
   "Your name and profile picture also appear in Voiscription for Android, and changing them on the phone changes them here.",
   "After you add your first API key, that provider is selected for voice typing, files and text by itself."
  ],
  "installer": "Voiscription_1.11.0_x64-setup.exe"
 },
 {
  "version": "1.10.1",
  "build": 24,
  "date": "2026-12-16",
  "title": "Times and other things are written the way people write them; steadier typing in Roblox",
  "improved": [
   "A time you say, such as \"zero two zero four IST\", is written with its colon and the 24-hour clock (02:04 IST). This also works when smart formatting keeps your wording as it is.",
   "With smart formatting on, the text step now writes dates, version numbers (v1.10.1), percentages, money, units, phone numbers, web and email addresses and shortcuts the way a reader expects, not letter by letter as they sound."
  ],
  "fixed": [
   "Roblox chat still lost some letters. Every key is now held for about one frame of the game before it is released, because Roblox reads the keyboard once per frame and could miss a quick key press."
  ],
  "installer": "Voiscription_1.10.1_x64-setup.exe"
 },
 {
  "version": "1.10.0",
  "build": 23,
  "date": "2026-12-16",
  "title": "A new set of icons, and dictation that no longer repeats or invents text",
  "added": [
   "A new set of icons for the menu, every page heading, the dashboard (cards, numbers and services), the player and the other controls. Each page heading uses the same icon as its menu entry, and the icons follow the colours of every theme.",
   "About: the GitHub, Instagram, Telegram and Discord logos are now the official-looking marks (Font Awesome Free, CC BY 4.0; see the notices file)."
  ],
  "improved": [
   "Roblox and other games that lose quickly typed letters: the text is now typed in small steps, so a sentence arrives whole.",
   "When the output language is set (for example English) and a phrase could not be translated in time, the app now asks once more before it types the words as you said them."
  ],
  "fixed": [
   "Text that nobody said (a model's own notes such as \"Self-Correction\" or \"Step 3\", which could appear when the microphone heard only silence) is now left out, and silent sound is no longer sent to the provider.",
   "Words that were typed a moment ago could come back after a long talk, a reconnect or when you pressed the shortcut to stop. Repeated words are now recognised and typed only once.",
   "The last word of a dictation sometimes appeared twice (\"process. process.\"); it is now typed once."
  ],
  "known": [
   "Hindi, Bengali and other non-English accuracy depends on the provider; this build does not change the models. Tell me where words are still wrong."
  ],
  "installer": "Voiscription_1.10.0_x64-setup.exe"
 },
 {
  "version": "1.9.3",
  "build": 22,
  "date": "2026-12-14",
  "title": "Faster sync between your PCs and the website",
  "improved": [
   "A new display name, profile picture or other shared setting is now sent to your account within about ten seconds (it used to wait up to two minutes).",
   "Changes made on another PC are now fetched every 30 seconds instead of every two minutes, so names, pictures and statistics reach your other PCs and the website leaderboard in under a minute.",
   "If the sign-in has ended or the network fails, the app now waits longer between tries (30 seconds, then up to five minutes) instead of asking again and again."
  ],
  "installer": "Voiscription_1.9.3_x64-setup.exe"
 },
 {
  "version": "1.9.2",
  "build": 21,
  "date": "2026-12-14",
  "title": "The app's own look everywhere, ten fonts, and a surer language list",
  "added": [
   "Settings > Appearance > Font: ten fonts that come with Windows (Times New Roman, Georgia, Cambria, Palatino, Constantia, Calibri, Candara, Corbel, Verdana, Trebuchet MS) besides the default Segoe UI. The choice changes the whole app, follows your account when sync is on, and Hindi and other scripts stay readable in every font.",
   "About: a new text about the developer, and a note that an Android version is coming soon."
  ],
  "improved": [
   "The page \"Account and Cloud\" is now called \"Account Management\".",
   "Sliders (the recording player, volume, widget size and corner radius), drop-down lists, check boxes and the grip of text boxes are drawn in the colours of the theme and no longer look like old Windows controls.",
   "The grey list of earlier entries under the display name box (and other text boxes) is switched off.",
   "Voice typing: when a pause brings only laughing and no words, the second listening writes the laugh and the connection is no longer renewed, so \"Reconnecting to Gemini\" no longer appears for a laugh.",
   "Short explanations for Custom words and for what Voiscription has learned from you."
  ],
  "fixed": [
   "Languages you speak listed Urdu, Sinhala, Armenian and Italian for Hindi speech: the speech provider names several similar-sounding languages for one phrase. The words themselves now decide, a language needs at least three sessions and a tenth of all, and the list shows only those."
  ],
  "known": [
   "Some laughs can still be missed when the provider gives no words at all and the pause is shorter than the check.",
   "The speed between your voice and the written text is unchanged in this version: every phrase is heard a second time and corrected, which takes a few seconds. The Light correction level in Settings is quicker."
  ],
  "installer": "Voiscription_1.9.2_x64-setup.exe"
 },
 {
  "version": "1.9.1",
  "build": 20,
  "date": "2026-12-14",
  "title": "Mail links that work on any device, and your data back when you sign in",
  "added": [],
  "improved": [
   "Signing in with an account that already holds data brings that data, and your name and picture, to this PC at once and turns sync on. A returning user no longer sees the \"What should we call you?\" page, and a new account stays off until you turn sync on.",
   "The mail for a forgotten password and the mail that confirms a new account now open a page on the website, so the link works on a phone or another PC, and also when the app is closed. Choose the new password on that page, then sign in in the app.",
   "Voice typing keeps a laugh: ha ha ha, hee hee, ho ho and similar sounds are written the way you would type them, and are no longer treated as silence, as a stutter or as a filler."
  ],
  "fixed": [
   "The link in the password mail showed \"This site can't be reached\" when it was opened on another device than the one running the app.",
   "After signing in on a new PC, Statistics and the library were empty and the name was asked again, although the account held data."
  ],
  "known": [
   "The mail links work only after the website address is added to the allowed addresses of the account service. Until then they lead to a page that cannot be reached.",
   "Hindi and other languages depend on the speech provider and on Settings > Voice > Script: with English letters chosen, Hindi is written as it sounds in English letters, which is less exact than Devanagari."
  ],
  "installer": "Voiscription_1.9.1_x64-setup.exe"
 },
 {
  "version": "1.9.0",
  "build": 19,
  "date": "2026-12-14",
  "title": "A new look, welcome pages, and start with Windows",
  "added": [
   "Welcome pages the first time you open the app: sign in with Google, Discord, Spotify, GitHub or email, or continue without an email, then choose the name to be called by.",
   "Settings > Start with Windows: opens Voiscription in the tray when you sign in to Windows, so voice typing is ready.",
   "A floating bar while voice typing or a recording runs, on every page except its own.",
   "The new default theme Plum, and soft ribbon waves at the bottom of the window in every theme.",
   "A display name and a profile picture from your own files, under Account and Cloud (the avatar at the top right opens it). The dashboard greets you by name: \"Good morning, Asha\". With sync on, both follow your account to your other PCs.",
   "The animated logo: its sound waves move in the sidebar, on the welcome pages and in About. A still logo is used when animations are off or the PC is in low-resource mode."
  ],
  "improved": [
   "A new look for every page: glass cards, rounded buttons, a sidebar with a clear current page, a statistics strip and your name in the greeting on the dashboard.",
   "The Cloud page is now called Account and Cloud, like the tooltip of the avatar. The sign-in buttons show their logos, and a service you already connected is no longer offered again.",
   "The menu highlight glides to the page you choose, and every page title has an icon like the dashboard tiles.",
   "A new version now opens a pop-up with Update now and Remind me later, besides the banner and the Windows notice. The app looks every 6 hours, and Settings, Check for updates, opens the same pop-up.",
   "Voice typing: if the provider sends no words at all for 6 seconds after you paused, or for 10 seconds while you are still speaking, the connection is renewed and your last words are sent again, so the text no longer waits for you to speak again."
  ],
  "fixed": [],
  "known": [
   "Your saved theme is kept. To see the new look in full, choose Plum under Settings > Appearance.",
   "With Start with Windows and Run as administrator both on, Windows asks for permission each time you sign in."
  ],
  "installer": "Voiscription_1.9.0_x64-setup.exe"
 },
 {
  "version": "1.8.1",
  "build": 18,
  "date": "2026-12-13",
  "title": "The name Voiscription, a password for your account, and a sign-in log",
  "added": [
   "Password, under Cloud: save a password for your account, so that its email address also signs in, without Google, GitHub, Discord or Spotify. The same box changes it later.",
   "A sign-in log: the file sign-in.log in the log folder says what happened with each way of signing in, and why it failed. It holds no passwords, codes or email addresses."
  ],
  "improved": [
   "The app is called Voiscription everywhere now: the window, the menu next to the clock, the installer and the authenticator app. Your data, settings and saved keys are unchanged.",
   "Connecting an email account says plainly that its email and password stop working afterwards, and points to the new Password box.",
   "When Spotify or another service does not hand over an email address, the message now says what to check."
  ],
  "fixed": [],
  "known": [
   "Signing in with Spotify can fail while the Spotify app is in development mode, unless your Spotify account is added under User Management in the Spotify developer dashboard.",
   "Windows may say that the publisher of the installer is unknown, because it is not signed with a paid certificate. Download it only from the official Releases page."
  ],
  "installer": "Voiscription_1.8.1_x64-setup.exe"
 },
 {
  "version": "1.8.0",
  "build": 17,
  "date": "2026-12-13",
  "title": "Accounts, cloud sync, two-step login and a reminder about new versions",
  "added": [
   "Cloud, in the menu: sign in with email, Google, GitHub, Discord or Spotify. An account is optional; the app works fully without one.",
   "Sync: turn it on to keep transcripts, translations, statistics and settings such as the theme and languages the same on every PC where you sign in.",
   "Connect several sign-ins to one account. If another account already has data of its own, you choose which data to keep; a copy of the other is saved on your PC first.",
   "Two-step login with Google Authenticator or a similar app.",
   "Download a copy of your cloud data, delete it, or delete your account.",
   "A reminder when a newer version is available. In Settings you can choose to update automatically instead."
  ],
  "improved": [],
  "fixed": [],
  "known": [
   "Recordings stay on this PC. Only their names and lengths are kept in the account.",
   "Confirmation and password emails may not reach every address yet. Signing in with Google, GitHub, Discord or Spotify does not need them.",
   "Signing in, syncing and connecting accounts have been tested with a stand-in service; try them with your own account and report what does not work."
  ],
  "installer": null
 },
 {
  "version": "1.7.0",
  "build": 16,
  "date": "2026-12-13",
  "title": "Noise cancellation for voice typing, and a new logo",
  "added": [
   "Noise cancellation, in Settings under Microphone. Remove noise takes out fans, hiss and other steady noise. With people talking around you, choose Focus on my voice: it also turns down those who are much quieter at the microphone than you. It works on this PC.",
   "Preview: record a few seconds once and listen to them without and with noise cancellation.",
   "A new logo, in the app, the taskbar, the system tray and the installer."
  ],
  "improved": [],
  "fixed": [],
  "known": [
   "Noise cancellation is for voice typing. Recordings keep the sound of the microphone.",
   "Focus on my voice tells voices apart by how loud they are at the microphone. Somebody as loud as you, or speaking before you have said anything, is still heard, and your own whisper can be turned down with the others. A microphone close to your mouth makes the difference clear.",
   "Noise cancellation is off until you choose it. In a quiet room you do not need it."
  ],
  "installer": "Voiscrption_1.7.0_x64-setup.exe"
 },
 {
  "version": "1.6.0",
  "build": 15,
  "date": "2026-12-13",
  "title": "Voice typing hears you better, English letters for every transcript, two more providers",
  "added": [
   "English letters: in the Library, every transcript in Hindi, Bengali, Odia or another script has a version of the same words in English letters, beside the original and the translations. Indian scripts are written on this PC at once; other scripts, and nicer spelling, use your AI provider.",
   "Hugging Face and Cloudflare Workers AI can be connected now: Whisper for files, and open text models for correcting and translating. Cloudflare gives a free amount every day.",
   "About: the app, the developer, and where to write to them.",
   "SRT and VTT subtitles in English letters.",
   "Pause: a button in the widget and on the Voice Typing page stops listening for a while, for a telephone call perhaps, without ending voice typing.",
   "Small widget: one line without the recognised words.",
   "Library: play the recording or file behind a transcript, also from any timed line, and transcribe it again with another provider. Filters by date and provider.",
   "Recording Studio: save a copy of a recording as MP3, M4A, FLAC or WAV. All but WAV need FFmpeg.",
   "Stereo microphones: use both sides, or only the left or the right one if the other is silent or noisy."
  ],
  "improved": [
   "Voice typing: each phrase is heard a second time by Gemini, also when your ChatGPT plan or Claude corrects the text. The writer gets both versions and no longer has to guess. This was missing in 1.5.0 and made it less accurate.",
   "Sentences stay whole. The app tells Gemini when you really pause, keeps listening through short breaths, and loses no sound between two phrases.",
   "Soft speech and noisy rooms: pauses are recognised from the quietest sound of your room.",
   "The microphone opens as soon as you press the shortcut, while the widget is still being drawn.",
   "The text keeps your way of speaking: repeated words, questions, exclamations and the language of each word. The correction no longer shortens or joins what you said.",
   "Corrections in the Library are saved by themselves while you type. One click brings back the text as it was when you opened it.",
   "Copy in the Library copies the marked part, or everything if nothing is marked.",
   "The list of microphones follows when you plug one in or take it out.",
   "Subtitles can be read: long ones are divided, very short ones are joined, and each has at most two lines."
  ],
  "fixed": [
   "A short phrase in another language could become English nonsense, for example \"Yo hablo español\" was written as \"Here's my helpless manual\".",
   "Correcting text with Groq did not work for new users: Groq switched off the model that was chosen. The app now uses its successor.",
   "Very quiet speech, for example far from the microphone, was not noticed as speech, so its phrases were closed late and not heard a second time.",
   "A badly damaged audio or video file could keep the conversion waiting for ever. It now ends with a message."
  ],
  "known": [
   "No speech recognition is right every time. A microphone close to your mouth helps more than any setting; a webcam across the desk hears the room as well.",
   "Hugging Face and Cloudflare were tested with simulated answers, and their real addresses with a made-up key. They were not tested with a real account.",
   "The second hearing uses the free limit of gemini-transcribe-1 for up to 200 phrases a day, so that files keep a part of it. After that, another Gemini model listens."
  ],
  "installer": "Voiscrption_1.6.0_x64-setup.exe"
 },
 {
  "version": "1.5.0",
  "build": 13,
  "date": "2026-12-12",
  "title": "Every language in its own letters, files that go on at a limit, a guide",
  "added": [
   "Guide: a page of its own that explains everything, from the first sentence to every setting, with a search. Open it from the sidebar or from the tray icon.",
   "Correct and translate with: let your ChatGPT plan, Claude or another provider correct and translate what you dictate and your files, whoever recognises the speech. Only text goes there, never your voice. This also works after offline models.",
   "Files with gemini-transcribe-1, Google's new model for recordings: speakers, the time of every word for SRT and VTT subtitles, and a free limit of its own. The page offers it with one click.",
   "The menu of the tray icon has the app's theme and rounded corners, works with the keyboard, and opens the widget, the guide and the settings.",
   "No internet connection: a message tells you at once that the AI providers cannot work, and offers the speech models on this PC if you have one. Another one tells you when you are connected again.",
   "Shortcuts with all keys of the number pad (such as Alt and the dot), and with media and volume keys."
  ],
  "improved": [
   "When a Gemini model is at its limit, a file goes on with the next one and the queue says so. Limits per minute are waited out. If everything is used up for the day, the message says when to press Retry.",
   "Retry uses the provider you have chosen by then, so a file that stopped at a limit can go on with another one.",
   "Everyday words such as \"You\" or \"Then\" are no longer learned as names. They were sent as hints and could make the recogniser hear them too often.",
   "With Gemini, the app no longer suggests naming several languages: it recognises mixed speech better without a list."
  ],
  "fixed": [
   "With Original script, Hindi words inside an English sentence, or at the end of a text, stayed in English letters. Each phrase is now checked, and asked about once more if letters are still wrong.",
   "A single English word came out in Hindi letters in the middle of an English sentence, for example \"the\"."
  ],
  "known": [
   "gemini-transcribe-1 and correcting phrases with a ChatGPT plan or Claude were tested with simulated answers, not with a real account.",
   "A ChatGPT plan cannot transcribe audio, because OpenAI does not allow that in other apps. Signing in with a Claude plan is not possible, because Anthropic does not permit it; Claude needs an API key."
  ],
  "installer": "Voiscrption_1.5.0_x64-setup.exe"
 },
 {
  "version": "1.4.0",
  "build": 12,
  "date": "2026-12-12",
  "title": "Text comes sooner, cancel keeps your words, translations in the Library",
  "added": [
   "Translate any transcript in the Library, for example a call recorded in Hindi, into 58 languages. Buttons above the text switch between the original and each translation. You can correct, copy and export a translation.",
   "Recordings in the Recording Studio have a button that opens their transcript.",
   "Your own key to end voice typing at once, instead of Esc: a single key such as Pause or F8, or a combination. It is taken only while voice typing runs.",
   "Size of the floating widget, from 60 to 130 percent. It is now a little smaller.",
   "Statistics count while you speak, and have two new views: the last hour and today.",
   "Continue with ChatGPT: sign in with your ChatGPT account and use your plan for AI enhancement and translations in the Library, without an API key. OpenAI allows text only, so voice typing and audio files still need another provider.",
   "Best quality first: let your chosen text model correct each phrase before the quick one is asked. Off by default, because it is slower."
  ],
  "improved": [
   "Voice typing tells Gemini when you pause, so the last sentence no longer waits until you speak again. If the text model is slow, a second one is asked too, and after about 4 seconds the phrase is typed without corrections.",
   "Cancelling types the words recognised so far, at once. Cancel again to stop all waiting. You can change this back under Voice Typing.",
   "Quotation marks for what somebody said, and punctuation that follows your tone, have clearer rules. Misheard small words such as \"not\" for \"now\" are checked against the sentence.",
   "Labels that appear when you point at a button, and all questions such as \"Delete?\", have the colours of the theme.",
   "Pages and the sidebar glide into place, also on slower PCs. Only the graphics card works for it."
  ],
  "fixed": [
   "The yellow message \"Smart formatting pauses for a minute\" came again and again when a model reached its limit. Voiscription now remembers which model is at its limit, uses another one, and tells you at most once an hour.",
   "The widget could stay at \"Connecting\" and show no time when it opened for the first time.",
   "While finishing, words shown in the widget were sometimes not typed.",
   "The right-click menu of the built-in browser (Back, Refresh, Save as, Print) is gone.",
   "The microphone has a higher priority, so a busy PC loses less sound."
  ],
  "known": [
   "The sign-in with ChatGPT is a preview by OpenAI and has not been tried with a real account yet.",
   "How soon the text appears depends on Gemini. The new way was tested with simulated answers, not measured with a real account."
  ],
  "installer": null
 },
 {
  "version": "1.3.0",
  "build": 11,
  "date": "2026-12-12",
  "title": "Glass design, speakers in recordings, statistics and changes while you speak",
  "added": [
   "Change your mind while you speak: original script or English letters, translation and correction now switch at once, also for the sentence you are speaking. No need to stop and start again.",
   "Speakers: recordings of meetings, interviews and calls are written as \"Speaker 1: …\", \"Speaker 2: …\", with Gemini. Voiscription carries voice samples through a long file, so the same person keeps the same number. You can put in the real names in the Library.",
   "Listen again before writing: with Gemini, the text model hears each phrase as well as reading it. It finds misheard words, keeps Hindi and other languages as you said them, and follows your tone and accent. This uses more of your Gemini limits and can be turned off.",
   "Statistics: a page of its own with words, time, speed, languages and the apps you dictate into, by name. Only numbers are kept, on this PC, and you can delete them.",
   "Nine glass themes: Midnight, Lagoon, Dusk, Forest, Rosewood, Ember, Daylight, Mist and Blossom. Each has its own accent colour, or choose another one.",
   "Window buttons in five styles: Windows, traffic lights, glass pill, minimal, or the original Windows bar.",
   "Rounded corners for the window itself, from 0 to 24 px.",
   "A button next to the logo collapses the sidebar to its icons, for more room. Voiscription remembers it."
  ],
  "improved": [
   "If you pause in the middle of a sentence and go on, the sentence goes on too: the full stop that was typed too early is taken back, if you have not touched the keyboard or mouse since.",
   "Your own instruction in AI Enhancement is now followed completely, for example \"turn this into professional English\". The box is larger and has examples.",
   "Translation keeps the feeling and the manner of what you said.",
   "The whole app has a calmer glass look with better contrast."
  ],
  "fixed": [
   "Recordings could lose moments of sound on a busy PC, with the message \"The computer could not keep up for a moment\". The microphone now has much more room, so short delays no longer cost sound.",
   "Lists and the player for recordings have the colours of the theme.",
   "The page \"Voiscription could not start\" could appear while Windows was still asking for administrator rights."
  ],
  "known": [
   "Speakers, listening again and your own instructions were tested with simulated answers only, not yet with a real account.",
   "Very similar voices, or people talking over each other, can get the wrong speaker number.",
   "Statistics know the app only for text dictated from this version on."
  ],
  "installer": "Voiscrption_1.3.0_x64-setup.exe"
 },
 {
  "version": "1.2.0",
  "build": 10,
  "date": "2026-12-12",
  "title": "Translator, full grammar correction, and an app that learns from you",
  "added": [
   "Translator: speak in your own language and have the text written in another one. Choose from 58 languages under \"Translate into\" on the Voice Typing page, or for files on the Transcribe Files page. The Library keeps the original too.",
   "Write in English letters: choose \"English letters\" to get \"Main abhi so raha hun\" instead of Devanagari. It works for Hindi, Bengali, Odia, Marathi and every other language.",
   "Full grammar correction: Voiscription writes what you meant in correct sentences, in any language. Choose \"Small fixes\" to keep your own wording.",
   "Misheard words are corrected from the sentence around them.",
   "Voiscription learns from you. Correct a misheard word in the Library and it remembers it. It also learns the names and languages you use often. You can see, change and forget everything it learned.",
   "Voice typing stops by itself after 2 minutes without speech. You can change the time or turn this off.",
   "Files show about how much time is left, once a model has finished its first part. Files in the queue are now at the top of the page.",
   "AI Enhancement: correct grammar and misheard words, translate, write in English letters or in the original script.",
   "Gemini 3.5 Transcribe Live can be chosen for voice typing."
  ],
  "improved": [
   "AI Enhancement is built to answer in seconds: less waiting for the model to think, and long texts are worked on in parts side by side. It shows the time while you wait and how long it took.",
   "\"Transcribe with\" on the Voice Typing and Transcribe Files pages switches between offline and cloud. You do not need to remove the offline model.",
   "File transcripts can be corrected or translated automatically when they are ready.",
   "Chinese and Japanese sentences are joined without a space between them."
  ],
  "fixed": [
   "Language labels: Hindi written in English letters is no longer taken for Spanish, French or Indonesian, and short Spanish sentences are found. Older file transcripts get the corrected labels too.",
   "AI Enhancement could take minutes for one sentence. If the chosen Gemini model is slow or busy, the quick Gemini model now helps out, and no request waits without a limit."
  ],
  "known": [
   "Translation and grammar correction need a cloud provider with a text model. Offline models cannot do them.",
   "Translation, full correction and English letters were tested with simulated answers only, not yet with a real account.",
   "A text model can still get a word wrong. The recognised words are always kept in the Library."
  ],
  "installer": "Voiscrption_1.2.0_x64-setup.exe"
 },
 {
  "version": "1.1.0",
  "build": 9,
  "date": "2026-12-12",
  "title": "New app icon",
  "added": [],
  "improved": [
   "Voiscription has a new logo: in the app, the taskbar, the system tray and the installer."
  ],
  "fixed": [],
  "known": [],
  "installer": "Voiscrption_1.1.0_x64-setup.exe"
 },
 {
  "version": "1.1.0",
  "build": 8,
  "date": "2026-12-12",
  "title": "Offline voice typing, more providers and voice typing that keeps going",
  "added": [
   "Offline voice typing and file transcription on this PC. No account and no API key: download a speech model for your language once (most are 30 to 60 MB, plus a 14 MB engine the first time). 28 models: English (India), English (US), Hindi and 25 more languages.",
   "Smart formatting for cloud voice typing: each phrase gets punctuation, quotation marks around what somebody says, and small grammar fixes before it is typed. If the result is slow or is not the same phrase, your words are typed as recognised. You can turn it off.",
   "Type into administrator apps, such as an administrator PowerShell: an option that starts Voiscription as administrator. Windows asks you each time.",
   "The Library shows which languages each transcript is in.",
   "Choose where your words go: the selected text box in any app, or Voiscription only. It is on the Voice Typing page and in Settings.",
   "Your own shortcuts can be set on the Voice Typing page too, not only in Settings.",
   "Three more cloud providers: Groq for files and text, Qwen Cloud for voice typing, files and text, and OpenRouter for text, including its free models.",
   "AI Providers & Models page with search, filters, cost labels, a model picker and links to each provider's official pages.",
   "Test live session: checks that a provider accepts a voice typing session without sending any audio.",
   "Copy diagnostics: a plain-text report about the last session with no keys, audio or words from your transcript.",
   "Five separate status levels for live providers, from \"key saved\" to \"speech test completed\", each with its time.",
   "Try again, and switch to another ready provider, when voice typing stops because of a problem.",
   "This Update Log."
  ],
  "improved": [
   "\"Listening\" and the timer appear only when the provider is ready. Until then you see which step is running, and what you say is kept on this PC.",
   "If a provider does not answer, voice typing stops after a fixed time and says how far it got.",
   "You can name several expected languages, for example Hindi and English, so that switching while you speak is followed better.",
   "Lighter in the background: windows hidden in the tray stop drawing and give memory back to Windows, and live text no longer redraws the whole page.",
   "Everything you dictate is saved to the library, also when you cancel or a session stops because of a problem. You can turn this off.",
   "Voice typing that starts from the Voiscription window follows you: click into a text box and your words are typed there.",
   "If Windows blocks typing into an administrator app, Voiscription says so and copies the text for you when you stop.",
   "Voice typing reconnects when the provider ends a connection that has reached its time limit.",
   "Corner radius has a live preview, its value beside the slider and its own Reset button.",
   "Violet is the accent colour for new installations. Your saved colour does not change.",
   "Models whose purpose is unknown are listed separately and can no longer be picked by accident."
  ],
  "fixed": [
   "AI Enhancement with Gemini failed with \"Developer instruction is not enabled\", because an agent model that cannot edit text had been chosen. Such models are no longer offered, and Gemini 3.6 Flash is used instead.",
   "Voice typing stopped when Gemini was overloaded (\"high demand\", code 1011). It now reconnects several times and sends the unanswered audio again. Words are lost only if the provider stays unavailable.",
   "Hold to talk typed nothing, because the session closed before the text of a short phrase arrived. It now waits for the text and types it when you release the keys.",
   "Hold to talk stopped at once while an administrator app was in front, because Windows hides the keys from normal apps. It now says so.",
   "The widget's Open button did nothing when another window was in front.",
   "Gemini voice typing could wait for about 15 seconds and then stop, because the app ignored messages sent as binary data.",
   "Words already confirmed stay on screen when a session ends with an error."
  ],
  "known": [
   "Gemini voice typing has worked in real use. The other cloud providers have not been tested with real accounts.",
   "Smart formatting has been tested only with simulated answers, not with a real account. Language labels are partly estimates and can be wrong for very short texts.",
   "The speed and accuracy of offline models have been measured only for English. There is no offline Bengali or standard Arabic model."
  ],
  "installer": "Voiscrption_1.1.0_x64-setup.exe"
 },
 {
  "version": "1.0.0",
  "build": 7,
  "date": "2026-12-12",
  "title": "Large libraries and job limits",
  "added": [],
  "improved": [
   "\"Files transcribed at once\" takes effect without restarting the app.",
   "Timed segments of a transcript are built only when you open them."
  ],
  "fixed": [],
  "known": [],
  "installer": "Voiscrption_1.0.0_x64-setup.exe"
 },
 {
  "version": "1.0.0",
  "build": 6,
  "date": "2026-12-12",
  "title": "Readable errors",
  "added": [],
  "improved": [
   "Gemini live errors are told apart: wrong key, quota, model access or connection."
  ],
  "fixed": [
   "The floating widget hid an error after about a second. It now stays for eight seconds."
  ],
  "known": [],
  "installer": "Voiscrption_1.0.0_x64-setup.exe"
 },
 {
  "version": "1.0.0",
  "build": 5,
  "date": "2026-12-12",
  "title": "Voice typing accuracy and accessibility",
  "added": [],
  "improved": [
   "Text fields, lists and switches have clearly visible outlines in both themes.",
   "The live preview shows phrases in the order they are typed."
  ],
  "fixed": [
   "Unconfirmed words could come back after the phrase was confirmed, and delay the end of a session.",
   "Confirmed words could be lost when a session ended with an error.",
   "The narrow sidebar showed a sideways scrollbar in very small windows."
  ],
  "known": [],
  "installer": "Voiscrption_1.0.0_x64-setup.exe"
 },
 {
  "version": "1.0.0",
  "build": 4,
  "date": "2026-12-11",
  "title": "New look and lower memory use",
  "added": [
   "Recordings interrupted by a crash or power cut are recovered.",
   "Provider status separates a saved key from a tested connection."
  ],
  "improved": [
   "Redesigned dark and light themes, with every corner following your corner radius setting.",
   "The floating widget is created only when needed. Memory in use when idle fell from about 404 MB to 342 MB.",
   "Dialogs keep keyboard focus inside and return it when they close."
  ],
  "fixed": [
   "Importing several files where one was invalid left the others queued while showing an error.",
   "The widget shortcut could show the widget but not hide it.",
   "Recording a shortcut that was already in use triggered it.",
   "Dialogs moved the cursor back to the first field while you were working.",
   "A busy button could be pressed twice."
  ],
  "known": [],
  "installer": "Voiscrption_1.0.0_x64-setup.exe"
 },
 {
  "version": "1.0.0",
  "build": 3,
  "date": "2026-12-11",
  "title": "Safer typing",
  "added": [],
  "improved": [],
  "fixed": [
   "Text is typed only if the intended window still has focus at that moment. Otherwise it stays in the app.",
   "A provider error during voice typing was shown twice.",
   "In \"Insert when stopped\" mode, words were lost if the session ended with an error."
  ],
  "known": [],
  "installer": "Voiscrption_1.0.0_x64-setup.exe"
 },
 {
  "version": "1.0.0",
  "build": 2,
  "date": "2026-12-11",
  "title": "First version",
  "added": [
   "Voice typing into any Windows app with a global shortcut, hold-to-talk and a floating widget.",
   "Recording Studio with pause, playback and automatic saving.",
   "Transcription of audio and video files, with progress, cancel and retry.",
   "Library with search, favourites, editing and export to text, Markdown, SRT and VTT.",
   "AI Enhancement that never changes your original text.",
   "OpenAI, Google Gemini and Anthropic Claude with your own API keys, stored in Windows Credential Manager.",
   "Themes, accent colours, corner radius, density and animation settings."
  ],
  "improved": [],
  "fixed": [
   "The window went blank after switching pages.",
   "A short microphone glitch no longer stops a recording.",
   "A failed shortcut start is now shown on the widget when the window is hidden."
  ],
  "known": [],
  "installer": "Voiscrption_1.0.0_x64-setup.exe"
 }
];

// The Android app's own update log (its numbers start at 1.0.0). Generated from ANDROID_RELEASES; do not edit by hand.
window.VOISCRIPTION_ANDROID_RELEASES = [
 {
  "version": "1.6.0",
  "build": 8,
  "date": "2026-12-19",
  "title": "A dot that types, learned words from your PC, and a guide to the permissions",
  "added": [
   "The dot types by itself now: tap a text box, tap the dot and speak, and your own keyboard stays. This needs Android's Accessibility permission. Google Play Protect may block the installation; the website then has a standard version that writes through the Voiscription voice keyboard.",
   "After signing in, a new page shows which permissions voice typing needs. Each button opens the right page of Android's settings, and you can do it later.",
   "What Voiscription has learned on your PC (corrections, names and terms, languages you speak) and your own words now come to the phone, and the other way round. Turn sync on under Cloud; the PC needs version 1.12.0.",
   "Your words are written letter by letter, like somebody who types very fast, and no longer appear all at once.",
   "In the standard version, the dot types into the text box too: tap it, choose Voiscription voice in Android's list and speak. Your usual keyboard comes back when you stop.",
   "A choice in Voice Typing and in Settings: the dot types into the text box, or copies the text.",
   "Voice Typing explains what to do when newer Android versions refuse the permission for the dot."
  ],
  "fixed": [
   "A second dictation in the same text box now starts with a space, so its first word no longer sticks to the one before.",
   "The mic in the dot disappeared below 16 dp. It shows at every size now.",
   "On Android 14 and newer, the sections for the voice keyboard and the floating dot were missing from Voice Typing.",
   "Voice Typing showed keyboard shortcuts of the Windows app.",
   "The Back button closed the app while the side menu was open. It closes the menu now.",
   "In a pause, the speech model could invent lines of program code, and they were typed. They are left out now."
  ],
  "known": [
   "The standard version writes into other apps as a keyboard, so the dot asks you to choose the Voiscription keyboard each time."
  ]
 },
 {
  "version": "1.4.0",
  "build": 6,
  "date": "2026-12-19",
  "title": "Sign-in and layout on newer Android versions",
  "improved": [
   "Works by the rules of Android 8 up to the newest versions, on 32-bit and 64-bit phones.",
   "The areas behind the clock and the navigation bar have the colour of your theme.",
   "On Android 13 and newer, Voiscription asks once whether it may show notifications, so it can tell you about a new version."
  ],
  "fixed": [
   "Signing in with Google, GitHub, Discord or Spotify could stay on a loading page in the browser on newer phones. The browser now opens Voiscription again by itself, or with one tap.",
   "The ChatGPT sign-in had the same problem. Voiscription now stays awake while the browser is open, for up to three minutes on Android 14 and newer.",
   "The top bar and its menu button were drawn under the clock and notification symbols, where they were hard to read and to tap. The page now keeps clear of them, of the camera and of the navigation bar.",
   "Turning on the floating dot before allowing the microphone could close the app on Android 14 and newer.",
   "The Dashboard said that the floating dot writes your words. The voice keyboard writes them; the dot copies them."
  ]
 },
 {
  "version": "1.3.0",
  "build": 5,
  "date": "2026-12-19",
  "title": "The Voiscription voice keyboard, your name and picture, all-time totals and living waves",
  "added": [
   "The Voiscription voice keyboard. Switch to it in any app, tap the microphone and speak: your words are typed where the cursor is. The globe key takes you back to your usual keyboard."
  ],
  "improved": [
   "Voiscription now installs from the website on phones where Google Play Protect blocked it, such as many phones in India. It no longer uses an Accessibility service; typing into other apps goes through the voice keyboard instead.",
   "Without the voice keyboard open, the floating dot copies your words when you stop, ready to paste.",
   "The Dashboard shows everything since you started: words, total time, transcripts and days active, the same numbers as \"All time\" in Statistics. The small chart still shows the last days.",
   "The soft lines at the bottom of the screen now flow and swell slowly like waves. They stay still when animations are off."
  ],
  "fixed": [
   "After you add your first API key, that provider is selected for voice typing, files and text by itself. Before, voice typing did not start until you selected it under Models in use.",
   "When voice typing cannot start, the keyboard and a short message say why.",
   "The phone now shows the name and profile picture of your account, the same as on your PC. Changing them on the phone changes them on your PC too. All other settings still stay separate on each device."
  ]
 },
 {
  "version": "1.2.1",
  "build": 4,
  "date": "2026-12-18",
  "title": "Typing works again, waves that follow your voice, and 64-bit phones",
  "added": [
   "Voiscription now installs on phones that only run 64-bit apps, such as the iQOO Z10x and Pixel 7 or newer."
  ],
  "improved": [
   "While you speak, the pill's bars and a soft glow around it move with how loud you speak, and rest when you are quiet.",
   "On Xiaomi phones the floating dot card has an Autostart button, so the phone does not stop Voiscription's voice typing.",
   "Problems while you use the dot in another app, such as a missing key, are now shown over that app."
  ],
  "fixed": [
   "Words were recognised but not written into other apps when the phone had stopped Voiscription's voice typing service in the background. The dot now checks this before listening: it tells you and opens Accessibility, where you turn Voiscription voice typing off and on again. The floating dot card shows the same warning."
  ]
 },
 {
  "version": "1.2.0",
  "build": 3,
  "date": "2026-12-18",
  "title": "The dot stays when you close the app",
  "added": [
   "Keep the dot after closing Voiscription (on by default, under Voice typing): when you remove Voiscription from Recent apps, the floating dot stays and voice typing keeps working in every app.",
   "Exit in the dot's notification closes the dot and Voiscription completely. Hide dot only hides the dot."
  ],
  "improved": [
   "If the phone has closed Voiscription in the background, tapping the dot opens the app instead of doing nothing.",
   "When you open Voiscription again after removing it from Recent apps, it starts fresh with all your data, and the dot comes back if it was on."
  ],
  "fixed": [
   "The button under the floating dot now says \"Hide floating dot\" as soon as the dot is shown.",
   "A few texts still said \"floating button\"; they now say \"floating dot\"."
  ],
  "known": [
   "Some phones, Xiaomi among them, close apps in the background on their own. Allow Autostart and choose No restrictions in Battery settings for Voiscription so the dot keeps working."
  ]
 },
 {
  "version": "1.1.0",
  "build": 2,
  "date": "2026-12-18",
  "title": "A glass dot, files in any format, and a real phone app",
  "added": [
   "The floating button is now a small see-through glass dot in the colours of your theme. While you speak it opens into a small pill with moving bars, then becomes a dot again. Choose its size, how visible it is and its style (glass dot, ring, or with a mic) under Voice typing.",
   "The library shows where each transcript was made: PC or Mobile.",
   "Transcribe Files reads MP3, M4A, AAC, MP4, OGG, FLAC and other formats with the phone's own decoders. Nothing extra to install.",
   "Voiscription checks for a new Android version when it starts and asks whether to update now or later. Update now opens the download on the website.",
   "Six new themes: Aurora, Nebula, Ocean, Graphite, Mint and Lavender."
  ],
  "improved": [
   "Settings are now kept separately on the phone and on your PCs. Only transcripts, recordings and statistics are synced.",
   "Tapping a transcript in the library opens it on its own page, with a button back to the list.",
   "In the Recording Studio the buttons of a recording slide sideways, so Transcribe again is always within reach. The search field no longer touches the edge.",
   "The open page in the menu is highlighted with a soft glass pill.",
   "Buttons, menus and icons no longer flash blue when tapped or held, and they cannot be selected by mistake. Text you type stays selectable.",
   "Only what works on a phone is shown: no keyboard shortcuts, tray, start with Windows, window buttons, FFmpeg or offline models. Texts say phone instead of PC.",
   "The app icon on the home screen is the Voiscription logo."
  ],
  "fixed": [
   "Dictating into an empty text box in some apps (Telegram, for example) put the box's grey hint, such as \"Message\", in front of your words.",
   "Switches in Settings were drawn as stretched circles.",
   "Files chosen in Transcribe Files could not be opened, and exports from the Library and the Recording Studio could not be saved. Both now work with Android's file window.",
   "The Guide and the welcome pages spoke of keyboard shortcuts and Windows. The phone now has its own guide."
  ],
  "known": [
   "Only in the Windows app: offline speech models, keyboard shortcuts and the tray icon.",
   "Some apps and games do not let other apps write into their text boxes. The text then stays in Voiscription, ready to copy.",
   "Transcripts made before this version have no PC or Mobile mark of their own; they are shown as PC."
  ]
 },
 {
  "version": "1.0.0",
  "build": 1,
  "date": "2026-12-18",
  "title": "Voiscription on Android: the first version",
  "added": [
   "Voiscription for Android phones (Android 8 and newer), with the same account, statistics, library, providers and settings as on Windows. Signing in with Google syncs your settings and statistics with the Windows app.",
   "Voice typing inside the app, with every cloud provider you connect with your own key. Keys are kept encrypted by Android, only on this phone.",
   "A floating button over all your apps. Tap a text box in any app, tap the button and speak; your words are written where the cursor is. Tap again to stop. Drag it to move it, hold it to open Voiscription.",
   "Typing into other apps uses an Android accessibility service that only writes at the cursor. It does not read, store or send what is on your screen, and it never writes into password fields.",
   "A phone layout: the menu opens from the button at the top left, and buttons are bigger for fingers."
  ],
  "known": [
   "Only in the Windows app for now: offline speech models, keyboard shortcuts, the tray icon and file conversion.",
   "Some apps and games do not let other apps write into their text boxes. The text then stays in Voiscription, ready to copy.",
   "New versions are not offered inside the Android app yet; download them from the website."
  ]
 }
];
