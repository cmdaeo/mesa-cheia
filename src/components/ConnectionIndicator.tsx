import { useEffect, useRef, useState } from "react";
import { Activity, ChevronLeft, WifiOff } from "lucide-react";
import { isDesktop } from "../lib/api";
import { SyncSocket, wsUrlBrowser, type SocketStatus } from "../lib/ws";
import { invoke } from "@tauri-apps/api/core";

const HISTORY = 14;
const COLLAPSED_KEY = "mc.conn.collapsed";

export default function ConnectionIndicator() {
  const [status, setStatus] = useState<SocketStatus>("connecting");
  const [latency, setLatency] = useState<number | null>(null);
  const [samples, setSamples] = useState<number[]>([]);
  const [collapsed, setCollapsed] = useState(
    () => localStorage.getItem(COLLAPSED_KEY) === "1"
  );
  const [txActive, setTxActive] = useState(false);
  const [rxActive, setRxActive] = useState(false);

  const pingStart = useRef<number>(0);
  const txTimer = useRef<number>(0);
  const rxTimer = useRef<number>(0);

  const pulseTx = () => {
    window.clearTimeout(txTimer.current);
    setTxActive(false);
    requestAnimationFrame(() => {
      setTxActive(true);
      txTimer.current = window.setTimeout(() => setTxActive(false), 360);
    });
  };

  const pulseRx = () => {
    window.clearTimeout(rxTimer.current);
    setRxActive(false);
    requestAnimationFrame(() => {
      setRxActive(true);
      rxTimer.current = window.setTimeout(() => setRxActive(false), 380);
    });
  };

  const toggleCollapsed = () => {
    setCollapsed((prev) => {
      const next = !prev;
      localStorage.setItem(COLLAPSED_KEY, next ? "1" : "0");
      return next;
    });
  };

  // Hook window.fetch (covers both browser HTTP and Tauri v2 WebView2 IPC calls)
  useEffect(() => {
    const origFetch = window.fetch.bind(window);
    let hooked = false;

    try {
      window.fetch = async (...args) => {
        pulseTx();
        try {
          const res = await origFetch(...args);
          pulseRx();
          return res;
        } catch (err) {
          pulseRx();
          throw err;
        }
      };
      hooked = true;
    } catch {
      hooked = false;
    }

    return () => {
      if (hooked) {
        try {
          window.fetch = origFetch;
        } catch {
          // Ignore if locked
        }
      }
      window.clearTimeout(txTimer.current);
      window.clearTimeout(rxTimer.current);
    };
  }, []);

  useEffect(() => {
    let disposed = false;
    const record = (ms: number) => {
      if (disposed) return;
      const clamped = Math.max(1, Math.round(ms));
      setLatency(clamped);
      setSamples((s) => [...s, clamped].slice(-HISTORY));
      setStatus("open");
    };

    if (isDesktop) {
      let timer = 0;
      const ping = async () => {
        const t0 = performance.now();
        pulseTx();
        try {
          await invoke("list_presets");
          pulseRx();
          record(performance.now() - t0);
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
        pulseRx();
        const e = evt as { type?: string; ts?: number };
        if (e?.type === "pong") {
          if (typeof e.ts === "number" && e.ts > 0) {
            const now = e.ts > 1e12 ? Date.now() : performance.now();
            record(now - e.ts);
          } else if (pingStart.current > 0) {
            record(performance.now() - pingStart.current);
            pingStart.current = 0;
          } else {
            setStatus("open");
          }
        } else if (e?.type === "hello" || e?.type === "refresh") {
          setStatus("open");
        }
      },
      (s) => {
        if (disposed) return;
        setStatus(s);
        if (s === "open") pingStart.current = performance.now();
        if (s === "closed") {
          pingStart.current = 0;
          setLatency(null);
        }
      }
    );
    sock.connect();

    const maybeSend = (sock as unknown as { send?: (payload: unknown) => void }).send;
    let pingTimer = 0;
    if (typeof maybeSend === "function") {
      pingTimer = window.setInterval(() => {
        if (disposed) return;
        pingStart.current = performance.now();
        pulseTx();
        try {
          maybeSend.call(sock, { type: "ping", ts: Date.now() });
        } catch {
          // Ignore send errors while socket reconnects
        }
      }, 3000);
    }

    return () => {
      disposed = true;
      if (pingTimer) clearInterval(pingTimer);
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
      ? latency !== null
        ? `${latency} ms`
        : "ligado"
      : status === "connecting"
      ? "a ligar"
      : "offline";

  const isAlert = status !== "open" || (latency !== null && latency > 220);
  const peak = Math.max(60, ...samples);

  return (
    <>
      <style>{`
        @keyframes mc-tx-out {
          0% { transform: scale(1); opacity: 0.85; }
          100% { transform: scale(2.8); opacity: 0; }
        }
        @keyframes mc-rx-in {
          0% { transform: scale(2.6); opacity: 0; }
          45% { opacity: 0.9; }
          100% { transform: scale(0.95); opacity: 0; }
        }
      `}</style>

      {collapsed ? (
        <button
          type="button"
          onClick={toggleCollapsed}
          className="fixed bottom-2.5 left-2.5 z-30 p-2 rounded-full group focus:outline-none"
          title={`${label} (clicar para expandir)`}
          aria-label="Expandir indicador de ligação"
        >
          <span className="relative flex items-center justify-center w-2.5 h-2.5">
            {txActive && (
              <span
                className="absolute inset-0 rounded-full pointer-events-none"
                style={{
                  border: `1.5px solid ${tone}`,
                  animation: "mc-tx-out 360ms cubic-bezier(0.16, 1, 0.3, 1) forwards",
                }}
              />
            )}
            {rxActive && (
              <span
                className="absolute inset-0 rounded-full pointer-events-none"
                style={{
                  border: `1.5px solid ${tone}`,
                  animation: "mc-rx-in 380ms cubic-bezier(0.22, 1, 0.36, 1) forwards",
                }}
              />
            )}
            <span
              className={`w-2.5 h-2.5 rounded-full transition-transform duration-150 group-hover:scale-125 ${
                isAlert ? "animate-pulse" : ""
              }`}
              style={{
                background: tone,
                transform: txActive
                  ? "scale(1.25)"
                  : rxActive
                  ? "scale(0.85)"
                  : undefined,
                filter: rxActive ? "brightness(1.5)" : undefined,
                boxShadow: `0 0 8px color-mix(in oklab, ${tone} 65%, transparent)`,
              }}
            />
          </span>
        </button>
      ) : (
        <div
          className="fixed bottom-3 left-3 z-30 flex items-center gap-2 pl-2 pr-1.5 py-1.5 rounded-lg text-[10px] font-mono uppercase tracking-wider select-none backdrop-blur-md"
          style={{
            color: tone,
            background: `color-mix(in oklab, ${tone} 12%, var(--bg-surface))`,
            border: `1px solid color-mix(in oklab, ${tone} 30%, transparent)`,
          }}
          title={
            isDesktop
              ? `Latência do processo local · ${label}`
              : `Estado da rede local · ${label}`
          }
        >
          {status === "open" ? (
            <Activity
              size={11}
              className={`transition-transform duration-150 ${
                latency && latency > 220 ? "animate-pulse" : ""
              }`}
              style={{
                transform: txActive
                  ? "translateY(-1px) scale(1.15)"
                  : rxActive
                  ? "translateY(1px) scale(0.92)"
                  : undefined,
              }}
            />
          ) : (
            <WifiOff
              size={11}
              className={status === "connecting" ? "animate-pulse" : ""}
            />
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
          <button
            type="button"
            onClick={toggleCollapsed}
            className="ml-0.5 p-0.5 rounded opacity-60 hover:opacity-100 hover:bg-black/10 transition"
            title="Minimizar indicador"
            aria-label="Minimizar indicador de ligação"
          >
            <ChevronLeft size={11} />
          </button>
        </div>
      )}
    </>
  );
}