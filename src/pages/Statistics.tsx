import { useEffect, useState } from "react";
import { ask } from "../lib/ask";
import { ChartColumn } from "lucide-react";
import { api, errorMessage, EVENTS, onVisible, type UsagePart, type UsageSummary } from "../lib/tauri";
import { formatDay, formatSpan, languageName, providerName, SOURCE_LABELS } from "../lib/formatting";
import { bars, niceMax, savedMs, slotBars, TYPING_WPM, type Bar } from "../lib/usage";
import { useStore } from "../store";
import { Badge, Button, Card, Empty, PageHeader, Segmented, Toggle } from "../components/ui";
import { HERE } from "../lib/platform";

type Range = "hour" | "today" | "7" | "30" | "365" | "0";
const num = (n: number) => n.toLocaleString();
const short = (d: string) => new Date(`${d}T12:00:00`).toLocaleDateString(undefined, { day: "numeric", month: "short" });

function barLabel(b: Bar): string {
  if (b.time) return b.time.long;
  if (b.days === 1) return formatDay(b.date);
  const end = new Date(`${b.date}T12:00:00`);
  end.setDate(end.getDate() + b.days - 1);
  return `${short(b.date)} to ${end.toLocaleDateString(undefined, { day: "numeric", month: "short" })}`;
}

/** Words over time. One series, so it needs no legend: the title names it. */
function WordsChart({ data }: { data: Bar[] }) {
  const [at, setAt] = useState<number | null>(null);
  const top = niceMax(Math.max(...data.map((b) => b.words)));
  const shown = at == null ? null : data[at];
  const every = Math.max(1, Math.ceil(data.length / 7));
  return (
    <figure className="chart" onPointerLeave={() => setAt(null)}>
      <div className="chart-plot">
        {[1, 0.5].map((f) => (
          <div key={f} className="chart-line" style={{ bottom: `${f * 100}%` }}>
            <span>{num(top * f)}</span>
          </div>
        ))}
        <div className="chart-bars" role="list" aria-label="Words over time">
          {data.map((b, i) => (
            <button
              key={b.date}
              type="button"
              role="listitem"
              className="chart-hit"
              aria-label={`${barLabel(b)}: ${num(b.words)} words, ${formatSpan(b.ms)}`}
              onPointerEnter={() => setAt(i)}
              onFocus={() => setAt(i)}
              onBlur={() => setAt(null)}
            >
              <span className="chart-bar" style={{ height: `${(b.words / top) * 100}%` }} />
            </button>
          ))}
        </div>
        {shown && at != null && (
          <div className="chart-tip" style={{ left: `${((at + 0.5) / data.length) * 100}%`, ["--shift" as string]: `${-((at + 0.5) / data.length) * 100}%` }}>
            <strong>{num(shown.words)} words</strong>
            <span>{formatSpan(shown.ms)}</span>
            <span>{barLabel(shown)}</span>
          </div>
        )}
      </div>
      <div className="chart-axis" aria-hidden>
        {data.map((b, i) => (i % every === 0 ? <span key={b.date} style={{ left: `${((i + 0.5) / data.length) * 100}%` }}>{b.time?.short ?? short(b.date)}</span> : null))}
      </div>
    </figure>
  );
}

const SHOWN = 8;

function Ranking({ title, hint, parts, name, empty }: { title: string; hint?: string; parts: UsagePart[]; name: (p: UsagePart) => string; empty: string }) {
  const [all, setAll] = useState(false);
  const total = parts.reduce((s, p) => s + p.words, 0);
  const most = Math.max(1, ...parts.map((p) => p.words));
  return (
    <Card title={title} description={hint}>
      {parts.length === 0 ? (
        <p className="hint">{empty}</p>
      ) : (
        <ol className="rank">
          {(all ? parts : parts.slice(0, SHOWN)).map((p) => (
            <li key={p.name} title={`${num(p.sessions)} ${p.sessions === 1 ? "time" : "times"}, ${formatSpan(p.ms)}`}>
              <span className="rank-name">{name(p)}</span>
              <span className="rank-value">
                {num(p.words)} words <span className="muted">{formatSpan(p.ms)}</span>
              </span>
              <span className="rank-track" aria-hidden>
                <span style={{ width: `${(p.words / most) * 100}%` }} />
              </span>
              <span className="rank-share">{total ? Math.round((p.words / total) * 100) : 0}%</span>
            </li>
          ))}
        </ol>
      )}
      {parts.length > SHOWN && (
        <div className="row">
          <Button size="sm" variant="ghost" aria-expanded={all} onClick={() => setAll(!all)}>
            {all ? "Show fewer" : `Show all ${parts.length}`}
          </Button>
        </div>
      )}
    </Card>
  );
}

export default function Statistics() {
  const on = useStore((s) => s.settings!.general.statistics);
  const update = useStore((s) => s.updateSettings);
  const toast = useStore((s) => s.toast);
  const version = useStore((s) => s.libraryVersion);
  const [range, setRange] = useState<Range>("30");
  const [data, setData] = useState<UsageSummary | null>(null);
  const [cleared, setCleared] = useState(0);
  const speaking = useStore((s) => !!s.dictation && ["connecting", "listening", "finishing"].includes(s.dictation.state));
  // Counts every phrase while you speak, and moves on with the clock.
  const [tick, setTick] = useState(0);
  useEffect(() => {
    const next = () => document.hidden || setTick((n) => n + 1);
    const un = onVisible<null>(EVENTS.usage, next);
    const timer = window.setInterval(next, 60_000);
    document.addEventListener("visibilitychange", next);
    return () => {
      un.then((f) => f());
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", next);
    };
  }, []);

  useEffect(() => {
    let current = true;
    api
      .usageSummary(range)
      .then((d) => current && setData(d))
      .catch((e) => toast("error", errorMessage(e)));
    return () => {
      current = false;
    };
  }, [range, version, cleared, tick, toast]);

  const dictated = data?.sources.find((p) => p.name === "dictation");
  const speed = dictated && dictated.ms > 0 ? Math.round(dictated.words / (dictated.ms / 60_000)) : null;
  const empty = !data || data.sessions === 0;
  const figures = data
    ? [
        { value: formatSpan(data.ms), label: "of speech" },
        { value: num(data.sessions), label: "dictations and transcripts" },
        { value: speed ? `${speed}` : "–", label: "words a minute while dictating" },
        { value: dictated ? formatSpan(savedMs(dictated.words, dictated.ms)) : "–", label: `saved against typing ${TYPING_WPM} words a minute` },
        ...(data.slots.length ? [] : [{ value: `${data.activeDays}`, label: data.activeDays === 1 ? "active day" : "active days" }]),
        { value: `${data.streak}`, label: data.streak === 1 ? "day in a row" : "days in a row" },
      ]
    : [];

  return (
    <div className="page wide">
      <PageHeader
        title="Statistics"
        subtitle="How much you speak, in which languages, and where the text goes."
        actions={
          <Segmented
            ariaLabel="Period"
            value={range}
            onChange={setRange}
            options={[
              { value: "hour", label: "Last hour" },
              { value: "today", label: "Today" },
              { value: "7", label: "7 days" },
              { value: "30", label: "30 days" },
              { value: "365", label: "12 months" },
              { value: "0", label: "All time" },
            ]}
          />
        }
      />
      {empty ? (
        <Card>
          <Empty icon={<ChartColumn size={24} />} title={data ? "Nothing in this period" : "Loading…"}>
            {data && (on ? "Dictate into any app or transcribe a file. The numbers appear here." : "Counting is turned off. Turn it on below.")}
          </Empty>
        </Card>
      ) : (
        <>
          <Card className="words-card">
            <div className="words-head">
              <div>
                <span className="words-total">{num(data.words)}</span>
                <span className="words-unit">words</span>
                {on && speaking && (
                  <span className="words-live">
                    <Badge tone="accent">Counting as you speak</Badge>
                  </span>
                )}
              </div>
              <dl className="figures">
                {figures.map((f) => (
                  <div key={f.label}>
                    <dd>{f.value}</dd>
                    <dt>{f.label}</dt>
                  </div>
                ))}
              </dl>
            </div>
            <WordsChart data={data.slots.length ? slotBars(data.slots) : bars(data.days, Number(range) || 0)} />
          </Card>
          <div className="grid-2 tops">
            <Ranking
              title="Apps you dictate into"
              parts={data.apps}
              name={(p) => p.name || "Not typed into an app, or not known"}
              empty="Dictate into an app to see it here."
            />
            <div className="stack" style={{ gap: "var(--gap)" }}>
              <Ranking title="Languages" parts={data.languages} name={(p) => languageName(p.name)} empty="No language was recognised yet." />
              <Ranking title="Where the words come from" parts={data.sources} name={(p) => SOURCE_LABELS[p.name] ?? p.name} empty="" />
              <Ranking title="Recognised by" parts={data.providers} name={(p) => providerName(p.name)} empty="" />
            </div>
          </div>
        </>
      )}
      <Card title="What is counted">
        <Toggle
          label="Count words, time, languages and apps"
          hint={`Only numbers, languages and names of apps, never your words or the title of a window. They stay on ${HERE}. Transcripts from before version 1.3 are included, without the app.`}
          checked={on}
          onChange={(v) => update((s) => void (s.general.statistics = v))}
        />
        <div className="row">
          <Button
            variant="danger"
            size="sm"
            disabled={!data || data.sessions === 0}
            onClick={async () => {
              if (!(await ask("Delete all statistics? Your transcripts and recordings stay. This cannot be undone.", { title: "Delete statistics", kind: "warning", okLabel: "Delete", cancelLabel: "Keep" }))) return;
              try {
                await api.clearUsage();
                setCleared((n) => n + 1);
                toast("success", "Statistics deleted");
              } catch (e) {
                toast("error", errorMessage(e));
              }
            }}
          >
            Delete statistics
          </Button>
        </div>
      </Card>
    </div>
  );
}
