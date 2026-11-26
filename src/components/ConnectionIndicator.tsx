import { useEffect, useRef, useState } from "react";
import { Activity, WifiOff } from "lucide-react";
import { isDesktop } from "../lib/api";
import { SyncSocket, wsUrlBrowser, type SocketStatus } from "../lib/ws";
import { invoke } from "@tauri-apps/api/core";

const HISTORY = 14;

export default function ConnectionIndicator() {
  const [status, setStatus] = useState<SocketStatus>("connecting");
  const [latency, setLatency] = useState<number | null>(null);
  const [samples, setSamples] = useState<number[]>([]);
  const pingStart = useRef(0);

  useEffect(() => {
    let disposed = false;
    const record = (ms: number) => {
      if (disposed) return;
      setLatency(ms);
      setSamples((s) => [...s, ms].slice(-HISTORY));
      setStatus("open");
    };

    if (isDesktop) {
      let timer = 0;
      const ping = async () => {
        const t0 = performance.now();
        try {
          await invoke("list_presets");
          record(Math.max(1, Math.round(performance.now() - t0)));
        } catch {
          if (!disposed) {
            setStatus("closed");
            setLatency(null);
          }
        }
      };
      ping();
      timer = window.setInterval(ping, 3000);
      return () => {
        disposed = true;
        clearInterval(timer);
      };
    }

    const sock = new SyncSocket(
      wsUrlBrowser(),
      (evt) => {
        const e = evt as { type?: string };
        if (e?.type === "pong") {
          record(Math.max(1, Math.round(performance.now() - pingStart.current)));
        } else if (e?.type === "hello" || e?.type === "refresh") {
          setStatus("open");
        }
      },
      (s) => {
        if (disposed) return;
        setStatus(s);
        if (s === "open") pingStart.current = performance.now();
        if (s === "closed") setLatency(null);
      }
    );
    sock.connect();
    return () => {
      disposed = true;
      sock.close();
    };
  }, []);

  const tone =
    status === "open"
      ? latency !== null && latency > 220
        ? "var(--brass)"
        : "var(--felt)"
      : status === "connecting"
      ? "var(--brass)"
      : "var(--clay)";

  const label =
    status === "open"
      ? `${latency ?? "-"} ms`
      : status === "connecting"
      ? "a ligar"
      : "offline";

  const peak = Math.max(60, ...samples);

  return (
    <div
      className="fixed bottom-3 left-3 z-30 flex items-center gap-2 pl-2 pr-2.5 py-1.5 rounded-lg text-[10px] font-mono uppercase tracking-wider select-none backdrop-blur-md"
      style={{
        color: tone,
        background: `color-mix(in oklab, ${tone} 12%, var(--bg-surface))`,
        border: `1px solid color-mix(in oklab, ${tone} 30%, transparent)`,
      }}
      title={
        isDesktop
          ? `Latência do processo local · ${label}`
          : `Latência da rede local · ${label}`
      }
    >
      {status === "open" ? (
        <Activity size={11} className={latency && latency > 220 ? "animate-pulse" : ""} />
      ) : (
        <WifiOff size={11} className={status === "connecting" ? "animate-pulse" : ""} />
      )}
      <span className="tabular-nums">{label}</span>
      {samples.length > 1 && (
        <svg width="42" height="12" viewBox="0 0 42 12" aria-hidden="true">
          {samples.map((v, i) => {
            const h = Math.max(1.5, (v / peak) * 11);
            return (
              <rect
                key={i}
                x={i * 3}
                y={12 - h}
                width="2"
                height={h}
                rx="1"
                fill={tone}
                opacity={0.3 + (i / samples.length) * 0.7}
              />
            );
          })}
        </svg>
      )}
      <span className="opacity-55 hidden sm:inline">{isDesktop ? "local" : "rede"}</span>
    </div>
  );
}