import { useCallback, useEffect, useRef, useState } from "react";
import { useSearchParams } from "react-router-dom";
import {
  KeyRound, CheckCircle2, Loader2, RefreshCw, AlertCircle, Table2, Trophy, ArrowLeft,
  Clock, Send, XCircle, Pencil, Lock,
} from "lucide-react";
import { api, isDesktop } from "../lib/api";
import type { RefereeContext, RefereeRequestStatusResponse } from "../lib/types";
import { getRefereeClientId } from "../lib/auth";
import {
  classifyRefereeError,
  refereeErrorMessage,
  refereeErrorTitle,
  type RefereeErrorKind,
} from "../lib/referee";
import { rulerLabel } from "../lib/scoring";
import { STATUS_LABEL } from "../lib/domain";
import { SyncSocket, wsUrlBrowser } from "../lib/ws";
import AppShell from "../components/AppShell";
import ScoreEditor from "../components/ScoreEditor";
import { toast } from "../lib/toast";

export default function Referee() {
  const [params] = useSearchParams();
  const initialPin = (params.get("pin") ?? "").replace(/\D/g, "").slice(0, 6);
  const tableParam = params.get("table");

  const [pin, setPin] = useState(initialPin);
  const [ctx, setCtx] = useState<RefereeContext | null>(null);
  const [statusData, setStatusData] = useState<RefereeRequestStatusResponse | null>(null);
  const [loadingCtx, setLoadingCtx] = useState(false);
  const [ctxError, setCtxError] = useState<{ kind: RefereeErrorKind; message: string } | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [editingCorrection, setEditingCorrection] = useState(false);
  const [approvedMatchId, setApprovedMatchId] = useState<number | null>(null);
  const submittedResultMatchRef = useRef<number | null>(null);

  const clientIdRef = useRef<string>(getRefereeClientId());
  const clientId = clientIdRef.current;
  const ctxRef = useRef<RefereeContext | null>(null);
  const errorRef = useRef<{ kind: RefereeErrorKind; message: string } | null>(null);

  const setErrorIfChanged = useCallback(
    (next: { kind: RefereeErrorKind; message: string } | null) => {
      setCtxError((prev) => {
        if (prev === null && next === null) return prev;
        if (prev && next && prev.kind === next.kind && prev.message === next.message) return prev;
        return next;
      });
    },
    []
  );

  const sanitizedPin = pin.replace(/\D/g, "").slice(0, 6);

  const loadContext = useCallback(
    async (targetPin: string, opts?: { silent?: boolean }) => {
      const clean = targetPin.replace(/\D/g, "").slice(0, 6);
      if (clean.length !== 6) return;
      if (!opts?.silent) {
        setLoadingCtx(true);
        setErrorIfChanged(null);
        setApprovedMatchId(null);
        setEditingCorrection(false);
      }

      try {
        // 1) Reclama a mesa para este dispositivo (árbitro único + heartbeat).
        try {
          await api.claimReferee(clean, clientId);
        } catch (err) {
          const kind = classifyRefereeError(err);
          const message = refereeErrorMessage(err);
          if (kind === "already_ref" || kind === "released" || kind === "invalid_pin" || kind === "no_match") {
            setCtx(null);
            setApprovedMatchId(null);
            setErrorIfChanged({ kind, message });
            return;
          }
          // Falha de rede: em modo silencioso mantém o ecrã atual.
          if (opts?.silent) return;
          setCtx(null);
          setErrorIfChanged({ kind, message });
          return;
        }

        const [statusRes, ctxRes] = await Promise.allSettled([
          api.getRefereeRequestStatus(clean),
          api.getRefereeContext(clean),
        ]);

        const st = statusRes.status === "fulfilled" ? statusRes.value : null;
        if (st) setStatusData(st);

        if (ctxRes.status === "fulfilled") {
          setCtx(ctxRes.value);
          setErrorIfChanged(null);
          if (
            st?.request?.request_type === "result" &&
            st.request.status === "approved" &&
            submittedResultMatchRef.current === st.request.match_id &&
            st.request.match_id !== ctxRes.value.match_id
          ) {
            setApprovedMatchId(st.request.match_id);
          }
        } else {
          const reason = ctxRes.reason;
          const kind = classifyRefereeError(reason);
          // Falha transitória (rede/servidor) durante refresh silencioso: preserva o ecrã atual.
          // Se o jogo terminou mesmo (sem jogo ativo), atualiza o estado.
          if (opts?.silent && ctxRef.current && kind !== "no_match") return;
          setCtx(null);
          if (
            st &&
            st.pin_valid &&
            st.request?.request_type === "result" &&
            st.request.status === "approved"
          ) {
            setApprovedMatchId(st.request.match_id);
            setErrorIfChanged(null);
          } else {
            setErrorIfChanged({ kind, message: refereeErrorMessage(reason) });
          }
        }
      } finally {
        if (!opts?.silent) setLoadingCtx(false);
      }
    },
    [clientId, setErrorIfChanged]
  );

  useEffect(() => {
    ctxRef.current = ctx;
  }, [ctx]);

  useEffect(() => {
    errorRef.current = ctxError;
  }, [ctxError]);

  useEffect(() => {
    if (sanitizedPin.length === 6) {
      void loadContext(sanitizedPin);
    } else {
      setCtx(null);
      setStatusData(null);
      setCtxError(null);
      setApprovedMatchId(null);
      setEditingCorrection(false);
      submittedResultMatchRef.current = null;
    }
  }, [sanitizedPin, loadContext]);

  const statusSnapshotRef = useRef<string>("");
  useEffect(() => {
    const req = statusData?.request;
    statusSnapshotRef.current = `${statusData?.match_id ?? ""}:${statusData?.match_status ?? ""}:${req?.id ?? ""}:${req?.status ?? ""}`;
  }, [statusData]);

  useEffect(() => {
    if (sanitizedPin.length !== 6) return;
    let disposed = false;

    const syncStatus = async (forceReload = false) => {
      if (disposed) return;
      try {
        // Heartbeat do bloqueio de árbitro: mantém a mesa reservada para este telemóvel.
        try {
          await api.claimReferee(sanitizedPin, clientId);
        } catch (err) {
          const kind = classifyRefereeError(err);
          const message = refereeErrorMessage(err);
          if (kind === "already_ref" || kind === "released" || kind === "invalid_pin" || kind === "no_match") {
            if (disposed) return;
            setCtx(null);
            setApprovedMatchId(null);
            setErrorIfChanged({ kind, message });
          }
          return;
        }
        // Estava bloqueado/sem jogo e a mesa ficou disponível: recarrega tudo.
        if (errorRef.current) {
          await loadContext(sanitizedPin, { silent: true });
          return;
        }

        const st = await api.getRefereeRequestStatus(sanitizedPin);
        if (disposed) return;
        setStatusData(st);
        const snap = `${st.match_id ?? ""}:${st.match_status ?? ""}:${st.request?.id ?? ""}:${st.request?.status ?? ""}`;
        if (forceReload || snap !== statusSnapshotRef.current) {
          if (
            st.request?.request_type === "result" &&
            st.request.status === "approved" &&
            (submittedResultMatchRef.current === st.request.match_id || st.match_id === st.request.match_id || st.match_status === null)
          ) {
            setApprovedMatchId(st.request.match_id);
            submittedResultMatchRef.current = null;
          }
          if (st.request?.status === "rejected") {
            setEditingCorrection(false);
          }
          await loadContext(sanitizedPin, { silent: true });
        }
      } catch {
        // Ignore transient network errors
      }
    };

    const pollTimer = window.setInterval(() => {
      void syncStatus(false);
    }, 2500);

    let sock: SyncSocket | null = null;
    if (!isDesktop) {
      sock = new SyncSocket(wsUrlBrowser(), (msg) => {
        const ev = msg as { type?: string };
        if (ev?.type === "refresh") {
          void syncStatus(true);
        }
      });
      sock.connect();
    }

    return () => {
      disposed = true;
      window.clearInterval(pollTimer);
      sock?.close();
    };
  }, [sanitizedPin, loadContext, clientId, setErrorIfChanged]);

  // Liberta a mesa quando o árbitro sai ou fecha o separador.
  useEffect(() => {
    if (sanitizedPin.length !== 6) return;
    const release = () => {
      void api.releaseReferee(sanitizedPin, clientId).catch(() => {});
    };
    window.addEventListener("pagehide", release);
    return () => {
      window.removeEventListener("pagehide", release);
      release();
    };
  }, [sanitizedPin, clientId]);

  async function handleRequestStart() {
    if (!ctx || sanitizedPin.length !== 6 || submitting) return;
    setSubmitting(true);
    try {
      const req = await api.requestRefereeStart(sanitizedPin, clientId);
      setStatusData((prev) =>
        prev
          ? { ...prev, request: req }
          : {
              pin_valid: true,
              table_id: ctx.table_id,
              table_name: ctx.table_name,
              match_id: ctx.match_id,
              match_status: ctx.status,
              request: req,
            }
      );
      toast.success("Pedido de início enviado à organização!");
      await loadContext(sanitizedPin, { silent: true });
    } catch (err) {
      toast.error(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  }

  async function handleScoreSubmit(
    a: number,
    b: number,
    _resultType: string,
    sets?: [number, number][]
  ) {
    if (!ctx || sanitizedPin.length !== 6 || submitting) return;
    setSubmitting(true);
    try {
      const cleanSets = sets?.map(([sa, sb]) => ({ a: sa, b: sb })) ?? null;
      submittedResultMatchRef.current = ctx.match_id;
      const req = await api.requestRefereeResult({
        pin: sanitizedPin,
        score_a: a,
        score_b: b,
        sets: cleanSets,
        client_id: clientId,
      });
      setEditingCorrection(false);
      setStatusData((prev) =>
        prev
          ? { ...prev, request: req }
          : {
              pin_valid: true,
              table_id: ctx.table_id,
              table_name: ctx.table_name,
              match_id: ctx.match_id,
              match_status: ctx.status,
              request: req,
            }
      );
      toast.success("Resultado enviado para confirmação da organização!");
      await loadContext(sanitizedPin, { silent: true });
    } catch (err) {
      submittedResultMatchRef.current = null;
      toast.error(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  }

  function clearPin() {
    if (sanitizedPin.length === 6) {
      void api.releaseReferee(sanitizedPin, clientId).catch(() => {});
    }
    setPin("");
    setCtx(null);
    setStatusData(null);
    setCtxError(null);
    setApprovedMatchId(null);
    setEditingCorrection(false);
    submittedResultMatchRef.current = null;
  }

  const activeReq =
    ctx && statusData?.request && statusData.request.match_id === ctx.match_id
      ? statusData.request
      : ctx?.pending_request ?? ctx?.last_request ?? null;

  const isStartPending = ctx?.status === "pending" && activeReq?.request_type === "start" && activeReq.status === "pending";
  const isStartRejected = ctx?.status === "pending" && activeReq?.request_type === "start" && activeReq.status === "rejected";
  const isResultPending =
    ctx?.status === "playing" && activeReq?.request_type === "result" && activeReq.status === "pending";
  const isResultRejected =
    ctx?.status === "playing" && activeReq?.request_type === "result" && activeReq.status === "rejected";

  const showApprovedScreen = approvedMatchId !== null;

  const subtitle = ctx
    ? `${ctx.tournament_name} · ${ctx.table_name}`
    : statusData?.pin_valid
    ? statusData.table_name
    : tableParam
    ? `Mesa #${tableParam} · Arbitragem por PIN`
    : "Arbitragem por PIN de mesa";

  return (
    <AppShell
      title="Portal do Árbitro"
      subtitle={subtitle}
      showBack
      backTo="/"
    >
      <div className="max-w-lg mx-auto space-y-4">
        {showApprovedScreen ? (
          <div className="surface-card rounded-2xl p-8 text-center animate-rise">
            <CheckCircle2 size={46} className="mx-auto mb-3" style={{ color: "var(--felt)" }} />
            <h1 className="text-xl font-black tracking-tight mb-1">Resultado confirmado!</h1>
            <p className="text-xs text-[var(--text-secondary)] mb-6 leading-relaxed">
              A organização aprovou o resultado e a classificação foi atualizada.
            </p>
            <div className="flex flex-col sm:flex-row gap-2">
              <button
                type="button"
                onClick={() => {
                  setApprovedMatchId(null);
                  void loadContext(sanitizedPin);
                }}
                className="btn btn-go flex-1 h-11"
              >
                <RefreshCw size={14} /> Próximo jogo desta mesa
              </button>
              <button
                type="button"
                onClick={clearPin}
                className="btn flex-1 h-11"
              >
                <ArrowLeft size={14} /> Introduzir outro PIN
              </button>
            </div>
          </div>
        ) : (
          <div className="surface-card rounded-2xl p-5 sm:p-6 space-y-5 animate-rise">
            <div className="flex items-center justify-between gap-3 pb-3 border-b border-[var(--border-subtle)]">
              <div className="flex items-center gap-3 min-w-0">
                <div
                  className="w-10 h-10 rounded-xl grid place-items-center shrink-0"
                  style={{ background: "color-mix(in oklab, var(--wine) 15%, transparent)", color: "var(--wine)" }}
                >
                  <KeyRound size={20} />
                </div>
                <div className="min-w-0">
                  <h1 className="text-base font-black tracking-tight truncate">
                    {ctx ? ctx.table_name : "Portal da Mesa"}
                  </h1>
                  <p className="text-[11px] text-[var(--text-secondary)] truncate">
                    {ctx ? `${ctx.tournament_name} · Ronda ${ctx.round}` : "Introduz o PIN de 6 dígitos da tua mesa"}
                  </p>
                </div>
              </div>
              {(ctx || sanitizedPin.length === 6) && (
                <button
                  type="button"
                  onClick={() => void loadContext(sanitizedPin)}
                  disabled={loadingCtx || submitting}
                  className="btn h-8 px-2.5 shrink-0"
                  title="Atualizar dados da mesa"
                >
                  <RefreshCw size={13} className={loadingCtx ? "animate-spin" : ""} />
                </button>
              )}
            </div>

            <div>
              <div className="flex items-center justify-between gap-2 mb-1.5">
                <label className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)]">
                  PIN de Árbitro (6 dígitos)
                </label>
                {sanitizedPin.length > 0 && (
                  <button
                    type="button"
                    onClick={clearPin}
                    className="text-[11px] font-semibold text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                  >
                    Limpar PIN
                  </button>
                )}
              </div>
              <input
                type="text"
                inputMode="numeric"
                pattern="[0-9]*"
                maxLength={6}
                value={sanitizedPin}
                onChange={(e) => setPin(e.target.value)}
                placeholder="000000"
                className="field h-12 text-center font-mono text-2xl font-black tracking-[0.28em]"
                autoFocus={!initialPin}
              />
            </div>

            {loadingCtx && (
              <div className="py-10 text-center text-xs font-mono text-[var(--text-muted)] flex items-center justify-center gap-2">
                <Loader2 size={15} className="animate-spin" /> A carregar partida e regras da mesa…
              </div>
            )}

            {!loadingCtx && ctxError && (
              <div
                className="rounded-xl p-4 flex items-start gap-3 text-xs"
                style={{
                  background:
                    ctxError.kind === "already_ref" || ctxError.kind === "released"
                      ? "color-mix(in oklab, var(--brass) 12%, transparent)"
                      : "color-mix(in oklab, var(--clay) 11%, transparent)",
                  border:
                    ctxError.kind === "already_ref" || ctxError.kind === "released"
                      ? "1px solid color-mix(in oklab, var(--brass) 34%, transparent)"
                      : "1px solid color-mix(in oklab, var(--clay) 30%, transparent)",
                }}
              >
                {ctxError.kind === "already_ref" || ctxError.kind === "released" ? (
                  <Lock size={16} className="shrink-0 mt-0.5" style={{ color: "var(--brass)" }} />
                ) : (
                  <AlertCircle size={16} className="shrink-0 mt-0.5" style={{ color: "var(--clay)" }} />
                )}
                <div className="flex-1 min-w-0">
                  <div className="font-bold text-[var(--text-primary)] mb-0.5">
                    {refereeErrorTitle(ctxError.kind)}
                  </div>
                  {ctxError.message !== refereeErrorTitle(ctxError.kind) && (
                    <p className="text-[var(--text-secondary)] leading-snug">{ctxError.message}</p>
                  )}
                  {ctxError.kind === "no_match" && (
                    <p className="text-[var(--text-muted)] leading-snug mt-1.5">
                      Assim que a organização atribuir um jogo a esta mesa, o ecrã atualiza automaticamente.
                    </p>
                  )}
                  {(ctxError.kind === "already_ref" || ctxError.kind === "released") && (
                    <p className="text-[var(--text-muted)] leading-snug mt-1.5 flex items-center gap-1.5">
                      <Loader2 size={12} className="animate-spin" /> A verificar novamente a cada 2,5s…
                    </p>
                  )}
                  {sanitizedPin.length === 6 && (
                    <button
                      type="button"
                      onClick={() => void loadContext(sanitizedPin)}
                      className="btn h-8 px-3 mt-3 text-xs"
                    >
                      <RefreshCw size={12} /> Tentar novamente
                    </button>
                  )}
                </div>
              </div>
            )}

            {!loadingCtx && ctx && (
              <div className="space-y-4 pt-1">
                <div className="rounded-xl surface-subtle px-3.5 py-2.5 flex items-center justify-between gap-2 flex-wrap text-[11px]">
                  <div className="flex items-center gap-2 font-mono font-bold text-[var(--text-secondary)]">
                    <Table2 size={13} style={{ color: "var(--wine)" }} />
                    <span>{ctx.table_name}</span>
                    <span className="opacity-40">·</span>
                    <span>Ronda {ctx.round}</span>
                  </div>
                  <div className="flex items-center gap-1.5">
                    <span className="chip" style={{ color: ctx.status === "playing" ? "var(--felt)" : "var(--brass)" }}>
                      {STATUS_LABEL[ctx.status] ?? ctx.status}
                    </span>
                    <span className="chip" style={{ color: "var(--azure)" }}>
                      <Trophy size={10} /> {rulerLabel(ctx.scoring)}
                    </span>
                  </div>
                </div>

                {ctx.status === "pending" && (
                  <div className="rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-subtle)] p-4 space-y-4">
                    <div className="text-center space-y-1">
                      <div className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)]">
                        Partida por iniciar
                      </div>
                      <div className="text-base font-black tracking-tight">
                        {ctx.team_a_name} <span className="text-[var(--text-muted)] font-normal">vs</span> {ctx.team_b_name}
                      </div>
                    </div>

                    {isStartRejected && (
                      <div
                        className="rounded-lg p-3 flex items-start gap-2.5 text-xs"
                        style={{
                          background: "color-mix(in oklab, var(--clay) 12%, transparent)",
                          border: "1px solid color-mix(in oklab, var(--clay) 32%, transparent)",
                        }}
                      >
                        <XCircle size={15} className="shrink-0 mt-0.5" style={{ color: "var(--clay)" }} />
                        <div className="min-w-0">
                          <div className="font-bold text-[var(--text-primary)]">Pedido de início recusado</div>
                          <p className="text-[var(--text-secondary)] mt-0.5">
                            {activeReq?.resolution_note || "A organização não autorizou o início agora."}
                          </p>
                        </div>
                      </div>
                    )}

                    {isStartPending ? (
                      <div
                        className="rounded-lg p-4 text-center space-y-1.5"
                        style={{
                          background: "color-mix(in oklab, var(--brass) 12%, transparent)",
                          border: "1px solid color-mix(in oklab, var(--brass) 32%, transparent)",
                        }}
                      >
                        <div className="flex items-center justify-center gap-2 text-xs font-bold" style={{ color: "var(--brass)" }}>
                          <Clock size={14} className="animate-pulse" /> Pedido de início enviado
                        </div>
                        <p className="text-[11px] text-[var(--text-secondary)]">
                          Aguarda confirmação da organização. Assim que aprovarem, o marcador desbloqueia automaticamente.
                        </p>
                      </div>
                    ) : (
                      <button
                        type="button"
                        disabled={submitting}
                        onClick={handleRequestStart}
                        className="btn btn-go w-full h-11"
                      >
                        {submitting ? <Loader2 size={14} className="animate-spin" /> : <Send size={14} />}
                        Pedir início da partida
                      </button>
                    )}
                  </div>
                )}

                {ctx.status === "playing" && isResultPending && !editingCorrection && activeReq && (
                  <div
                    className="rounded-xl p-5 text-center space-y-3"
                    style={{
                      background: "color-mix(in oklab, var(--brass) 11%, transparent)",
                      border: "1px solid color-mix(in oklab, var(--brass) 34%, transparent)",
                    }}
                  >
                    <div className="flex items-center justify-center gap-2 text-xs font-bold" style={{ color: "var(--brass)" }}>
                      <Clock size={15} className="animate-pulse" /> Resultado enviado - aguarda confirmação da organização
                    </div>
                    <div className="text-sm font-bold">
                      {ctx.team_a_name}{" "}
                      <span className="font-mono text-lg font-black mx-2 tabular-nums">
                        {activeReq.score_a ?? 0} : {activeReq.score_b ?? 0}
                      </span>{" "}
                      {ctx.team_b_name}
                    </div>
                    {activeReq.sets.length > 0 && (
                      <div className="text-[11px] font-mono text-[var(--text-muted)]">
                        Sets: {activeReq.sets.map((s) => `${s.a}-${s.b}`).join(", ")}
                      </div>
                    )}
                    <button
                      type="button"
                      onClick={() => setEditingCorrection(true)}
                      className="btn h-9 text-xs"
                    >
                      <Pencil size={12} /> Corrigir e reenviar
                    </button>
                  </div>
                )}

                {ctx.status === "playing" && (!isResultPending || editingCorrection) && (
                  <div className="space-y-3">
                    {isResultRejected && (
                      <div
                        className="rounded-lg p-3 flex items-start gap-2.5 text-xs"
                        style={{
                          background: "color-mix(in oklab, var(--clay) 12%, transparent)",
                          border: "1px solid color-mix(in oklab, var(--clay) 32%, transparent)",
                        }}
                      >
                        <XCircle size={15} className="shrink-0 mt-0.5" style={{ color: "var(--clay)" }} />
                        <div className="min-w-0">
                          <div className="font-bold text-[var(--text-primary)]">Resultado recusado pela organização</div>
                          <p className="text-[var(--text-secondary)] mt-0.5">
                            {activeReq?.resolution_note || "Corrige os valores e envia novamente para aprovação."}
                          </p>
                        </div>
                      </div>
                    )}

                    <div className={submitting ? "opacity-60 pointer-events-none" : undefined}>
                      <ScoreEditor
                        matchKey={ctx.match_id}
                        teamAName={ctx.team_a_name}
                        teamBName={ctx.team_b_name}
                        sizeA={ctx.size_a}
                        sizeB={ctx.size_b}
                        scoring={ctx.scoring}
                        mode={ctx.mode}
                        isAdmin={false}
                        allowForfeit={false}
                        submitLabel="Enviar para aprovação"
                        onSubmit={handleScoreSubmit}
                      />
                    </div>
                  </div>
                )}
              </div>
            )}

            {!loadingCtx && !ctx && !ctxError && sanitizedPin.length < 6 && (
              <div className="rounded-xl surface-subtle p-4 text-center text-xs text-[var(--text-muted)]">
                Quando introduzires os 6 dígitos, o estado da mesa e as regras automáticas de pontuação aparecem aqui.
              </div>
            )}
          </div>
        )}
      </div>
    </AppShell>
  );
}
