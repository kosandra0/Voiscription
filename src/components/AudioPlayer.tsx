// Plays a recording with controls in the colours of the theme. The browser's own player cannot be coloured.
import { useEffect, useRef, useState } from "react";
import { Pause, Play, Volume2, VolumeX } from "lucide-react";
import { formatDuration } from "../lib/formatting";

const SPEEDS = [1, 1.25, 1.5, 2, 0.75];

/** `jump` plays from a moment in seconds; a new object jumps again. */
export function AudioPlayer({ src, title, durationMs, jump, onError }: { src: string; title: string; durationMs: number | null; jump?: { to: number } | null; onError: () => void }) {
  const audio = useRef<HTMLAudioElement>(null);
  const [playing, setPlaying] = useState(false);
  const [at, setAt] = useState(0);
  const [length, setLength] = useState((durationMs ?? 0) / 1000);
  const [volume, setVolume] = useState(1);
  const [muted, setMuted] = useState(false);
  const [speed, setSpeed] = useState(0);

  useEffect(() => {
    if (!audio.current) return;
    audio.current.volume = volume;
    audio.current.muted = muted;
    audio.current.playbackRate = SPEEDS[speed];
  }, [volume, muted, speed]);

  const toggle = () => {
    const a = audio.current;
    if (!a) return;
    if (a.paused) a.play().catch(() => {});
    else a.pause();
  };
  const seek = (s: number) => {
    setAt(s);
    if (audio.current) audio.current.currentTime = s;
  };
  useEffect(() => {
    if (!jump || !audio.current) return;
    seek(jump.to);
    audio.current.play().catch(() => {});
  }, [jump]);
  const silent = muted || volume === 0;

  return (
    <div className="player" role="group" aria-label={`Player for ${title}`}>
      <audio
        ref={audio}
        autoPlay
        src={src}
        onPlay={() => setPlaying(true)}
        onPause={() => setPlaying(false)}
        onTimeUpdate={(e) => setAt(e.currentTarget.currentTime)}
        onLoadedMetadata={(e) => Number.isFinite(e.currentTarget.duration) && setLength(e.currentTarget.duration)}
        onError={onError}
      />
      <button type="button" className="player-play" aria-label={playing ? "Pause playback" : "Resume playback"} title={playing ? "Pause" : "Play"} onClick={toggle}>
        {playing ? <Pause size={16} fill="currentColor" aria-hidden /> : <Play size={16} fill="currentColor" aria-hidden />}
      </button>
      <span className="player-time">{formatDuration(at * 1000)}</span>
      <input
        className="range"
        type="range"
        min={0}
        max={Math.max(length, 0.1)}
        step={0.1}
        value={Math.min(at, length)}
        aria-label="Position"
        aria-valuetext={`${formatDuration(at * 1000)} of ${formatDuration(length * 1000)}`}
        onChange={(e) => seek(Number(e.target.value))}
      />
      <span className="player-time">{formatDuration(length * 1000)}</span>
      <button type="button" className="icon-btn player-speed" aria-label={`Playback speed ${SPEEDS[speed]}`} title="Playback speed" onClick={() => setSpeed((speed + 1) % SPEEDS.length)}>
        {SPEEDS[speed]}×
      </button>
      <button type="button" className="icon-btn" aria-label={silent ? "Turn sound on" : "Mute"} title={silent ? "Turn sound on" : "Mute"} onClick={() => (volume === 0 ? (setVolume(1), setMuted(false)) : setMuted(!muted))}>
        {silent ? <VolumeX size={17} aria-hidden /> : <Volume2 size={17} aria-hidden />}
      </button>
      <input className="range player-volume" type="range" min={0} max={1} step={0.05} value={muted ? 0 : volume} aria-label="Volume" onChange={(e) => (setMuted(false), setVolume(Number(e.target.value)))} />
    </div>
  );
}
