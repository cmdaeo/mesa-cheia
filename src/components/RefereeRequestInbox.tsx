import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useLocation } from "react-router-dom";
import { Bell, Check, ChevronDown, ChevronUp, EyeOff, Loader2, Play, ShieldAlert, Trophy, X } from "lucide-react";
import { api, isDesktop } from "../lib/api";
import { getAdminClientId, getStoredSessionToken, useAuth } from "../lib/auth";
import type { RefereeRequestView } from "../lib/types";
import { SyncSocket, wsUrlBrowser } from "../lib/ws";
import { toast } from "../lib/toast";

export default function RefereeRequestInbox() {
  const { isAdmin } = useAuth();
  const { pathname } = useLocation();
  const clientId = useMemo(() => getAdminClientId(), []);
  const canOperate =
    (isDesktop || isAdmin) &&
    !pathname.startsWith("/referee") &&
    !pathname.startsWith("/tv") &&
    !pathname.includes("/bigscreen");

  const [requests, setRequests] = useState<RefereeRequestView[]>([]);
  const [minimized, setMinimized] = useState(false);
  const [busyId, setBusyId] = useState<number | null>(null);
  const [confirmState, setConfirmState] = useState<{
    req: RefereeRequestView;
    action: "confirm" | "deny";
  } | null>(null);
  const [denyNote, setDenyNote] = useState("");
  const prevCountRef = useRef(0);

  const fetchRequests = useCallback(async () => {
    if (!canOperate) return;
    try {
      const list = await api.listRefereeRequests(clientId);
      setRequests(list);
      if (list.length > prevCountRef.current) {
        setMinimized(false);
      }
      prevCountRef.current = list.length;
    } catch {
      // Ignore transient polling failures
    }
  }, [canOperate, clientId]);

  useEffect(() => {
    if (!canOperate) {
      setRequests([]);
      prevCountRef.current = 0;
      return;
    }

    let disposed = false;
    const heartbeatAndFetch = async () => {
      if (disposed) return;
      try {
        await api.heartbeatAdminPresence(clientId);
      } catch {
        // Ignore transient heartbeat errors
      }
      if (!disposed) await fetchRequests();
    };

    void heartbeatAndFetch();
    const hbTimer = window.setInterval(heartbeatAndFetch, 15_000);

    let pollTimer: number | null = null;
    let sock: SyncSocket | null = null;

    if (isDesktop) {
      pollTimer = window.setInterval(() => {
        if (!disposed) void fetchRequests();
      }, 3000);
    } else {
      sock = new SyncSocket(
        wsUrlBrowser(),
        (msg) => {
          const ev = msg as { type?: string };
          if (ev?.type === "refresh") {
            void fetchRequests();
          }
        },
        undefined,
        () => ({
          type: "admin_hello",
          client_id: clientId,
          token: getStoredSessionToken(),
        })
      );
      sock.connect();
    }

    const handleLeave = () => {
      if (isDesktop) {
        void api.leaveAdminPresence(clientId);
      } else {
        const token = getStoredSessionToken();
        const headers: Record<string, string> = {};
        if (token) headers["X-Session"] = token;
        void fetch(`/api/admin/presence?client_id=${encodeURIComponent(clientId)}`, {
          method: "DELETE",
          keepalive: true,
          credentials: "same-origin",
          headers,
        }).catch(() => {});
      }
    };

    window.addEventListener("pagehide", handleLeave);
    window.addEventListener("beforeunload", handleLeave);

    return () => {
      disposed = true;
      window.clearInterval(hbTimer);
      if (pollTimer !== null) clearInterval(pollTimer);
      sock?.close();
      window.removeEventListener("pagehide", handleLeave);
      window.removeEventListener("beforeunload", handleLeave);
      void api.leaveAdminPresence(clientId).catch(() => {});
    };
  }, [canOperate, clientId, fetchRequests]);

  async function handleIgnore(req: RefereeRequestView) {
    if (busyId !== null || !req.can_ignore) return;
    setBusyId(req.id);
    try {
      await api.respondRefereeRequest(req.id, "ignore", clientId, null);
      toast.info("Pedido ocultado neste dispositivo");
      await fetchRequests();
    } catch (err) {
      toast.error(err instanceof Error ? err.message : String(err));
      await fetchRequests();
    } finally {
      setBusyId(null);
    }
  }

  async function executeDecision() {
    if (!confirmState || busyId !== null) return;
    const { req, action } = confirmState;
    setBusyId(req.id);
    try {
      await api.respondRefereeRequest(
        req.id,
        action,
        clientId,
        action === "deny" ? denyNote.trim() || null : null
      );
      toast.success(
        action === "confirm"
          ? req.request_type === "start"
            ? "Partida iniciada conforme pedido do árbitro"
            : "Resultado do árbitro confirmado"
          : "Pedido do árbitro recusado"
      );
      setConfirmState(null);
      setDenyNote("");
      await fetchRequests();
    } catch (err) {
      toast.error(err instanceof Error ? err.message : String(err));
      setConfirmState(null);
      await fetchRequests();
    } finally {
      setBusyId(null);
    }
  }

  if (!canOperate || requests.length === 0) return null;

  return (
    <>
      <div className="fixed bottom-4 right-4 z-[95] w-[calc(100vw-2rem)] max-w-sm">
        <div
          className="surface-overlay rounded-xl overflow-hidden shadow-2xl border animate-rise"
          style={{ borderColor: "color-mix(in oklab, var(--brass) 55%, var(--border-strong))" }}
        >
          <button
            type="button"
            onClick={() => setMinimized((v) => !v)}
            className="w-full px-3.5 py-2.5 flex items-center justify-between gap-2 text-left border-b border-[var(--border-subtle)]"
            style={{ background: "color-mix(in oklab, var(--brass) 14%, var(--bg-subtle))" }}
          >
            <span className="flex items-center gap-2 text-xs font-bold min-w-0">
              <Bell size={14} className="shrink-0 animate-pulse" style={{ color: "var(--brass)" }} />
              <span className="truncate">Pedidos de Árbitro</span>
              <span
                className="px-1.5 py-0.5 rounded font-mono text-[10px] font-black"
                style={{ background: "var(--brass)", color: "#111" }}
              >
                {requests.length}
              </span>
            </span>
            {minimized ? <ChevronUp size={14} /> : <ChevronDown size={14} />}
          </button>

          {!minimized && (
            <div className="max-h-[62vh] overflow-y-auto divide-y divide-[var(--border-subtle)]">
              {requests.map((req) => {
                const isStart = req.request_type === "start";
                const isBusy = busyId === req.id;
                return (
                  <div key={req.id} className="p-3.5 space-y-2.5">
                    <div className="flex items-center justify-between gap-2 text-[10px] font-mono">
                      <span
                        className="chip font-bold"
                        style={{ color: isStart ? "var(--azure)" : "var(--felt)" }}
                      >
                        {isStart ? <Play size={10} /> : <Trophy size={10} />}
                        {isStart ? "Pedir Início" : "Enviar Resultado"}
                      </span>
                      <span className="text-[var(--text-muted)] truncate">
                        {req.table_name} · R{req.round}
                      </span>
                    </div>

                    <div className="text-xs">
                      <div className="font-bold truncate">
                        {req.team_a_name} <span className="font-normal text-[var(--text-muted)]">vs</span>{" "}
                        {req.team_b_name}
                      </div>
                      <div className="text-[10px] text-[var(--text-muted)] truncate">
                        {req.tournament_name} · {req.active_admin_count} admin(s) ativo(s)
                      </div>
                    </div>

                    {!isStart && req.score_a !== null && req.score_b !== null && (
                      <div className="rounded-lg surface-subtle px-3 py-2 flex items-center justify-between gap-2">
                        <span className="font-mono text-lg font-black tabular-nums">
                          {req.score_a} : {req.score_b}
                        </span>
                        {req.sets.length > 0 && (
                          <span className="text-[10px] font-mono text-[var(--text-muted)] tabular-nums">
                            ({req.sets.map((s) => `${s.a}-${s.b}`).join(", ")})
                          </span>
                        )}
                      </div>
                    )}

                    <div className="flex items-center gap-1.5">
                      <button
                        type="button"
                        disabled={isBusy}
                        onClick={() => {
                          setDenyNote("");
                          setConfirmState({ req, action: "confirm" });
                        }}
                        className="btn btn-go flex-1 h-8 text-xs"
                      >
                        {isBusy ? <Loader2 size={12} className="animate-spin" /> : <Check size={12} />}
                        Confirmar
                      </button>
                      <button
                        type="button"
                        disabled={isBusy}
                        onClick={() => {
                          setDenyNote("");
                          setConfirmState({ req, action: "deny" });
                        }}
                        className="btn btn-danger flex-1 h-8 text-xs"
                      >
                        <X size={12} /> Recusar
                      </button>
                      <button
                        type="button"
                        disabled={isBusy || !req.can_ignore}
                        onClick={() => handleIgnore(req)}
                        className="btn h-8 px-2.5 text-xs disabled:opacity-35"
                        title={
                          req.can_ignore
                            ? "Ignorar neste dispositivo (outro admin continua a ver)"
                            : "Último administrador ativo - tens de Confirmar ou Recusar"
                        }
                      >
                        <EyeOff size={12} />
                      </button>
                    </div>

                    {!req.can_ignore && (
                      <div className="text-[10px] text-[var(--brass)] leading-snug">
                        Último administrador ativo - decisão obrigatória (Confirmar ou Recusar).
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </div>

      {confirmState && (
        <div
          role="dialog"
          aria-modal="true"
          className="fixed inset-0 z-[130] grid place-items-center p-4"
          style={{ background: "var(--scrim)" }}
          onClick={() => busyId === null && setConfirmState(null)}
        >
          <div
            className="surface-overlay rounded-xl p-5 max-w-md w-full animate-rise"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-start justify-between gap-3 mb-3">
              <div className="flex items-center gap-2 min-w-0">
                <ShieldAlert
                  size={18}
                  style={{ color: confirmState.action === "confirm" ? "var(--felt)" : "var(--clay)" }}
                />
                <h2 className="text-base font-bold truncate">
                  {confirmState.action === "confirm"
                    ? confirmState.req.request_type === "start"
                      ? "Confirmar início da partida?"
                      : "Confirmar resultado submetido?"
                    : "Recusar pedido do árbitro?"}
                </h2>
              </div>
              <button
                type="button"
                disabled={busyId !== null}
                onClick={() => setConfirmState(null)}
                className="w-7 h-7 rounded grid place-items-center hover:bg-[var(--bg-hover)]"
              >
                <X size={15} />
              </button>
            </div>

            <div className="rounded-lg surface-subtle p-3 mb-4 text-xs space-y-1">
              <div className="font-bold">
                {confirmState.req.team_a_name} vs {confirmState.req.team_b_name}
              </div>
              <div className="text-[11px] text-[var(--text-secondary)]">
                {confirmState.req.table_name} · Ronda {confirmState.req.round}
              </div>
              {confirmState.req.request_type === "result" &&
                confirmState.req.score_a !== null &&
                confirmState.req.score_b !== null && (
                  <div className="font-mono text-base font-black pt-1">
                    Marcador: {confirmState.req.score_a} : {confirmState.req.score_b}
                    {confirmState.req.sets.length > 0 && (
                      <span className="text-xs font-normal text-[var(--text-muted)] ml-2">
                        ({confirmState.req.sets.map((s) => `${s.a}-${s.b}`).join(", ")})
                      </span>
                    )}
                  </div>
                )}
            </div>

            {confirmState.action === "deny" && (
              <div className="mb-4">
                <label className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)] block mb-1">
                  Motivo para o árbitro (opcional)
                </label>
                <input
                  type="text"
                  value={denyNote}
                  onChange={(e) => setDenyNote(e.target.value)}
                  placeholder="Ex: Confirmem os pontos do último set"
                  className="field h-9 text-xs"
                  disabled={busyId !== null}
                />
              </div>
            )}

            <div className="flex justify-end gap-2">
              <button
                type="button"
                disabled={busyId !== null}
                onClick={() => setConfirmState(null)}
                className="btn"
              >
                Cancelar
              </button>
              <button
                type="button"
                disabled={busyId !== null}
                onClick={executeDecision}
                className={confirmState.action === "confirm" ? "btn btn-go" : "btn btn-danger"}
              >
                {busyId !== null ? (
                  <Loader2 size={13} className="animate-spin" />
                ) : confirmState.action === "confirm" ? (
                  <Check size={13} />
                ) : (
                  <X size={13} />
                )}
                {confirmState.action === "confirm" ? "Confirmar" : "Recusar pedido"}
              </button>
            </div>
          </div>
        </div>
      )}
    </>
  );
}
