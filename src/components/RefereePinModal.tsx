import { useCallback, useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { QRCodeSVG } from "qrcode.react";
import {
  X, KeyRound, Copy, Check, Smartphone, Loader2, Clock, Lock, Unlock, RefreshCw, Radio,
} from "lucide-react";
import { api, isDesktop } from "../lib/api";
import type { RemoteInfo, TableConfig, TableRefereeClaimView } from "../lib/types";
import { REFEREE_TAKEN_MESSAGE } from "../lib/referee";
import { toast } from "../lib/toast";

interface Props {
  table: TableConfig;
  onClose: () => void;
}

const DURATION_OPTIONS = [1800, 3600, 7200, 14400, 86400];

function pickDuration(remainingSeconds: number): number {
  return DURATION_OPTIONS.reduce(
    (best, opt) =>
      Math.abs(opt - remainingSeconds) < Math.abs(best - remainingSeconds) ? opt : best,
    3600,
  );
}

export default function RefereePinModal({ table, onClose }: Props) {
  const [pin, setPin] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [startingServer, setStartingServer] = useState(false);
  const [copied, setCopied] = useState(false);
  const [duration, setDuration] = useState(3600);
  const [claim, setClaim] = useState<TableRefereeClaimView | null>(null);
  const [remote, setRemote] = useState<RemoteInfo | null>(null);
  const [releasing, setReleasing] = useState(false);

  const generatePin = useCallback(
    async (ttlSeconds: number) => {
      setBusy(true);
      try {
        const p = await api.generateRefereePin(table.id, ttlSeconds);
        setPin(p);
      } catch (e) {
        toast.error(e instanceof Error ? e.message : String(e));
      } finally {
        setBusy(false);
      }
    },
    [table.id]
  );

  // Reutiliza o PIN ativo para não invalidar um árbitro já ligado à mesa.
  useEffect(() => {
    let disposed = false;
    (async () => {
      setBusy(true);
      try {
        const existing = await api.getTablePin(table.id);
        if (disposed) return;
        if (existing) {
          setPin(existing.pin);
          const remaining = Math.max(
            60,
            existing.expires_at - Math.floor(Date.now() / 1000),
          );
          setDuration(pickDuration(remaining));
          setBusy(false);
        } else {
          setBusy(false);
          await generatePin(3600);
        }
      } catch (e) {
        if (!disposed) {
          setBusy(false);
          toast.error(e instanceof Error ? e.message : String(e));
        }
      }
    })();
    return () => {
      disposed = true;
    };
  }, [table.id, generatePin]);

  useEffect(() => {
    let disposed = false;
    api
      .getRemoteInfo()
      .then((info) => {
        if (!disposed) setRemote(info);
      })
      .catch(() => {});
    return () => {
      disposed = true;
    };
  }, []);

  useEffect(() => {
    let disposed = false;
    const load = async () => {
      try {
        const c = await api.getTableRefereeClaim(table.id);
        if (!disposed) setClaim(c);
      } catch {
        // silencioso: o estado do bloqueio é apenas informativo
      }
    };
    void load();
    const timer = window.setInterval(() => void load(), 2000);
    return () => {
      disposed = true;
      window.clearInterval(timer);
    };
  }, [table.id]);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") onClose();
    }
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [onClose]);

  const locked = Boolean(claim?.claimed);

  const baseUrl = (() => {
    if (remote?.running && remote.ip && remote.port) return `http://${remote.ip}:${remote.port}`;
    if (remote?.url) return remote.url;
    if (!isDesktop && typeof window !== "undefined") return window.location.origin;
    return null;
  })();
  const refereePath = pin ? `/referee?pin=${encodeURIComponent(pin)}&table=${table.id}` : "";
  const shareUrl = pin && baseUrl ? `${baseUrl}${refereePath}` : "";

  async function startLocalServer() {
    setStartingServer(true);
    try {
      const info = await api.startRemoteServer(8080);
      setRemote(info);
      toast.success("Servidor local iniciado");
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      setStartingServer(false);
    }
  }

  async function copyPin() {
    if (!shareUrl) return;
    try {
      await navigator.clipboard.writeText(shareUrl);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
      toast.success("Link copiado");
    } catch {
      toast.error("Não foi possível copiar");
    }
  }

  async function releaseTable() {
    setReleasing(true);
    try {
      const next = await api.releaseTableReferee(table.id);
      setClaim(next);
      toast.success("Mesa libertada - outro telemóvel já pode assumir com este PIN");
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      setReleasing(false);
    }
  }

  async function rotatePin() {
    const wasLocked = locked;
    await generatePin(duration);
    if (wasLocked) {
      setClaim({ table_id: table.id, claimed: false, round: null, claimed_at: null, last_seen_at: null });
      toast.info("Novo PIN gerado - o árbitro anterior deixou de estar ligado");
    } else {
      toast.info("Novo PIN gerado");
    }
  }

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="referee-pin-title"
      className="fixed inset-0 z-[110] grid place-items-center p-4"
      style={{ background: "var(--scrim)" }}
      onClick={onClose}
    >
      <div className="surface-overlay rounded-xl p-5 max-w-md w-full animate-rise" onClick={(e) => e.stopPropagation()}>
        <div className="flex items-center justify-between mb-4">
          <div className="flex items-center gap-2">
            <KeyRound size={18} style={{ color: "var(--wine)" }} />
            <h2 id="referee-pin-title" className="text-base font-bold">PIN de Árbitro · {table.name}</h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Fechar"
            className="w-8 h-8 rounded grid place-items-center hover:bg-[var(--bg-hover)]"
          >
            <X size={16} />
          </button>
        </div>

        <p className="text-xs text-[var(--text-secondary)] mb-4 leading-snug">
          Partilha este PIN ou o link com o árbitro da mesa. Ele poderá submeter o resultado diretamente do telemóvel, sem precisar de password de operador.
        </p>

        {busy ? (
          <div className="py-10 text-center">
            <Loader2 size={24} className="animate-spin mx-auto mb-2" style={{ color: "var(--wine)" }} />
            <p className="text-xs text-[var(--text-muted)]">A preparar PIN…</p>
          </div>
        ) : pin ? (
          <>
            <div className="relative mb-4">
              <div
                className={`rounded-xl p-6 text-center ${locked ? "opacity-40 blur-[2px] select-none pointer-events-none" : ""}`}
                style={{
                  background: "color-mix(in oklab, var(--wine) 10%, transparent)",
                  border: "2px dashed var(--wine)",
                }}
              >
                <div className="text-[10px] font-mono uppercase tracking-widest text-[var(--text-muted)] mb-1">PIN de 6 dígitos</div>
                <div className="font-mono text-5xl font-black tracking-wider" style={{ color: "var(--wine)" }}>
                  {pin}
                </div>
              </div>
              {locked && (
                <div className="absolute inset-0 grid place-items-center">
                  <span className="flex items-center gap-1.5 text-[11px] font-bold px-3 py-1.5 rounded-full surface-overlay" style={{ border: "1px solid var(--border-subtle)" }}>
                    <Lock size={12} style={{ color: "var(--wine)" }} /> Mesa ocupada
                  </span>
                </div>
              )}
            </div>

            {locked && (
              <div
                role="status"
                className="rounded-xl p-3.5 mb-4 text-xs"
                style={{
                  background: "color-mix(in oklab, var(--clay) 11%, transparent)",
                  border: "1px solid color-mix(in oklab, var(--clay) 30%, transparent)",
                }}
              >
                <div className="flex items-start gap-2.5">
                  <Lock size={15} className="shrink-0 mt-0.5" style={{ color: "var(--clay)" }} />
                  <div className="min-w-0">
                    <div className="font-bold text-[var(--text-primary)]">{REFEREE_TAKEN_MESSAGE}</div>
                    <p className="text-[var(--text-secondary)] leading-snug mt-0.5">
                      A mesa está a ser arbitrada neste momento{claim?.round ? ` (ronda ${claim.round})` : ""}. Podes libertar a mesa para outro telemóvel assumir com este PIN, ou gerar um novo PIN (desliga o árbitro atual).
                    </p>
                  </div>
                </div>
                <div className="flex gap-2 mt-3">
                  <button
                    type="button"
                    onClick={releaseTable}
                    disabled={releasing || busy}
                    className="btn flex-1 h-9 text-xs"
                  >
                    {releasing ? <Loader2 size={13} className="animate-spin" /> : <Unlock size={13} />}
                    Libertar mesa
                  </button>
                  <button
                    type="button"
                    onClick={() => void rotatePin()}
                    disabled={busy}
                    className="btn flex-1 h-9 text-xs"
                  >
                    <RefreshCw size={13} /> Gerar novo PIN
                  </button>
                </div>
              </div>
            )}

            <div className="flex items-center gap-4 mb-4">
              <div className={`p-2 bg-white rounded-xl border border-[var(--border-subtle)] shrink-0 ${locked || !shareUrl ? "opacity-30 blur-[2px] select-none pointer-events-none" : ""}`}>
                {shareUrl ? (
                  <QRCodeSVG value={shareUrl} size={132} />
                ) : (
                  <div className="w-[132px] h-[132px] grid place-items-center text-center text-[10px] text-[var(--text-muted)] px-2">
                    Servidor local desligado
                  </div>
                )}
              </div>
              <div className="min-w-0 flex-1 space-y-2">
                {shareUrl ? (
                  <>
                    <div className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)]">Link do árbitro (rede local)</div>
                    <div className="text-[11px] font-mono font-bold break-all">{shareUrl}</div>
                    <button
                      type="button"
                      onClick={copyPin}
                      disabled={locked}
                      className="btn btn-go h-8 text-xs"
                    >
                      {copied ? <Check size={13} /> : <Copy size={13} />}
                      {copied ? "Copiado" : "Copiar link"}
                    </button>
                  </>
                ) : (
                  <>
                    <p className="text-[11px] text-[var(--text-secondary)] leading-snug">
                      O servidor da rede local está desligado. Liga-o aqui ou na página{" "}
                      <Link
                        to="/session"
                        onClick={onClose}
                        className="font-semibold underline hover:opacity-80"
                      >
                        REMOTO
                      </Link>{" "}
                      para o telemóvel conseguir abrir o link.
                    </p>
                    <button
                      type="button"
                      onClick={() => void startLocalServer()}
                      disabled={startingServer}
                      className="btn btn-go h-8 text-xs"
                    >
                      {startingServer ? <Loader2 size={13} className="animate-spin" /> : <Radio size={13} />}
                      Ligar servidor (porta 8080)
                    </button>
                  </>
                )}
              </div>
            </div>

            <div className="flex items-center gap-2 mb-4">
              <Clock size={14} className="text-[var(--text-muted)]" />
              <span className="text-xs text-[var(--text-secondary)]">Válido por:</span>
              <select
                value={duration}
                disabled={locked}
                onChange={(e) => {
                  const next = Number(e.target.value);
                  setDuration(next);
                  void generatePin(next);
                }}
                className="field h-8 text-xs flex-1"
              >
                <option value={1800}>30 minutos</option>
                <option value={3600}>1 hora</option>
                <option value={7200}>2 horas</option>
                <option value={14400}>4 horas</option>
                <option value={86400}>24 horas</option>
              </select>
            </div>

            <div className="flex gap-2">
              <button
                type="button"
                onClick={() => void rotatePin()}
                disabled={busy}
                className="btn flex-1"
              >
                <KeyRound size={13} /> Gerar novo PIN
              </button>
            </div>

            <div className="mt-4 p-3 rounded-lg surface-subtle flex items-start gap-2">
              <Smartphone size={14} className="shrink-0 mt-0.5" style={{ color: "var(--azure)" }} />
              <p className="text-[11px] text-[var(--text-secondary)] leading-snug">
                O árbitro abre <span className="font-mono text-[10px] break-all">{shareUrl || refereePath}</span> no telemóvel ligado à rede local. O PIN é válido para <span className="font-semibold">uma pessoa de cada vez</span>: o primeiro telemóvel que o introduzir fica com a mesa até terminar ou até a organização libertar.
              </p>
            </div>
          </>
        ) : null}
      </div>
    </div>
  );
}