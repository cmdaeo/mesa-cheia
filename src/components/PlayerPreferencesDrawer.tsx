import { useEffect, useMemo, useState } from "react";
import { X, Star, Heart, Ban, Loader2 } from "lucide-react";
import { api } from "../lib/api";
import type { Player } from "../lib/types";
import { toast } from "../lib/toast";

type PrefType = "must_play_with" | "must_not_play_with";

interface LocalPref {
  pref_type: PrefType;
  target_id: number;
}

interface Props {
  tournamentId?: number;
  players: Player[];
  onClose: () => void;
  onUpdated: () => void;
}

export default function PlayerPreferencesDrawer({ tournamentId, players, onClose, onUpdated }: Props) {
  const [selected, setSelected] = useState<number | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [prefsByPlayer, setPrefsByPlayer] = useState<Record<number, LocalPref[]>>({});
  const [targetSelect, setTargetSelect] = useState<Record<string, number>>({});
  const resolvedTournamentId = tournamentId ?? players[0]?.tournament_id;

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") onClose();
    }
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [onClose]);

  useEffect(() => {
    if (!resolvedTournamentId) return;
    let cancelled = false;
    api
      .listPlayerPreferences(resolvedTournamentId)
      .then((list) => {
        if (cancelled) return;
        const grouped: Record<number, LocalPref[]> = {};
        for (const item of list) {
          (grouped[item.player_id] ??= []).push({
            pref_type: item.pref_type,
            target_id: item.target_id,
          });
        }
        setPrefsByPlayer(grouped);
      })
      .catch(() => {
        /* ignora falha silenciosa de hidratação */
      });
    return () => {
      cancelled = true;
    };
  }, [resolvedTournamentId]);

  const playerMap = useMemo(() => new Map(players.map((p) => [p.id, p])), [players]);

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

  async function setPref(playerId: number, prefType: PrefType, targetId: number) {
    if (!targetId || targetId === playerId) return;
    setBusy(`pref-${playerId}-${targetId}`);
    try {
      await api.setPlayerPreference(playerId, prefType, targetId);
      setPrefsByPlayer((prev) => {
        const current = prev[playerId] ?? [];
        const filtered = current.filter((x) => x.target_id !== targetId);
        return { ...prev, [playerId]: [...filtered, { pref_type: prefType, target_id: targetId }] };
      });
      setTargetSelect((prev) => ({ ...prev, [`${playerId}-${prefType}`]: 0 }));
      toast.success("Preferência guardada");
      onUpdated();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(null);
    }
  }

  async function removePref(playerId: number, prefType: PrefType, targetId: number) {
    setBusy(`unpref-${playerId}-${targetId}`);
    try {
      await api.removePlayerPreference(playerId, prefType, targetId);
      setPrefsByPlayer((prev) => ({
        ...prev,
        [playerId]: (prev[playerId] ?? []).filter(
          (x) => !(x.pref_type === prefType && x.target_id === targetId)
        ),
      }));
      toast.success("Preferência removida");
      onUpdated();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(null);
    }
  }

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="player-prefs-title"
      className="fixed inset-0 z-[110] flex justify-end"
      style={{ background: "var(--scrim)" }}
      onClick={onClose}
    >
      <div
        className="w-full max-w-md h-full overflow-y-auto surface-overlay animate-rise p-5"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-start justify-between gap-3 mb-4">
          <div className="min-w-0">
            <div className="text-[10px] font-mono uppercase tracking-widest text-[var(--text-muted)]">Preferências & Potes</div>
            <h2 id="player-prefs-title" className="text-xl font-black tracking-tight">Sorteio Avançado</h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Fechar"
            className="w-8 h-8 rounded grid place-items-center hover:bg-[var(--bg-hover)] shrink-0"
          >
            <X size={16} />
          </button>
        </div>

        <div className="rounded-lg p-3 mb-4 surface-subtle text-[11px] text-[var(--text-secondary)] leading-snug">
          <p className="mb-2">
            <b>Potes:</b> Define o nível de cada jogador (1-99). Ao usar "Sorteio por Potes", o sistema pega 1 de cada pote para formar equipas equilibradas.
          </p>
          <p>
            <b>Preferências:</b> Define com quem cada jogador <b>tem de jogar</b> (ex: casal) ou <b>nunca pode jogar</b> (ex: rival). O motor respeita isto ao formar equipas.
          </p>
        </div>

        <div className="space-y-2">
          {players.map((p) => {
            const isOpen = selected === p.id;
            const otherPlayers = players.filter((other) => other.id !== p.id);
            const activePrefs = prefsByPlayer[p.id] ?? [];
            const withTarget = targetSelect[`${p.id}-must_play_with`] ?? 0;
            const againstTarget = targetSelect[`${p.id}-must_not_play_with`] ?? 0;

            return (
              <div key={p.id} className="rounded-lg surface-subtle p-3">
                <div className="flex items-center gap-2 mb-2">
                  <button
                    type="button"
                    onClick={() => setSelected(isOpen ? null : p.id)}
                    className="flex-1 text-left font-bold text-sm truncate hover:text-[var(--wine)] transition"
                  >
                    {p.name}
                  </button>
                  {p.penalty_points !== 0 && (
                    <span className="chip" style={{ color: p.penalty_points > 0 ? "var(--clay)" : "var(--felt)" }}>
                      {p.penalty_points > 0 ? `-${p.penalty_points}` : `+${Math.abs(p.penalty_points)}`}
                    </span>
                  )}
                </div>

                <div className="flex items-center gap-2">
                  <Star size={12} style={{ color: "var(--brass)" }} />
                  <span className="text-[10px] font-mono uppercase text-[var(--text-muted)]">Pote:</span>
                  <input
                    type="number"
                    min={0}
                    max={99}
                    value={p.pot}
                    onChange={(e) => {
                      const val = parseInt(e.target.value, 10);
                      setPot(p.id, Number.isNaN(val) ? 0 : Math.max(0, Math.min(99, val)));
                    }}
                    disabled={busy === `pot-${p.id}`}
                    className="w-16 h-7 px-1 text-center font-mono text-xs rounded border border-[var(--border-strong)] bg-[var(--bg-canvas)]"
                  />
                  {busy === `pot-${p.id}` && <Loader2 size={12} className="animate-spin text-[var(--text-muted)]" />}
                </div>

                {activePrefs.length > 0 && (
                  <div className="flex flex-wrap gap-1 mt-2">
                    {activePrefs.map((pref) => {
                      const targetName = playerMap.get(pref.target_id)?.name ?? `#${pref.target_id}`;
                      const isWith = pref.pref_type === "must_play_with";
                      return (
                        <span
                          key={`${pref.pref_type}-${pref.target_id}`}
                          className="inline-flex items-center gap-1 px-2 py-0.5 rounded text-[10px] font-semibold"
                          style={{
                            background: `color-mix(in oklab, ${isWith ? "var(--felt)" : "var(--clay)"} 15%, transparent)`,
                            color: isWith ? "var(--felt)" : "var(--clay)",
                          }}
                        >
                          {isWith ? <Heart size={9} /> : <Ban size={9} />}
                          {targetName}
                          <button
                            type="button"
                            onClick={() => removePref(p.id, pref.pref_type, pref.target_id)}
                            disabled={!!busy}
                            aria-label={`Remover preferência com ${targetName}`}
                            className="hover:opacity-75"
                          >
                            <X size={10} />
                          </button>
                        </span>
                      );
                    })}
                  </div>
                )}

                {isOpen && otherPlayers.length > 0 && (
                  <div className="mt-3 pt-3 border-t border-[var(--border-subtle)] space-y-2 animate-rise">
                    <div className="text-[10px] font-mono uppercase text-[var(--text-muted)]">Preferências de {p.name}</div>

                    <div className="flex gap-1.5">
                      <select
                        value={withTarget}
                        onChange={(e) =>
                          setTargetSelect((prev) => ({
                            ...prev,
                            [`${p.id}-must_play_with`]: Number(e.target.value),
                          }))
                        }
                        className="field h-8 text-xs flex-1"
                      >
                        <option value={0}>Jogar com…</option>
                        {otherPlayers.map((op) => (
                          <option key={op.id} value={op.id}>
                            {op.name}
                          </option>
                        ))}
                      </select>
                      <button
                        type="button"
                        onClick={() => setPref(p.id, "must_play_with", withTarget)}
                        disabled={!!busy || !withTarget}
                        className="btn h-8 text-[10px] shrink-0"
                      >
                        <Heart size={11} /> Adicionar
                      </button>
                    </div>

                    <div className="flex gap-1.5">
                      <select
                        value={againstTarget}
                        onChange={(e) =>
                          setTargetSelect((prev) => ({
                            ...prev,
                            [`${p.id}-must_not_play_with`]: Number(e.target.value),
                          }))
                        }
                        className="field h-8 text-xs flex-1"
                      >
                        <option value={0}>Nunca jogar com…</option>
                        {otherPlayers.map((op) => (
                          <option key={op.id} value={op.id}>
                            {op.name}
                          </option>
                        ))}
                      </select>
                      <button
                        type="button"
                        onClick={() => setPref(p.id, "must_not_play_with", againstTarget)}
                        disabled={!!busy || !againstTarget}
                        className="btn h-8 text-[10px] shrink-0"
                      >
                        <Ban size={11} /> Adicionar
                      </button>
                    </div>
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
