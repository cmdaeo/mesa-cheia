import { useEffect, useState } from "react";
import { X, AlertTriangle, Loader2, Users, User } from "lucide-react";
import { api } from "../lib/api";
import type { Player, TeamView } from "../lib/types";
import { toast } from "../lib/toast";
import { teamLabel } from "../lib/domain";

interface Props {
  tournamentId?: number;
  teams: TeamView[];
  players: Player[];
  onClose: () => void;
  onApplied: () => void;
}

const PRESET_POINTS = [-3, -2, -1, 1, 2] as const;

export default function PenaltyModal({ tournamentId, teams, players, onClose, onApplied }: Props) {
  const [entity, setEntity] = useState<"team" | "player">("team");
  const [entityId, setEntityId] = useState<number>(0);
  const [points, setPoints] = useState<number>(-1);
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") onClose();
    }
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [onClose]);

  const list = entity === "team" ? teams : players;
  const canSubmit = !busy && entityId > 0 && points !== 0 && reason.trim().length > 0;

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    if (!canSubmit) {
      toast.error("Preenche a entidade, um valor diferente de zero e o motivo");
      return;
    }
    const resolvedTournamentId =
      tournamentId ??
      (entity === "team"
        ? teams.find((t) => t.id === entityId)?.tournament_id
        : players.find((p) => p.id === entityId)?.tournament_id) ??
      teams[0]?.tournament_id ??
      players[0]?.tournament_id ??
      0;

    setBusy(true);
    try {
      await api.applyPenalty({
        tournament_id: resolvedTournamentId,
        target_type: entity,
        target_id: entityId,
        points,
        reason: reason.trim(),
      });
      toast.success(`${points > 0 ? "Adicionados" : "Deduzidos"} ${Math.abs(points)} ponto(s)`);
      onApplied();
      onClose();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="penalty-modal-title"
      className="fixed inset-0 z-[110] grid place-items-center p-4"
      style={{ background: "var(--scrim)" }}
      onClick={onClose}
    >
      <div className="surface-overlay rounded-xl p-5 max-w-md w-full animate-rise" onClick={(e) => e.stopPropagation()}>
        <div className="flex items-center justify-between mb-4">
          <div className="flex items-center gap-2">
            <AlertTriangle size={18} style={{ color: "var(--clay)" }} />
            <h2 id="penalty-modal-title" className="text-base font-bold">Aplicar Penalização</h2>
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

        <form onSubmit={submit} className="space-y-4">
          <div>
            <label className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)] block mb-1.5">
              Tipo de entidade
            </label>
            <div className="seg">
              <button
                type="button"
                className="seg-item"
                data-on={entity === "team"}
                onClick={() => {
                  setEntity("team");
                  setEntityId(0);
                }}
              >
                <Users size={13} /> Equipa
              </button>
              <button
                type="button"
                className="seg-item"
                data-on={entity === "player"}
                onClick={() => {
                  setEntity("player");
                  setEntityId(0);
                }}
              >
                <User size={13} /> Jogador
              </button>
            </div>
          </div>

          <div>
            <label className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)] block mb-1.5">
              {entity === "team" ? "Equipa" : "Jogador"}
            </label>
            <select value={entityId} onChange={(e) => setEntityId(Number(e.target.value))} className="field">
              <option value={0}>Seleciona…</option>
              {list.map((x) => {
                const label = entity === "team" ? teamLabel(x as TeamView) : (x as Player).name;
                return (
                  <option key={x.id} value={x.id}>
                    {label}
                  </option>
                );
              })}
            </select>
          </div>

          <div>
            <label className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)] block mb-1.5">
              Pontos ({points > 0 ? "adicionar" : points < 0 ? "deduzir" : "neutro"})
            </label>
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() => setPoints((p) => Math.max(-99, p - 1))}
                className="btn w-10"
                aria-label="Menos 1 ponto"
              >
                −
              </button>
              <input
                type="number"
                min={-99}
                max={99}
                value={points}
                onChange={(e) => {
                  const val = parseInt(e.target.value, 10);
                  setPoints(Number.isNaN(val) ? 0 : Math.max(-99, Math.min(99, val)));
                }}
                className="field flex-1 text-center font-mono font-black text-lg"
              />
              <button
                type="button"
                onClick={() => setPoints((p) => Math.min(99, p + 1))}
                className="btn w-10"
                aria-label="Mais 1 ponto"
              >
                +
              </button>
            </div>
            <div className="flex gap-1.5 mt-2">
              {PRESET_POINTS.map((preset) => (
                <button
                  key={preset}
                  type="button"
                  onClick={() => setPoints(preset)}
                  className="h-6 px-2 rounded font-mono text-[10px] font-bold border transition"
                  style={{
                    background: points === preset ? "var(--text-primary)" : "var(--bg-subtle)",
                    color: points === preset ? "var(--bg-surface)" : "var(--text-secondary)",
                    borderColor: "var(--border-subtle)",
                  }}
                >
                  {preset > 0 ? `+${preset}` : preset}
                </button>
              ))}
            </div>
            <p className="text-[11px] text-[var(--text-muted)] mt-1.5">
              {points < 0
                ? "Deduz pontos da classificação (ex: má conduta)."
                : points > 0
                ? "Adiciona pontos bónus (ex: fair play)."
                : "Escolhe um valor positivo ou negativo."}
            </p>
          </div>

          <div>
            <label className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)] block mb-1.5">
              Motivo (obrigatório, fica no audit log)
            </label>
            <textarea
              value={reason}
              onChange={(e) => setReason(e.target.value)}
              rows={2}
              placeholder="Ex: Cartão vermelho por protesto, atraso injustificado…"
              className="field"
            />
          </div>

          <div className="flex justify-end gap-2 pt-2">
            <button type="button" onClick={onClose} className="btn">
              Cancelar
            </button>
            <button type="submit" disabled={!canSubmit} className="btn btn-danger">
              {busy ? <Loader2 size={13} className="animate-spin" /> : <AlertTriangle size={13} />}
              Aplicar Penalização
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
