import { CircleAlert, Plus, Wrench, Zap } from "lucide-react";
import type { ReactNode } from "react";
import { ANDROID_RELEASES, RELEASES, type Release } from "../lib/changelog";
import { isAndroid } from "../lib/platform";
import { formatDay } from "../lib/formatting";
import { useStore } from "../store";
import { Badge, Card, PageHeader } from "../components/ui";

function Section({ icon, title, items }: { icon: ReactNode; title: string; items?: string[] }) {
  if (!items?.length) return null;
  return (
    <div className="log-section">
      <h3>
        {icon} {title}
      </h3>
      <ul>
        {items.map((t) => (
          <li key={t}>{t}</li>
        ))}
      </ul>
    </div>
  );
}

function ReleaseCard({ r, current }: { r: Release; current: boolean }) {
  return (
    <Card
      title={r.title}
      actions={
        <>
          {current && <Badge tone="good">This version</Badge>}
          <Badge tone="outline">
            {r.version} · build {r.build}
          </Badge>
        </>
      }
      description={<time dateTime={r.date}>{formatDay(r.date)}</time>}
    >
      <Section icon={<Plus size={15} aria-hidden />} title="New" items={r.added} />
      <Section icon={<Zap size={15} aria-hidden />} title="Improved" items={r.improved} />
      <Section icon={<Wrench size={15} aria-hidden />} title="Fixed" items={r.fixed} />
      <Section icon={<CircleAlert size={15} aria-hidden />} title="Still open" items={r.known} />
    </Card>
  );
}

export default function Updates() {
  const version = useStore((s) => s.appInfo?.version);
  // Each app shows its own log: the Android and Windows versions are numbered separately.
  const releases = isAndroid ? ANDROID_RELEASES : RELEASES;
  return (
    <div className="page">
      <PageHeader title="Update Log" subtitle={isAndroid ? "What changed in each Android version, newest first." : "What changed in each build, newest first."} />
      {releases.map((r, i) => (
        <ReleaseCard key={`${r.version}-${r.build}`} r={r} current={i === 0 && r.version === version} />
      ))}
    </div>
  );
}
