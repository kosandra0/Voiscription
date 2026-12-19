// Everything about using the app, in one place. The text is in lib/guide.ts.
import { useState, type ReactNode } from "react";
import { ArrowRight } from "lucide-react";
import { Search } from "../components/Icon";
import { searchGuide, type Topic } from "../lib/guide";
import { ANDROID_GUIDE } from "../lib/guide-android";
import { isAndroid } from "../lib/platform";
import { useStore } from "../store";
import { Button, Card, Empty, Kbd, PageHeader } from "../components/ui";

/** Puts the user's own shortcuts into a sentence. */
function useShortcuts(): (text: string) => ReactNode {
  const { toggle, pushToTalk, widget, cancel } = useStore((s) => s.settings!.voice.shortcuts);
  const keys: Record<string, string> = { "{toggle}": toggle, "{talk}": pushToTalk, "{widget}": widget, "{cancel}": cancel };
  return (text) => text.split(/(\{\w+\})/).map((part, i) => (part in keys ? <Kbd key={i} accel={keys[part]} /> : part));
}

function TopicView({ t }: { t: Topic }) {
  const go = useStore((s) => s.go);
  const fill = useShortcuts();
  return (
    <section className="guide-topic">
      <h3>{t.title}</h3>
      {t.text?.map((p) => <p key={p}>{fill(p)}</p>)}
      {t.steps && (
        <ol className="steps">
          {t.steps.map((s) => (
            <li key={s}>
              <span>{fill(s)}</span>
            </li>
          ))}
        </ol>
      )}
      {t.points && (
        <ul>
          {t.points.map((p) => (
            <li key={p}>{fill(p)}</li>
          ))}
        </ul>
      )}
      {t.go && (
        <div className="row">
          <Button size="sm" icon={<ArrowRight size={14} />} onClick={() => go(t.go!.page)}>
            {t.go.label}
          </Button>
        </div>
      )}
    </section>
  );
}

export default function Guide() {
  const [query, setQuery] = useState("");
  const sections = isAndroid ? searchGuide(query, ANDROID_GUIDE) : searchGuide(query);
  const jump = (id: string) => document.getElementById(`guide-${id}`)?.scrollIntoView({ block: "start" });
  return (
    <div className="page">
      <PageHeader title="Guide" subtitle="How to use Voiscription, from the first sentence to every setting." />
      <div className="guide">
        <nav className="guide-nav" aria-label="Guide contents">
          <label className="input-icon">
            <Search size={15} aria-hidden />
            <input className="input" type="search" placeholder="Search the guide" aria-label="Search the guide" value={query} onChange={(e) => setQuery(e.target.value)} />
          </label>
          {sections.map((s) => (
            <button key={s.id} type="button" className="nav-item" onClick={() => jump(s.id)}>
              <span>{s.title}</span>
            </button>
          ))}
        </nav>
        <div className="stack guide-text" aria-live="polite">
          {sections.map((s) => (
            <Card key={s.id} id={`guide-${s.id}`} title={s.title} description={s.intro}>
              {s.topics.map((t) => (
                <TopicView key={t.title} t={t} />
              ))}
            </Card>
          ))}
          {!sections.length && (
            <Card>
              <Empty icon={<Search size={22} />} title="Nothing found">
                <p>Try one word, such as "Hindi", "limit" or "microphone".</p>
                <Button size="sm" onClick={() => setQuery("")}>
                  Show the whole guide
                </Button>
              </Empty>
            </Card>
          )}
        </div>
      </div>
    </div>
  );
}
