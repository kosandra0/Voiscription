// The Voiscription logo with its sound waves moving (a short silent loop with a transparent background).
// Shows the still logo instead when animations are off, when the PC asks for less motion, or in low-resource mode.
import { useEffect, useRef } from "react";
import still from "../assets/logo.png";
import loop from "../assets/logo-loop.webm";
import { useStore } from "../store";

export function AnimatedLogo({ size, className = "" }: { size: number; className?: string }) {
  const animations = useStore((s) => s.settings?.appearance.animations ?? true);
  const lowRes = useStore((s) => s.appInfo?.lowResourceActive ?? false);
  const reduced = typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
  const video = useRef<HTMLVideoElement>(null);
  const moving = animations && !lowRes && !reduced;

  // Nothing plays while the window is hidden or minimised.
  useEffect(() => {
    const v = video.current;
    if (!v) return;
    const sync = () => void (document.hidden ? v.pause() : v.play().catch(() => {}));
    document.addEventListener("visibilitychange", sync);
    return () => document.removeEventListener("visibilitychange", sync);
  }, [moving]);

  if (!moving) return <img className={`logo-mark ${className}`} src={still} alt="" width={size} height={size} draggable={false} />;
  return (
    <video
      ref={video}
      className={`logo-mark ${className}`}
      src={loop}
      poster={still}
      width={size}
      height={size}
      autoPlay
      loop
      muted
      playsInline
      disablePictureInPicture
      disableRemotePlayback
      aria-hidden
      tabIndex={-1}
    />
  );
}
