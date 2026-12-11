import { useEffect, useState } from "react";
import { X, Star, Heart, Ban, Loader2 } from "lucide-react";
import { api } from "../lib/api";
import type { Player } from "../lib/types";
import { toast } from "../lib/toast";

interface Props {
  players: Player[];
  onClose: () => void;
  onUpdated: () => void;
}

export default function PlayerPreferencesDrawer({ players, onClose, onUpdated }: Props) {
  const [selected, setSelected] = useState<Player | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  async function setPot(playerId: number, pot: number) {
    setBusy(`pot-${playerId}`);
    try {
      await api.setPlayerPot(playerId, pot);
      toast.success(`Pote atualizado para ${pot}`);
      onUpdated();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(null);
    }
  }

  async function setPref(playerId: number, prefType: "must_play_with" | "must_not_play_with", targetId: number) {
    setBusy(`pref-${playerId}-${targetId}`);
    try {
      await api.setPlayerPreference(playerId, prefType, targetId);
      onUpdated();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(null);
    }
  }

  async function removePref(playerId: number, prefType: string, targetId: number) {
    setBusy(`unpref-${playerId}-${targetId}`);
    try {
      await api.removePlayerPreference(playerId, prefType, targetId);
      onUpdated();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(null);
    }
  }

  return (
    <div className="fixed inset-0 z-[110] flex justify-end" style={{ background: "var(--scrim)" }} onClick={onClose}>
      <div className="w-full max-w-md h-full overflow-y-auto surface-overlay animate-rise p-5" onClick={(e) => e.stopPropagation()}>
        <div className="flex items-start justify-between gap-3 mb-4">
          <div className="min-w-0">
            <div className="text-[10px] font-mono uppercase tracking-widest text-[var(--text-muted)]">Preferências & Potes</div>
            <h2 className="text-xl font-black tracking-tight">Sorteio Avançado</h2>
          </div>
          <button onClick={onClose} className="w-8 h-8 rounded grid place-items-center hover:bg-[var(--bg-hover)] shrink-0">
            <X size={16} />
          </button>
        </div>

        <div className="rounded-lg p-3 mb-4 surface-subtle text-[11px] text-[var(--text-secondary)] leading-snug">
          <p className="mb-2"><b>Potes:</b> Define o nível de cada jogador (1-99). Ao usar "Sorteio por Potes", o sistema pega 1 de cada pote para formar equipas equilibradas.</p>
          <p><b>Preferências:</b> Define com quem cada jogador <b>tem de jogar</b> (ex: casal) ou <b>nunca pode jogar</b> (ex: rival). O motor respeita isto ao formar equipas.</p>
        </div>

        <div className="space-y-2">
          {players.map((p) => (
            <div key={p.id} className="rounded-lg surface-subtle p-3">
              <div className="flex items-center gap-2 mb-2">
                <button onClick={() => setSelected(selected?.id === p.id ? null : p)}
                  className="flex-1 text-left font-bold text-sm truncate hover:text-[var(--wine)] transition">
                  {p.name}
                </button>
                {p.penalty_points > 0 && (
                  <span className="chip" style={{ color: "var(--clay)" }}>-{p.penalty_points}</span>
                )}
              </div>

              <div className="flex items-center gap-2">
                <Star size={12} style={{ color: "var(--brass)" }} />
                <span className="text-[10px] font-mono uppercase text-[var(--text-muted)]">Pote:</span>
                <input type="number" min={0} max={99} value={p.pot}
                  onChange={(e) => setPot(p.id, Math.max(0, Math.min(99, Number(e.target.value))))}
                  disabled={busy === `pot-${p.id}`}
                  className="w-16 h-7 px-1 text-center font-mono text-xs rounded border border-[var(--border-strong)] bg-[var(--bg-canvas)]" />
              </div>

              {selected?.id === p.id && (
                <div className="mt-3 pt-3 border-t border-[var(--border-subtle)] space-y-2 animate-rise">
                  <div className="text-[10px] font-mono uppercase text-[var(--text-muted)]">Preferências de {p.name}</div>
                  <div className="grid grid-cols-2 gap-2">
                    <button onClick={() => {
                      const target = prompt("ID do jogador com quem TEM de jogar:");
                      if (target) setPref(p.id, "must_play_with", Number(target));
                    }} disabled={!!busy} className="btn h-8 text-[10px]">
                      <Heart size={11} /> + Jogar com
                    </button>
                    <button onClick={() => {
                      const target = prompt("ID do jogador com quem NUNCA pode jogar:");
                      if (target) setPref(p.id, "must_not_play_with", Number(target));
                    }} disabled={!!busy} className="btn h-8 text-[10px]">
                      <Ban size={11} /> + Nunca com
                    </button>
                  </div>
                </div>
              )}
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}