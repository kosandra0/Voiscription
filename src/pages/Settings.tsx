import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { AudioLines, Mic, RefreshCw } from "lucide-react";
import { Play, Stop as Square } from "../components/Icon";
import { api, errorMessage, type AppSettings, type FfmpegStatus, type NoisePreview, type Theme, type TitleBar } from "../lib/tauri";
import { useInputDevices } from "../lib/devices";
import { ACCENTS, THEMES } from "../lib/themes";
import { FONTS, fontOf } from "../lib/fonts";
import { cloud } from "../lib/cloud";
import { useLevel, useStore } from "../store";
import { Badge, Button, Card, Field, LevelMeter, PageHeader, Range, Segmented, Select, Toggle } from "../components/ui";
import { ShortcutsCard, TypingCard } from "../components/VoiceOptions";
import { DotWordsCard } from "../components/FloatingButtonCard";
import { LearnedCard } from "../components/Output";
import { HERE, isAndroid } from "../lib/platform";

const TITLE_BARS: Array<{ value: TitleBar; label: string }> = [
  { value: "windows", label: "Windows" },
  { value: "traffic", label: "Traffic lights" },
  { value: "pill", label: "Glass pill" },
  { value: "minimal", label: "Minimal" },
  { value: "system", label: "Original Windows bar" },
];

const APPEARANCE_DEFAULTS = { theme: "dark", accent: "violet", cornerRadius: 10, windowRadius: 10, titleBar: "windows", density: "comfortable", fontScale: 1, fontFamily: "segoe", animations: true, animationSpeed: "normal" } as const;

const ALL_SECTIONS = [
  ["appearance", "Appearance"],
  ["shortcuts", "Shortcuts"],
  ["voice-typing", "Voice typing"],
  ["learning", "Learning"],
  ["microphone", "Microphone"],
  ["recordings", "Recordings"],
  ["media", "Media"],
  ["performance", "Performance"],
  ["general", "General and privacy"],
] as const;
/** On Android there are no shortcuts, no typing methods of Windows, no FFmpeg and no PC performance options. */
const SECTIONS = isAndroid ? ALL_SECTIONS.filter(([id]) => !["shortcuts", "voice-typing", "media", "performance"].includes(id)) : ALL_SECTIONS;

function MonitorMeter({ active }: { active: boolean }) {
  const { rms, peak, source } = useLevel();
  return <LevelMeter rms={rms} peak={peak} active={active && source === "monitor"} />;
}

const PREVIEW_SECONDS = 8;

/** Records a few seconds once and plays them without and with noise cancellation. */
function NoisePreviewRow({ deviceId, mode, onStart, onEnd }: { deviceId: string | null; mode: "off" | "noise" | "voice"; onStart: () => void; onEnd: () => void }) {
  const toast = useStore((s) => s.toast);
  const [secondsLeft, setSecondsLeft] = useState(0);
  const [take, setTake] = useState<NoisePreview | null>(null);
  const [playing, setPlaying] = useState<"without" | "with" | null>(null);
  const audio = useRef<HTMLAudioElement | null>(null);
  const stop = () => {
    audio.current?.pause();
    if (audio.current) URL.revokeObjectURL(audio.current.src);
    audio.current = null;
    setPlaying(null);
  };
  useEffect(() => stop, []);
  useEffect(() => {
    if (secondsLeft <= 0) return;
    const t = window.setTimeout(() => setSecondsLeft(secondsLeft - 1), 1000);
    return () => window.clearTimeout(t);
  }, [secondsLeft]);

  const record = async () => {
    stop();
    setTake(null);
    onStart();
    setSecondsLeft(PREVIEW_SECONDS);
    try {
      setTake(await api.previewNoise(deviceId));
    } catch (e) {
      toast("error", errorMessage(e));
    }
    setSecondsLeft(0);
    onEnd();
  };
  const play = (which: "without" | "with") => {
    const same = playing === which;
    stop();
    if (same || !take) return;
    // With "Off" chosen, "With" still shows what removing noise would do.
    const wav = which === "without" ? take.off : take[mode === "off" ? "noise" : mode];
    const bytes = Uint8Array.from(atob(wav), (c) => c.charCodeAt(0));
    const player = new Audio(URL.createObjectURL(new Blob([bytes], { type: "audio/wav" })));
    player.onended = stop;
    audio.current = player;
    setPlaying(which);
    player.play().catch((e) => toast("error", errorMessage(e)));
  };

  return (
    <div className="row">
      <Button icon={<AudioLines size={15} />} busy={secondsLeft > 0} onClick={record}>
        {secondsLeft > 0 ? `Speak now, ${secondsLeft}` : "Record a preview"}
      </Button>
      {take && (
        <>
          <Button icon={playing === "without" ? <Square size={15} /> : <Play size={15} />} onClick={() => play("without")}>
            Without noise cancellation
          </Button>
          <Button icon={playing === "with" ? <Square size={15} /> : <Play size={15} />} onClick={() => play("with")}>
            With noise cancellation
          </Button>
        </>
      )}
    </div>
  );
}

function AudioCard() {
  const settings = useStore((s) => s.settings)!;
  const update = useStore((s) => s.updateSettings);
  const toast = useStore((s) => s.toast);
  const { devices, loading, reload } = useInputDevices((e) => toast("error", errorMessage(e)));
  const [testing, setTesting] = useState<string | null>(null);
  const [previewing, setPreviewing] = useState(false);
  useEffect(
    () => () => {
      api.stopMicTest().catch(() => {});
    },
    [],
  );

  const selected = settings.audio.inputDeviceId ?? "";
  const used = devices?.find((d) => (selected ? d.id === selected : d.isDefault));
  const stereo = (used?.channels ?? 1) > 1;
  const missing = selected && devices && !devices.some((d) => d.id === selected);

  return (
    <Card title="Microphone" id="microphone">
      <Field label="Input device" hint={missing ? `The selected microphone is not connected. The ${isAndroid ? "phone microphone" : "Windows default"} is used if automatic fallback is on.` : undefined}>
        <div className="row" style={{ flexWrap: "nowrap" }}>
          <Select
            ariaLabel="Input device"
            value={selected}
            onChange={(v) => update((s) => void (s.audio.inputDeviceId = v || null))}
            options={[
              { value: "", label: isAndroid ? "Phone microphone" : "Windows default microphone" },
              ...(missing ? [{ value: selected, label: "Disconnected microphone" }] : []),
              ...(devices ?? []).map((d) => ({ value: d.id, label: `${d.name}${d.isDefault ? " (default)" : ""}` })),
            ]}
          />
          <Button icon={<RefreshCw size={15} />} busy={loading} aria-label="Refresh microphone list" title="Refresh microphone list" onClick={reload} />
        </div>
      </Field>
      {devices && devices.length === 0 && <p className="field-error">{isAndroid ? "No microphone found. Allow Voiscription to use the microphone in the phone's app settings." : "No microphones found. Check that one is connected and that Windows microphone privacy settings allow desktop apps."}</p>}
      {(stereo || settings.audio.channel !== "mix") && (
        <Field label="Sides of the microphone" hint="This microphone has two sides. Choose one if the other is silent or noisy; both together then sound weaker or worse.">
          <Segmented
            ariaLabel="Sides of the microphone"
            value={settings.audio.channel}
            onChange={(v) => update((s) => void (s.audio.channel = v))}
            options={[
              { value: "mix", label: "Both" },
              { value: "left", label: "Left only" },
              { value: "right", label: "Right only" },
            ]}
          />
        </Field>
      )}
      <Toggle
        label="Fall back to the default microphone"
        hint={isAndroid ? "If the chosen microphone is unplugged, use the phone microphone instead of failing." : "If the chosen microphone is unplugged, use the Windows default instead of failing."}
        checked={settings.audio.autoFallback}
        onChange={(v) => update((s) => void (s.audio.autoFallback = v))}
      />
      <Field
        label="Noise cancellation"
        hint={
          settings.audio.noise === "voice"
            ? "Removes noise and turns down voices much quieter than yours at the microphone, so speak close to it. Somebody as loud as you is still heard."
            : settings.audio.noise === "noise"
              ? "For fans, hiss and other steady noise. If people are talking around you, choose Focus on my voice instead: this would make their words clearer too."
              : `Cleans what is sent for voice typing, on ${HERE}. Recordings keep the sound of the microphone.`
        }
      >
        <Segmented
          ariaLabel="Noise cancellation"
          value={settings.audio.noise}
          onChange={(v) => update((s) => void (s.audio.noise = v))}
          options={[
            { value: "off", label: "Off" },
            { value: "noise", label: "Remove noise" },
            { value: "voice", label: "Focus on my voice" },
          ]}
        />
      </Field>
      <NoisePreviewRow
        deviceId={settings.audio.inputDeviceId}
        mode={settings.audio.noise}
        onStart={() => {
          setTesting(null);
          setPreviewing(true);
        }}
        onEnd={() => setPreviewing(false)}
      />
      <div className="stack" style={{ gap: 8 }}>
        <div className="row">
          {testing ? (
            <Button
              icon={<Square size={15} />}
              onClick={async () => {
                await api.stopMicTest();
                setTesting(null);
              }}
            >
              Stop test
            </Button>
          ) : (
            <Button
              icon={<Mic size={15} />}
              disabled={previewing}
              onClick={async () => {
                try {
                  setTesting(await api.startMicTest(settings.audio.inputDeviceId));
                } catch (e) {
                  toast("error", errorMessage(e));
                }
              }}
            >
              Test microphone
            </Button>
          )}
          {testing && <span className="muted">Speak now · {testing}</span>}
        </div>
        <MonitorMeter active={!!testing || previewing} />
      </div>
    </Card>
  );
}

/** A 0 to 24 px slider. The app follows at once through the CSS variable; the value is saved when the slider rests. */
function RadiusField({ id, label, variable, value, fallback, onSave, hint, disabled }: { id: string; label: string; variable: string; value: number; fallback: number; onSave: (v: number) => void; hint: string; disabled?: boolean }) {
  const [radius, setRadius] = useState(value);
  const timer = useRef<number>(0);
  useEffect(() => setRadius(value), [value]);
  const change = (v: number) => {
    setRadius(v);
    document.documentElement.style.setProperty(variable, `${v}px`);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => onSave(v), 400);
  };
  return (
    <div className="field">
      <label className="field-label" htmlFor={id}>
        {label}
      </label>
      <div className="radius-row">
        <Range id={id} min={0} max={24} step={1} value={radius} disabled={disabled} aria-valuetext={`${radius} pixels`} aria-describedby={`${id}-hint`} onChange={(e) => change(Number(e.target.value))} />
        <output className="radius-value" htmlFor={id}>
          {radius} px
        </output>
        <Button size="sm" aria-label={`Reset ${label.toLowerCase()}`} disabled={disabled || radius === fallback} onClick={() => change(fallback)}>
          Reset
        </Button>
      </div>
      <p className="hint" id={`${id}-hint`}>
        {hint}
      </p>
    </div>
  );
}

/** A small picture of the app in the colours of a theme. */
function ThemeButton({ value, label, preview, active, onClick }: { value: Theme; label: string; preview: [string, string, string]; active: boolean; onClick: () => void }) {
  return (
    <button type="button" role="radio" aria-checked={active} className="theme" data-value={value} onClick={onClick}>
      <span className="theme-view" style={{ background: `radial-gradient(circle at 85% 0%, ${preview[1]}, transparent 75%), ${preview[0]}` }} aria-hidden>
        <i />
        <b style={{ background: preview[2] }} />
      </span>
      <span>{label}</span>
    </button>
  );
}

function AppearanceCard() {
  const settings = useStore((s) => s.settings)!;
  const update = useStore((s) => s.updateSettings);
  const a = settings.appearance;
  const set = (mut: (x: AppSettings["appearance"]) => void) => update((s) => mut(s.appearance));
  // A theme comes with the accent that suits it; another one can be chosen afterwards.
  const choose = (theme: Theme) => set((x) => Object.assign(x, { theme, accent: "theme" }));

  return (
    <Card title="Appearance" id="appearance" actions={<Button size="sm" variant="ghost" onClick={() => set((x) => Object.assign(x, APPEARANCE_DEFAULTS))}>Reset appearance</Button>}>
      <Field label="Theme">
        <div className="themes" role="radiogroup" aria-label="Theme">
          {THEMES.map((t) => (
            <ThemeButton key={t.value} {...t} active={a.theme === t.value} onClick={() => choose(t.value)} />
          ))}
          <ThemeButton value="system" label={isAndroid ? "Match phone" : "Match Windows"} preview={["#12161c", "#f2f1ed", "#82a6cf"]} active={a.theme === "system"} onClick={() => choose("system")} />
        </div>
      </Field>
      <Field label="Accent colour">
        <div className="swatches" role="radiogroup" aria-label="Accent colour">
          {ACCENTS.map((c) => (
            <button key={c.value} type="button" role="radio" aria-checked={a.accent === c.value} aria-label={c.label} title={c.label} className={`swatch ${c.color ? "" : "swatch-theme"}`} style={c.color ? { background: c.color } : undefined} onClick={() => set((x) => void (x.accent = c.value))} />
          ))}
        </div>
      </Field>
      <div className="grid-2">
        {!isAndroid && <RadiusField
          id="window-radius"
          label="Window corners"
          variable="--win-radius"
          value={a.windowRadius}
          fallback={APPEARANCE_DEFAULTS.windowRadius}
          disabled={a.titleBar === "system"}
          onSave={(v) => set((x) => void (x.windowRadius = v))}
          hint={a.titleBar === "system" ? "Not used with the original Windows bar." : "The outline of the app window itself. Square while the window is maximised."}
        />}
        <RadiusField
          id="corner-radius"
          label="Corner radius inside"
          variable="--radius"
          value={a.cornerRadius}
          fallback={APPEARANCE_DEFAULTS.cornerRadius}
          onSave={(v) => set((x) => void (x.cornerRadius = v))}
          hint={isAndroid ? "Buttons, cards and fields. 0 is square, 24 is very round." : "Buttons, cards and fields, and the widget. 0 is square, 24 is very round."}
        />
      </div>
      <div className="grid-2">
        <Field label="Density">
          <Segmented
            ariaLabel="Density"
            value={a.density}
            onChange={(v) => set((x) => void (x.density = v))}
            options={[
              { value: "comfortable", label: "Comfortable" },
              { value: "compact", label: "Compact" },
            ]}
          />
        </Field>
        <Field label="Text size">
          <Select
            ariaLabel="Text size"
            value={String(a.fontScale)}
            onChange={(v) => set((x) => void (x.fontScale = Number(v)))}
            options={[
              { value: "0.9", label: "Small" },
              { value: "1", label: "Normal" },
              { value: "1.1", label: "Large" },
              { value: "1.2", label: "Larger" },
            ]}
          />
        </Field>
      </div>
      {!isAndroid && <Field label="Font" hint={fontOf(a.fontFamily).note + " It changes the whole app. The fonts come with Windows."}>
        <Select
          ariaLabel="Font"
          value={fontOf(a.fontFamily).id}
          onChange={(v) => set((x) => void (x.fontFamily = v))}
          options={FONTS.map((f) => ({ value: f.id, label: f.name }))}
        />
        <p className="font-sample" aria-hidden>
          The quick brown fox jumps over the lazy dog. 0123456789 नमस्ते, आप कैसे हैं?
        </p>
      </Field>}
      {!isAndroid && <Field label="Window buttons" hint={a.titleBar === "system" ? "Windows draws this bar itself, so it keeps its own corners." : undefined}>
        <Segmented ariaLabel="Window buttons" value={a.titleBar} onChange={(v) => set((x) => void (x.titleBar = v))} options={TITLE_BARS} />
      </Field>}
      <Toggle label="Animations" hint={isAndroid ? "The phone's 'remove animations' setting is always respected." : "Windows 'reduce motion' settings are always respected."} checked={a.animations} onChange={(v) => set((x) => void (x.animations = v))} />
      {a.animations && (
        <Field label="Animation speed">
          <Segmented
            ariaLabel="Animation speed"
            value={a.animationSpeed}
            onChange={(v) => set((x) => void (x.animationSpeed = v))}
            options={[
              { value: "slow", label: "Relaxed" },
              { value: "normal", label: "Normal" },
              { value: "fast", label: "Quick" },
            ]}
          />
        </Field>
      )}
    </Card>
  );
}

function CheckForUpdate() {
  const toast = useStore((s) => s.toast);
  const [busy, setBusy] = useState(false);
  return (
    <div className="row">
      <Button
        size="sm"
        busy={busy}
        onClick={async () => {
          setBusy(true);
          try {
            const r = await cloud.checkUpdate();
            useStore.setState({ update: r, updatePrompt: !!r.available });
            if (!r.available) toast("success", `You have the latest version (${r.current}).`);
          } catch (e) {
            toast("error", errorMessage(e));
          }
          setBusy(false);
        }}
      >
        Check for updates
      </Button>
    </div>
  );
}

export default function Settings() {
  const settings = useStore((s) => s.settings)!;
  const appInfo = useStore((s) => s.appInfo);
  const update = useStore((s) => s.updateSettings);
  const [ffmpeg, setFfmpeg] = useState<FfmpegStatus | null>(null);

  useEffect(() => {
    api.ffmpegStatus().then(setFfmpeg).catch(() => {});
  }, [settings.media.ffmpegDir]);

  return (
    <div className="page">
      <PageHeader title="Settings" subtitle="Changes are saved automatically and apply immediately." />
      <nav className="subnav" aria-label="Settings sections">
        {SECTIONS.map(([id, label]) => (
          <a
            key={id}
            href={`#${id}`}
            onClick={(e) => {
              e.preventDefault();
              document.getElementById(id)?.scrollIntoView({ block: "start", behavior: document.documentElement.dataset.motion === "off" ? "auto" : "smooth" });
            }}
          >
            {label}
          </a>
        ))}
      </nav>
      <AppearanceCard />

      {!isAndroid && <ShortcutsCard />}

      {!isAndroid && <TypingCard />}

      {isAndroid && <DotWordsCard />}

      <LearnedCard />

      <AudioCard />

      <Card title="Recordings" id="recordings">
        {!isAndroid && <Field label="Save recordings in" hint={settings.recording.folder ? undefined : `Default: ${appInfo?.defaultRecordingsDir ?? ""}`}>
          <div className="row" style={{ flexWrap: "nowrap" }}>
            <input className="input mono" readOnly value={settings.recording.folder ?? appInfo?.defaultRecordingsDir ?? ""} aria-label="Recordings folder" />
            <Button
              onClick={async () => {
                const dir = await open({ directory: true, multiple: false });
                if (typeof dir === "string") update((s) => void (s.recording.folder = dir));
              }}
            >
              Change
            </Button>
            {settings.recording.folder && (
              <Button variant="ghost" onClick={() => update((s) => void (s.recording.folder = null))}>
                Reset
              </Button>
            )}
          </div>
        </Field>}
        <Toggle label="Ask before deleting a recording" checked={settings.recording.confirmDelete} onChange={(v) => update((s) => void (s.recording.confirmDelete = v))} />
      </Card>

      {!isAndroid && <Card title="Media (FFmpeg)" id="media" actions={ffmpeg ? ffmpeg.found ? <Badge tone="good">Found</Badge> : <Badge tone="warn">Not found</Badge> : null}>
        <p className="muted">
          FFmpeg converts MP3, M4A, MP4 and other formats. It is not included with Voiscription. WAV files and your own recordings work without it.
        </p>
        {ffmpeg?.found && (
          <p className="hint mono">
            {ffmpeg.ffmpegPath} · {ffmpeg.version} · from {ffmpeg.source}
          </p>
        )}
        <div className="row">
          <Button
            onClick={async () => {
              const dir = await open({ directory: true, multiple: false, title: "Folder containing ffmpeg.exe and ffprobe.exe" });
              if (typeof dir === "string") update((s) => void (s.media.ffmpegDir = dir));
            }}
          >
            Choose FFmpeg folder
          </Button>
          {settings.media.ffmpegDir && (
            <Button variant="ghost" onClick={() => update((s) => void (s.media.ffmpegDir = null))}>
              Use automatic detection
            </Button>
          )}
        </div>
      </Card>}

      {!isAndroid && <Card title="Performance" id="performance">
        <Field label="Low-resource mode" hint={`Uses less CPU and memory: 1 FFmpeg thread, one file at a time, slower meter updates, no decorative animation. Detected: ${appInfo ? `${Math.round(appInfo.system.totalMemoryMb / 1024)} GB RAM, ${appInfo.system.logicalCpus} CPU threads` : "…"}. Currently ${appInfo?.lowResourceActive ? "on" : "off"}.`}>
          <Segmented
            ariaLabel="Low-resource mode"
            value={settings.performance.lowResource}
            onChange={(v) => update((s) => void (s.performance.lowResource = v))}
            options={[
              { value: "auto", label: "Automatic" },
              { value: "on", label: "On" },
              { value: "off", label: "Off" },
            ]}
          />
        </Field>
        <div className="grid-2">
          <Field label="Files transcribed at once" hint="Applies to the next file that starts. Always 1 in low-resource mode.">
            <Select
              ariaLabel="Concurrent jobs"
              value={String(settings.performance.maxConcurrentJobs)}
              onChange={(v) => update((s) => void (s.performance.maxConcurrentJobs = Number(v)))}
              options={[
                { value: "1", label: "1 (recommended)" },
                { value: "2", label: "2" },
              ]}
            />
          </Field>
          <Field label="FFmpeg threads">
            <Select
              ariaLabel="FFmpeg threads"
              value={String(settings.performance.ffmpegThreads)}
              onChange={(v) => update((s) => void (s.performance.ffmpegThreads = Number(v)))}
              options={[
                { value: "1", label: "1 (lightest)" },
                { value: "2", label: "2" },
                { value: "4", label: "4" },
              ]}
            />
          </Field>
        </div>
      </Card>}

      <Card title="General and privacy" id="general">
        {!isAndroid && (
          <>
            <Toggle
              label="Keep running in the tray when the window is closed"
              hint="Shortcuts keep working. Quit from the tray icon."
              checked={settings.general.closeToTray}
              onChange={(v) => update((s) => void (s.general.closeToTray = v))}
            />
            <Toggle
              label="Start with Windows"
              hint="Opens Voiscription in the tray when you sign in to Windows, so voice typing is ready. The window stays closed until you open it."
              checked={settings.general.startWithWindows}
              onChange={(v) => update((s) => void (s.general.startWithWindows = v))}
            />
          </>
        )}
        <div className="row">
          <Button
            size="sm"
            onClick={() => {
              sessionStorage.setItem("welcome-again", "1");
              void update((s) => void (s.general.onboardingDone = false));
            }}
          >
            Show the welcome pages again
          </Button>
        </div>
        {!isAndroid && (
          <Toggle
            label="Update automatically"
            hint="Installs a new version when the app starts. Off: the app only reminds you."
            checked={settings.general.autoUpdate}
            onChange={(v) => update((s) => void (s.general.autoUpdate = v))}
          />
        )}
        {isAndroid && <p className="hint">Voiscription checks for a new version when it starts and tells you. Updates are downloaded from the Voiscription website.</p>}
        <CheckForUpdate />
        {!isAndroid && (
          <p className="hint">
            Data folder: <span className="mono">{appInfo?.dataDir}</span>
            <br />
            Logs (no transcript text, no keys): <span className="mono">{appInfo?.logDir}</span>
          </p>
        )}
        <p className="hint">Voiscription {appInfo?.version}</p>
      </Card>
    </div>
  );
}
