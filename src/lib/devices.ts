// The microphones of this PC. The list follows when one is plugged in or removed.
import { useCallback, useEffect, useState } from "react";
import { api, type InputDevice } from "./tauri";

export function useInputDevices(onError?: (e: unknown) => void): { devices: InputDevice[] | null; loading: boolean; reload: () => Promise<void> } {
  const [devices, setDevices] = useState<InputDevice[] | null>(null);
  const [loading, setLoading] = useState(false);
  const reload = useCallback(async () => {
    setLoading(true);
    try {
      setDevices(await api.listInputDevices());
    } catch (e) {
      setDevices([]);
      onError?.(e);
    } finally {
      setLoading(false);
    }
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    void reload();
    let timer = 0;
    // Windows reports one new device several times.
    const changed = () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(() => void reload(), 600);
    };
    const media = navigator.mediaDevices as MediaDevices | undefined;
    media?.addEventListener("devicechange", changed);
    // Also on coming back to the window, in case the browser part missed it.
    window.addEventListener("focus", changed);
    return () => {
      window.clearTimeout(timer);
      media?.removeEventListener("devicechange", changed);
      window.removeEventListener("focus", changed);
    };
  }, [reload]);
  return { devices, loading, reload };
}
