import { useState } from "react";
import { X, AlertTriangle, Loader2, Users, User } from "lucide-react";
import { api } from "../lib/api";
import type { Player, TeamWithPlayers } from "../lib/types";
import { toast } from "../lib/toast";
import { teamLabel } from "../lib/domain";

interface Props {
  teams: TeamWithPlayers[];
  players: Player[];
  onClose: () => void;
  onApplied: () => void;
}

export default function PenaltyModal({ teams, players, onClose, onApplied }: Props) {
  const [entity, setEntity] = useState<"team" | "player">("team");
  const [entityId, setEntityId] = useState<number>(0);
  const [points, setPoints] = useState<number>(-1);
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);

  const list = entity === "team" ? teams : players;

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    if (!entityId || !reason.trim()) {
      toast.error("Preenche a entidade e o motivo");
      return;
    }
    setBusy(true);
    try {
      await api.applyPenalty({ entity, entity_id: entityId, points, reason: reason.trim() });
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
    <div className="fixed inset-0 z-[110] grid place-items-center p-4" style={{ background: "var(--scrim)" }} onClick={onClose}>
      <div className="surface-overlay rounded-xl p-5 max-w-md w-full animate-rise" onClick={(e) => e.stopPropagation()}>
        <div className="flex items-center justify-between mb-4">
          <div className="flex items-center gap-2">
            <AlertTriangle size={18} style={{ color: "var(--clay)" }} />
            <h2 className="text-base font-bold">Aplicar Penalização</h2>
          </div>
          <button onClick={onClose} className="w-8 h-8 rounded grid place-items-center hover:bg-[var(--bg-hover)]">
            <X size={16} />
          </button>
        </div>

        <form onSubmit={submit} className="space-y-4">
          <div>
            <label className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)] block mb-1.5">
              Tipo de entidade
            </label>
            <div className="seg">
              <button type="button" className="seg-item" data-on={entity === "team"} onClick={() => { setEntity("team"); setEntityId(0); }}>
                <Users size={13} /> Equipa
              </button>
              <button type="button" className="seg-item" data-on={entity === "player"} onClick={() => { setEntity("player"); setEntityId(0); }}>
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
                const id = entity === "team" ? (x as TeamWithPlayers).team.id : (x as Player).id;
                const label = entity === "team" ? teamLabel(x as TeamWithPlayers) : (x as Player).name;
                return <option key={id} value={id}>{label}</option>;
              })}
            </select>
          </div>

          <div>
            <label className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)] block mb-1.5">
              Pontos ({points > 0 ? "adicionar" : "deduzir"})
            </label>
            <div className="flex items-center gap-2">
              <button type="button" onClick={() => setPoints((p) => Math.max(-99, p - 1))} className="btn w-10">−</button>
              <input type="number" value={points} onChange={(e) => setPoints(Number(e.target.value))}
                className="field flex-1 text-center font-mono font-black text-lg" />
              <button type="button" onClick={() => setPoints((p) => Math.min(99, p + 1))} className="btn w-10">+</button>
            </div>
            <p className="text-[11px] text-[var(--text-muted)] mt-1.5">
              {points < 0 ? "Deduz pontos da classificação (ex: má conduta)." : "Adiciona pontos bónus (ex: fair play)."}
            </p>
          </div>

          <div>
            <label className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)] block mb-1.5">
              Motivo (obrigatório, fica no audit log)
            </label>
            <textarea value={reason} onChange={(e) => setReason(e.target.value)} rows={2}
              placeholder="Ex: Cartão vermelho por protesto, atraso injustificado…"
              className="field" />
          </div>

          <div className="flex justify-end gap-2 pt-2">
            <button type="button" onClick={onClose} className="btn">Cancelar</button>
            <button type="submit" disabled={busy || !entityId || !reason.trim()}
              className="btn btn-danger">
              {busy ? <Loader2 size={13} className="animate-spin" /> : <AlertTriangle size={13} />}
              Aplicar Penalização
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}