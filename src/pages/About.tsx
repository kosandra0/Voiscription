import { Copy, ExternalLink } from "../components/Icon";
import { AnimatedLogo } from "../components/AnimatedLogo";
import { SocialIcon, type Brand } from "../components/SocialIcon";
import { Button, Card, PageHeader } from "../components/ui";
import { ANDROID_RELEASES, RELEASES } from "../lib/changelog";
import { HERE, isAndroid } from "../lib/platform";
import { api, errorMessage } from "../lib/tauri";
import { useStore } from "../store";

const ACCOUNTS: Array<{ brand: Exclude<Brand, "discord">; name: string; account: string }> = [
  { brand: "github", name: "GitHub", account: "kosandra0" },
  { brand: "instagram", name: "Instagram", account: "i.have.lost.it.all" },
  { brand: "telegram", name: "Telegram", account: "@i_am_the_last_passenger" },
];
const DISCORD = "3.11.17";

export default function About() {
  const version = useStore((s) => s.appInfo?.version);
  const go = useStore((s) => s.go);
  const toast = useStore((s) => s.toast);
  const open = (link: string) => api.openAboutLink(link).catch((e) => toast("error", errorMessage(e)));
  const build = (isAndroid ? ANDROID_RELEASES : RELEASES).find((r) => r.version === version)?.build;
  return (
    <div className="page">
      <PageHeader title="About" subtitle="The app and the person who makes it." />

      <Card>
        <div className="about-app">
          <AnimatedLogo size={96} />
          <div>
            <h2>Voiscription</h2>
            <p className="muted">
              Version {version ?? "…"}
              {build != null && `, build ${build}`}
            </p>
          </div>
        </div>
        <p>Voice typing in {isAndroid ? "any app on your phone" : "any Windows program"}, a recording studio, and transcripts of audio and video files in many languages, also mixed ones.</p>
        <p className="muted">Recordings, transcripts and settings stay on {HERE}. Sound and text go only to the AI providers you connect yourself, or to none if you use an offline model.</p>
        <div className="row">
          <Button onClick={() => go("updates")}>What is new</Button>
          <Button onClick={() => go("guide")}>Open the guide</Button>
          <Button icon={<ExternalLink size={15} />} onClick={() => open("source")}>
            Source code and downloads
          </Button>
        </div>
      </Card>

      <Card title="The developer">
        <p>
          I am <strong>kosandra0</strong>. I am 20 years old and a BSc Computer Science student. I explore different kinds of AI models, I like to gather ideas for development, and I like to explore a lot of things. Most of all I like building software, websites and PC utilities, and Voiscription is my own project. If something does not work, or you have an idea, write to me.
        </p>
        <p className="muted">
          <strong>Coming soon:</strong> an Android version of Voiscription.
        </p>
        <ul className="accounts">
          {ACCOUNTS.map((a) => (
            <li key={a.brand}>
              <button type="button" className="account" onClick={() => open(a.brand)} aria-label={`${a.name}: ${a.account} (opens your browser)`}>
                <SocialIcon brand={a.brand} />
                <span>
                  <strong>{a.name}</strong>
                  <span className="muted">{a.account}</span>
                </span>
                <ExternalLink size={15} aria-hidden />
              </button>
            </li>
          ))}
          <li>
            <button type="button" className="account" title="Discord has no address for a profile. Add this name as a friend." aria-label={`Discord: copy the username ${DISCORD}`} onClick={() => api.copyText(DISCORD).then(() => toast("success", "Discord username copied"), (e) => toast("error", errorMessage(e)))}>
              <SocialIcon brand="discord" />
              <span>
                <strong>Discord</strong>
                <span className="muted">
                  {DISCORD} (Last Wayferer)
                </span>
              </span>
              <Copy size={15} aria-hidden />
            </button>
          </li>
        </ul>
      </Card>
    </div>
  );
}
