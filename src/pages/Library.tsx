import { useCallback, useEffect, useMemo, useState, type ReactNode } from "react";
import { save } from "@tauri-apps/plugin-dialog";
import { BookText, Copy, Download, Folder, Languages, Search, Sparkles, Star, Trash2 } from "lucide-react";
import { api, errorMessage, type ListFilter, type TranscriptDetail, type TranscriptSummary } from "../lib/tauri";
import { exportFileName, findMatches, formatDate, formatDuration, languageName, providerName, SOURCE_LABELS, speakersOf, wordCount } from "../lib/formatting";
import { ask } from "../lib/ask";
import { titleSchema } from "../lib/validation";
import { useStore } from "../store";
import { Badge, Button, Card, Empty, Modal, PageHeader, Progress, Segmented, Select } from "../components/ui";

/** "original", "enhanced" or "translation:<language>". */
type View = string;
const languageOf = (v: View) => (v.startsWith("translation:") ? v.slice(12) : null);

function textOf(t: TranscriptDetail, v: View): string {
  const language = languageOf(v);
  if (language) return t.translations.find((x) => x.language === language)?.text ?? t.originalText;
  return v === "enhanced" && t.enhancedText != null ? t.enhancedText : t.originalText;
}

function clock(ms: number | null): string {
  if (ms == null) return "";
  const s = Math.floor(ms / 1000);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

function Highlighted({ text, query }: { text: string; query: string }) {
  const parts = useMemo(() => {
    const m = findMatches(text, query);
    if (!m.length) return [text];
    const out: ReactNode[] = [];
    let last = 0;
    m.forEach(([a, b], i) => {
      out.push(text.slice(last, a), <mark key={i}>{text.slice(a, b)}</mark>);
      last = b;
    });
    out.push(text.slice(last));
    return out;
  }, [text, query]);
  return <>{parts}</>;
}

function FolderDialog({ t, folders, onClose }: { t: TranscriptDetail; folders: string[]; onClose: () => void }) {
  const [name, setName] = useState(t.folder ?? "");
  const toast = useStore((s) => s.toast);
  const apply = async (folder: string | null) => {
    try {
      await api.setTranscriptFolder(t.id, folder);
      onClose();
    } catch (e) {
      toast("error", errorMessage(e));
    }
  };
  return (
    <Modal
      title="Move to folder"
      onClose={onClose}
      footer={
        <>
          {t.folder && <Button onClick={() => apply(null)}>Remove from folder</Button>}
          <Button variant="primary" onClick={() => apply(name.trim() || null)}>
            Save
          </Button>
        </>
      }
    >
      <input className="input" list="folder-names" placeholder="Folder name" maxLength={80} value={name} onChange={(e) => setName(e.target.value)} aria-label="Folder name" />
      <datalist id="folder-names">
        {folders.map((f) => (
          <option key={f} value={f} />
        ))}
      </datalist>
    </Modal>
  );
}

/** The people in a recording. A real name replaces "Speaker 1" everywhere in the transcript. */
function Speakers({ text, disabled, onRename }: { text: string; disabled: boolean; onRename: (from: string, to: string) => Promise<void> }) {
  const names = useMemo(() => speakersOf(text), [text]);
  const [who, setWho] = useState("");
  const [name, setName] = useState("");
  if (names.length === 0) return null;
  const from = names.includes(who) ? who : names[0];
  return (
    <form
      className="row"
      onSubmit={async (e) => {
        e.preventDefault();
        await onRename(from, name.trim());
        setName("");
      }}
    >
      <span className="muted">{names.length} speakers</span>
      <div style={{ width: 170 }}>
        <Select ariaLabel="Speaker" value={from} onChange={setWho} options={names.map((n) => ({ value: n, label: n }))} />
      </div>
      <input className="input" style={{ width: 170 }} placeholder="Real name" aria-label="Real name" maxLength={40} value={name} onChange={(e) => setName(e.target.value)} />
      <button type="submit" className="btn btn-secondary btn-sm" disabled={disabled || !name.trim() || name.includes(":")} title={disabled ? "Save your changes first" : undefined}>
        Rename speaker
      </button>
    </form>
  );
}

/** Translates the transcript. The original stays; the buttons above the text switch between them. */
function Translator({ t, view, disabled, onDone, onRemove }: { t: TranscriptDetail; view: View; disabled: boolean; onDone: (language: string) => void; onRemove: (language: string) => void }) {
  const languages = useStore((s) => s.appInfo?.languages) ?? [];
  const preferred = useStore((s) => s.settings!.media.translateTo || s.settings!.voice.translateTo);
  const running = useStore((s) => s.translating);
  const translate = useStore((s) => s.translate);
  const [choice, setChoice] = useState("");
  const shown = t.translations.find((x) => x.language === languageOf(view));
  const target = choice || shown?.language || preferred || (t.languages.includes("en") ? "hi" : "en");
  const busy = running?.id === t.id;
  const exists = t.translations.some((x) => x.language === target);
  return (
    <div className="stack" style={{ gap: 8 }}>
      <div className="row">
        <span className="muted row" style={{ gap: 6 }}>
          <Languages size={15} aria-hidden /> Translate into
        </span>
        <div style={{ width: 200 }}>
          <Select ariaLabel="Translate into" value={target} onChange={setChoice} disabled={busy} options={languages.map((l) => ({ value: l.code, label: l.name }))} />
        </div>
        <Button size="sm" variant={exists ? "secondary" : "primary"} busy={busy} disabled={disabled || (!!running && !busy)} title={disabled ? "Save your changes first" : undefined} onClick={async () => (await translate(t.id, target)) && onDone(target)}>
          {exists ? "Translate again" : "Translate"}
        </Button>
        {shown && !busy && (
          <Button size="sm" variant="ghost" onClick={() => onRemove(shown.language)}>
            Delete this translation
          </Button>
        )}
      </div>
      {busy && (
        <div className="stack" style={{ gap: 4 }}>
          <Progress value={running.total > 1 ? running.done / running.total : null} label="Translating" />
          <p className="hint">
            Translating into {languageName(running.language)}
            {running.total > 1 ? `, part ${running.done + 1} of ${running.total}` : ""}. You can go on working.
          </p>
        </div>
      )}
      {shown?.outdated && !busy && <p className="hint">The transcript was changed after this translation was made. Translate it again to include the changes.</p>}
    </div>
  );
}

function Editor({ id, folders, onDeleted }: { id: string; folders: string[]; onDeleted: () => void }) {
  const toast = useStore((s) => s.toast);
  const go = useStore((s) => s.go);
  const libraryVersion = useStore((s) => s.libraryVersion);
  const [t, setT] = useState<TranscriptDetail | null>(null);
  const [text, setText] = useState("");
  const [view, setView] = useState<View>("original");
  const [title, setTitle] = useState("");
  const [find, setFind] = useState("");
  const [saving, setSaving] = useState(false);
  const [folderOpen, setFolderOpen] = useState(false);
  // Timed segments are built only once the section is opened: a long file can have thousands.
  const [segmentsOpen, setSegmentsOpen] = useState(false);

  const load = useCallback(async (show?: View) => {
    try {
      const d = await api.getTranscript(id);
      setT(d);
      setTitle(d.title);
      const v = show ?? d.selectedTextVersion;
      setView(v);
      setText(textOf(d, v));
    } catch (e) {
      toast("error", errorMessage(e));
    }
  }, [id, toast]);
  useEffect(() => {
    load();
  }, [load]);
  // Refresh metadata (favourite, folder) after external changes without clobbering unsaved text.
  useEffect(() => {
    if (!t) return;
    api.getTranscript(id).then((d) => setT((cur) => (cur ? { ...d } : cur))).catch(() => {});
  }, [libraryVersion]); // eslint-disable-line react-hooks/exhaustive-deps

  if (!t) return <Card>Loading…</Card>;
  const translated = languageOf(view);
  const saved = textOf(t, view);
  const dirty = text !== saved;
  const matches = find ? findMatches(text, find).length : 0;

  const saveText = async () => {
    setSaving(true);
    try {
      const learned = await api.updateTranscriptText(t.id, view, text);
      setT(
        translated
          ? { ...t, translations: t.translations.map((x) => (x.language === translated ? { ...x, text } : x)) }
          : { ...t, ...(view === "enhanced" ? { enhancedText: text } : { originalText: text }), translations: t.translations.map((x) => ({ ...x, outdated: true })) },
      );
      toast("success", learned ? `Saved. Learned ${learned === 1 ? "1 correction" : `${learned} corrections`} from your edit.` : "Saved");
    } catch (e) {
      toast("error", errorMessage(e));
    } finally {
      setSaving(false);
    }
  };

  const switchVersion = async (v: View) => {
    if (dirty && !(await ask("Discard unsaved edits?", { title: "Unsaved changes", kind: "warning", okLabel: "Discard", cancelLabel: "Keep editing" }))) return;
    try {
      // A translation is only looked at; "original" or "enhanced" is remembered.
      if (v === "original" || v === "enhanced") await api.selectTextVersion(t.id, v);
      await load(v);
    } catch (e) {
      toast("error", errorMessage(e));
    }
  };

  const exportAs = async (format: "txt" | "md" | "srt" | "vtt") => {
    if (dirty) return toast("warning", "Save your edits before exporting.");
    const name = translated ? `${t.title} (${languageName(translated)})` : t.title;
    const path = await save({ defaultPath: exportFileName(name, format), filters: [{ name: format.toUpperCase(), extensions: [format] }] });
    if (!path) return;
    try {
      await api.exportTranscript(t.id, format, path, translated);
      toast("success", `Exported ${format.toUpperCase()}`);
    } catch (e) {
      toast("error", errorMessage(e));
    }
  };

  const subtitlesOk = t.hasTimestamps && view === "original";

  return (
    <Card>
      <div className="row">
        <input
          className="input editor-title"
          aria-label="Title"
          value={title}
          maxLength={200}
          onChange={(e) => setTitle(e.target.value)}
          onBlur={async () => {
            const r = titleSchema.safeParse(title);
            if (!r.success) {
              setTitle(t.title);
              return toast("error", r.error.issues[0].message);
            }
            if (r.data !== t.title) {
              try {
                await api.renameTranscript(t.id, r.data);
                setT({ ...t, title: r.data });
              } catch (e) {
                toast("error", errorMessage(e));
              }
            }
          }}
        />
        <button className={`icon-btn ${t.isFavorite ? "on" : ""}`} aria-label={t.isFavorite ? "Remove from favourites" : "Add to favourites"} title={t.isFavorite ? "Remove from favourites" : "Add to favourites"} onClick={() => api.favoriteTranscript(t.id, !t.isFavorite).then(() => setT({ ...t, isFavorite: !t.isFavorite }))}>
          <Star size={18} fill={t.isFavorite ? "currentColor" : "none"} />
        </button>
        <button className="icon-btn" aria-label="Move to folder" title="Move to folder" onClick={() => setFolderOpen(true)}>
          <Folder size={18} />
        </button>
        <button
          className="icon-btn danger"
          aria-label="Delete transcript"
          title="Delete transcript"
          onClick={async () => {
            if (!(await ask(`Delete "${t.title}"? This cannot be undone.`, { title: "Delete transcript", kind: "warning", okLabel: "Delete", cancelLabel: "Keep" }))) return;
            try {
              await api.deleteTranscript(t.id);
              onDeleted();
            } catch (e) {
              toast("error", errorMessage(e));
            }
          }}
        >
          <Trash2 size={18} />
        </button>
      </div>
      <div className="list-sub">
        <span>{SOURCE_LABELS[t.sourceType] ?? t.sourceType}</span>
        <span>{formatDate(t.createdAt)}</span>
        {t.durationMs != null && <span>{formatDuration(t.durationMs)}</span>}
        <span>
          {providerName(t.provider)} · {t.model}
        </span>
        {t.folder && <Badge>{t.folder}</Badge>}
        <span>{wordCount(text)} words</span>
        {t.languages.length > 0 && (
          <span className="row" style={{ gap: 6 }}>
            {t.languages.length === 1 ? "Language" : "Languages"}
            {t.languages.map((l) => (
              <Badge key={l}>{languageName(l)}</Badge>
            ))}
          </span>
        )}
      </div>

      <div className="row">
        {(t.enhancedText != null || t.translations.length > 0) && (
          <Segmented
            ariaLabel="Text version"
            value={view}
            onChange={switchVersion}
            options={[
              { value: "original", label: "Original" },
              ...(t.enhancedText != null ? [{ value: "enhanced", label: "AI-enhanced" }] : []),
              ...t.translations.map((x) => ({ value: `translation:${x.language}`, label: languageName(x.language) })),
            ]}
          />
        )}
        <span className="spacer" />
        <div className="row nowrap" style={{ gap: 8 }}>
          <div className="input-icon" style={{ width: 190 }}>
            <Search size={15} aria-hidden />
            <input className="input" placeholder="Find in text" aria-label="Find in text" value={find} onChange={(e) => setFind(e.target.value)} />
          </div>
          {find && (
            <span className="muted" aria-live="polite">
              {matches} found
            </span>
          )}
        </div>
      </div>

      <Translator
        t={t}
        view={view}
        disabled={dirty}
        onDone={(language) => load(`translation:${language}`)}
        onRemove={async (language) => {
          if (!(await ask(`Delete the translation into ${languageName(language)}? The original stays.`, { title: "Delete translation", kind: "warning", okLabel: "Delete", cancelLabel: "Keep" }))) return;
          try {
            await api.deleteTranslation(t.id, language);
            await load();
          } catch (e) {
            toast("error", errorMessage(e));
          }
        }}
      />

      <Speakers
        text={text}
        disabled={dirty}
        onRename={async (from, to) => {
          try {
            await api.renameSpeaker(t.id, from, to);
            await load(view);
          } catch (e) {
            toast("error", errorMessage(e));
          }
        }}
      />

      <textarea className="textarea editor-text" aria-label="Transcript text" value={text} onChange={(e) => setText(e.target.value)} spellCheck />

      <div className="toolbar">
        <Button variant="primary" disabled={!dirty} busy={saving} onClick={saveText}>
          Save changes
        </Button>
        <span className={`save-state ${dirty ? "dirty" : "saved"}`} aria-live="polite">
          {dirty ? "Unsaved changes" : "All changes saved"}
        </span>
        {dirty && (
          <Button variant="ghost" onClick={() => setText(saved)}>
            Undo changes
          </Button>
        )}
        <span className="spacer" />
        <Button size="sm" icon={<Copy size={14} />} onClick={() => api.copyText(text).then(() => toast("success", "Copied"))}>
          Copy
        </Button>
        <Button size="sm" icon={<Sparkles size={14} />} onClick={() => go("enhance", t.id)}>
          Enhance
        </Button>
      </div>
      <div className="toolbar">
        <span className="muted row" style={{ gap: 6 }}>
          <Download size={14} aria-hidden /> Export
        </span>
        <Button size="sm" variant="ghost" onClick={() => exportAs("txt")}>
          TXT
        </Button>
        <Button size="sm" variant="ghost" onClick={() => exportAs("md")}>
          Markdown
        </Button>
        <Button size="sm" variant="ghost" disabled={!subtitlesOk} title={subtitlesOk ? undefined : "Needs provider timestamps (original version)"} onClick={() => exportAs("srt")}>
          SRT
        </Button>
        <Button size="sm" variant="ghost" disabled={!subtitlesOk} title={subtitlesOk ? undefined : "Needs provider timestamps (original version)"} onClick={() => exportAs("vtt")}>
          VTT
        </Button>
        {!t.hasTimestamps && <span className="hint">Subtitles need timestamps from the provider; this transcript has none.</span>}
      </div>

      {t.hasTimestamps && (
        <details onToggle={(e) => setSegmentsOpen(e.currentTarget.open)}>
          <summary className="muted" style={{ cursor: "pointer" }}>
            Timed segments ({t.segments.length})
          </summary>
          <div className="segments" style={{ marginTop: 10 }}>
            {segmentsOpen && t.segments.map((s) => (
              <div key={s.id} className="segment">
                <span className="time">
                  {clock(s.startMs)}–{clock(s.endMs)}
                </span>
                <span>
                  <Highlighted text={s.text} query={find} />
                </span>
              </div>
            ))}
          </div>
        </details>
      )}
      {folderOpen && <FolderDialog t={t} folders={folders} onClose={() => setFolderOpen(false)} />}
    </Card>
  );
}

export default function Library() {
  const openId = useStore((s) => s.libraryOpenId);
  const go = useStore((s) => s.go);
  const toast = useStore((s) => s.toast);
  const libraryVersion = useStore((s) => s.libraryVersion);
  const [filter, setFilter] = useState<ListFilter>({ query: "", sourceType: "", favoritesOnly: false, folder: null, sort: "newest", limit: 200 });
  const [items, setItems] = useState<TranscriptSummary[]>([]);
  const [folders, setFolders] = useState<string[]>([]);
  const [selected, setSelected] = useState<string | null>(openId);

  useEffect(() => setSelected(openId), [openId]);
  useEffect(() => {
    const t = window.setTimeout(() => {
      api.listTranscripts(filter).then(setItems).catch((e) => toast("error", errorMessage(e)));
      api.listFolders().then(setFolders).catch(() => {});
    }, 150);
    return () => window.clearTimeout(t);
  }, [filter, libraryVersion, toast]);

  return (
    <div className="page wide">
      <PageHeader
        title="Library"
        subtitle="Every dictation, recording transcript and file transcript, stored only on this PC."
        actions={
          <Button
            variant="danger"
            size="sm"
            icon={<Trash2 size={14} />}
            disabled={items.length === 0}
            onClick={async () => {
              if (!(await ask("Delete ALL transcripts from the library? Recordings (audio files) are kept. This cannot be undone.", { title: "Clear history", kind: "warning", okLabel: "Delete all", cancelLabel: "Cancel" }))) return;
              try {
                const n = await api.clearHistory();
                setSelected(null);
                toast("success", `Deleted ${n} transcript(s).`);
              } catch (e) {
                toast("error", errorMessage(e));
              }
            }}
          >
            Clear history
          </Button>
        }
      />
      <div className="library">
        <Card className="flush">
          <div className="filters">
            <div className="input-icon">
              <Search size={15} aria-hidden />
              <input className="input" placeholder="Search titles and text" aria-label="Search transcripts" value={filter.query} onChange={(e) => setFilter({ ...filter, query: e.target.value })} />
            </div>
            <div className="row" style={{ flexWrap: "nowrap" }}>
              <Select
                ariaLabel="Source"
                value={filter.sourceType ?? ""}
                onChange={(v) => setFilter({ ...filter, sourceType: v })}
                options={[
                  { value: "", label: "All sources" },
                  { value: "dictation", label: "Dictations" },
                  { value: "recording", label: "Recordings" },
                  { value: "file", label: "Imported files" },
                ]}
              />
              <Select
                ariaLabel="Sort"
                value={filter.sort ?? "newest"}
                onChange={(v) => setFilter({ ...filter, sort: v })}
                options={[
                  { value: "newest", label: "Newest" },
                  { value: "oldest", label: "Oldest" },
                  { value: "title", label: "Title" },
                ]}
              />
              <button className={`icon-btn ${filter.favoritesOnly ? "on" : ""}`} aria-pressed={filter.favoritesOnly} aria-label="Favourites only" title="Favourites only" onClick={() => setFilter({ ...filter, favoritesOnly: !filter.favoritesOnly })}>
                <Star size={17} fill={filter.favoritesOnly ? "currentColor" : "none"} />
              </button>
            </div>
            {folders.length > 0 && (
              <Select
                ariaLabel="Folder"
                value={filter.folder ?? ""}
                onChange={(v) => setFilter({ ...filter, folder: v || null })}
                options={[{ value: "", label: "All folders" }, ...folders.map((f) => ({ value: f, label: f }))]}
              />
            )}
          </div>
          {items.length > 0 && (
            <div className="list-count">
              {items.length === 1 ? "1 transcript" : `${items.length} transcripts`}
              {items.length >= (filter.limit ?? 200) ? " (showing the newest; refine the search to see more)" : ""}
            </div>
          )}
          {items.length === 0 ? (
            <Empty icon={<BookText size={26} />} title={filter.query ? "No matches" : "No transcripts yet"}>
              {filter.query ? "Try different words." : "Use voice typing, transcribe a recording, or import a file."}
            </Empty>
          ) : (
            <div className="list" role="listbox" aria-label="Transcripts">
              {items.map((t) => (
                <div
                  key={t.id}
                  role="option"
                  aria-selected={selected === t.id}
                  tabIndex={0}
                  className={`list-item clickable ${selected === t.id ? "selected" : ""}`}
                  onClick={() => setSelected(t.id)}
                  onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && (e.preventDefault(), setSelected(t.id))}
                >
                  <div className="list-main">
                    <span className="list-title">
                      {t.isFavorite && <Star size={12} fill="var(--warn)" color="var(--warn)" />} {t.title}
                    </span>
                    <span className="list-preview">{t.preview || <em className="muted">Empty</em>}</span>
                    <span className="list-sub">
                      <span>{SOURCE_LABELS[t.sourceType] ?? t.sourceType}</span>
                      <span>{formatDate(t.createdAt)}</span>
                      {t.languages.map((l) => (
                        <Badge key={l}>{languageName(l)}</Badge>
                      ))}
                      {t.hasEnhanced && <Badge tone="accent">Enhanced</Badge>}
                    </span>
                  </div>
                </div>
              ))}
            </div>
          )}
        </Card>
        {selected ? (
          <Editor key={selected} id={selected} folders={folders} onDeleted={() => { setSelected(null); go("library", null); }} />
        ) : (
          <Card>
            <Empty icon={<BookText size={26} />} title="Select a transcript">
              Open a transcript to read, edit, enhance or export it.
            </Empty>
          </Card>
        )}
      </div>
    </div>
  );
}
