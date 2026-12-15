import { useEffect, useMemo, useState } from "react";
import { ClipboardList, RefreshCw, Search } from "lucide-react";
import { api } from "../lib/api";
import type { AuditEntry } from "../lib/types";
import AppShell from "../components/AppShell";
import { toast } from "../lib/toast";
import { formatDateTime, formatDay } from "../lib/domain";

const ACTION_META: Record<string, { label: string; hue: string }> = {
  create_tournament: { label: "Criou torneio", hue: "var(--azure)" },
  update_tournament: { label: "Atualizou torneio", hue: "var(--azure)" },
  delete_tournament: { label: "Apagou torneio", hue: "var(--clay)" },
  start_tournament: { label: "Arrancou torneio", hue: "var(--felt)" },
  restart_tournament: { label: "Reiniciou torneio", hue: "var(--brass)" },
  finish_tournament: { label: "Terminou torneio", hue: "var(--brass)" },
  next_round: { label: "Gerou nova ronda", hue: "var(--violet)" },
  add_team: { label: "Inscreveu equipa", hue: "var(--felt)" },
  update_team: { label: "Atualizou equipa", hue: "var(--azure)" },
  add_player: { label: "Inscreveu jogador", hue: "var(--felt)" },
  remove_team: { label: "Removeu equipa", hue: "var(--clay)" },
  remove_player: { label: "Removeu jogador", hue: "var(--clay)" },
  withdraw_team: { label: "Retirou equipa", hue: "var(--clay)" },
  withdraw_player: { label: "Retirou jogador", hue: "var(--clay)" },
  substitute_player: { label: "Substituiu jogador", hue: "var(--azure)" },
  apply_penalty: { label: "Aplicou penalização", hue: "var(--clay)" },
  assign_table: { label: "Atribuiu mesa", hue: "var(--wine)" },
  unassign_table: { label: "Retirou mesa", hue: "var(--text-muted)" },
  create_table: { label: "Criou mesa", hue: "var(--felt)" },
  update_table: { label: "Atualizou mesa", hue: "var(--azure)" },
  delete_table: { label: "Apagou mesa", hue: "var(--clay)" },
  auto_assign: { label: "Auto-atribuiu mesa", hue: "var(--wine)" },
  generate_pin: { label: "Gerou PIN de árbitro", hue: "var(--brass)" },
  submit_referee_result: { label: "Árbitro submeteu resultado", hue: "var(--felt)" },
  start_match: { label: "Iniciou partida", hue: "var(--felt)" },
  register_result: { label: "Registou resultado", hue: "var(--azure)" },
  revert_result: { label: "Reverteu resultado", hue: "var(--brass)" },
  update_pipeline: { label: "Atualizou pipeline", hue: "var(--violet)" },
  advance_stage: { label: "Avançou fase", hue: "var(--violet)" },
};

const ENTITY_LABEL: Record<string, string> = {
  tournament: "torneio",
  team: "equipa",
  player: "jogador",
  match: "jogo",
  table: "mesa",
  penalty: "penalização",
  stage: "fase",
  pipeline: "pipeline",
  auth: "sessão",
};

export default function Audit() {
  const [entries, setEntries] = useState<AuditEntry[]>([]);
  const [loading, setLoading] = useState(true);
  const [query, setQuery] = useState("");
  const [action, setAction] = useState("all");

  async function refresh() {
    setLoading(true);
    try {
      setEntries(await api.listAuditLog(600));
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    refresh();
  }, []);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return entries.filter((e) => {
      if (action !== "all" && e.action !== action) return false;
      if (!q) return true;
      return (
        e.action.toLowerCase().includes(q) ||
        e.entity.toLowerCase().includes(q) ||
        (e.detail ?? "").toLowerCase().includes(q) ||
        e.actor.toLowerCase().includes(q)
      );
    });
  }, [entries, query, action]);

  const days = useMemo(() => {
    const map = new Map<string, AuditEntry[]>();
    for (const e of filtered) {
      const key = formatDay(e.ts);
      const list = map.get(key) ?? [];
      list.push(e);
      map.set(key, list);
    }
    return [...map.entries()];
  }, [filtered]);

  const actionsPresent = useMemo(
    () => [...new Set(entries.map((e) => e.action))].sort(),
    [entries]
  );

  return (
    <AppShell
      title="Auditoria"
      subtitle={`${filtered.length} de ${entries.length} ações registadas`}
      showBack
      actions={
        <button onClick={refresh} className="btn">
          <RefreshCw size={14} className={loading ? "animate-spin" : ""} /> Atualizar
        </button>
      }
    >
      <div className="flex flex-wrap gap-2 mb-4">
        <div className="relative flex-1 min-w-[200px]">
          <Search size={14} className="absolute left-3 top-1/2 -translate-y-1/2 text-[var(--text-muted)]" />
          <input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Procurar por ação, entidade ou detalhe…"
            className="field pl-9"
          />
        </div>
        <select value={action} onChange={(e) => setAction(e.target.value)} className="field w-auto">
          <option value="all">Todas as ações</option>
          {actionsPresent.map((a) => (
            <option key={a} value={a}>
              {ACTION_META[a]?.label ?? a}
            </option>
          ))}
        </select>
      </div>

      {loading && entries.length === 0 ? (
        <div className="surface-card rounded-xl p-14 text-center text-xs text-[var(--text-muted)]">
          A carregar…
        </div>
      ) : filtered.length === 0 ? (
        <div className="surface-card rounded-xl p-14 text-center">
          <ClipboardList size={32} className="mx-auto mb-2 opacity-35" />
          <p className="text-xs text-[var(--text-muted)]">Sem ações para este filtro.</p>
        </div>
      ) : (
        <div className="space-y-4">
          {days.map(([day, list]) => (
            <section key={day}>
              <div className="text-[10px] font-mono uppercase tracking-[0.2em] text-[var(--text-muted)] font-bold mb-2 px-1">
                {day} · {list.length}
              </div>
              <div className="surface-card rounded-xl divide-y divide-[var(--border-subtle)] overflow-hidden">
                {list.map((e) => {
                  const meta = ACTION_META[e.action] ?? { label: e.action, hue: "var(--text-secondary)" };
                  return (
                    <div key={e.id} className="px-4 py-2.5 flex items-start gap-3 text-xs hover:bg-[var(--bg-subtle)] transition">
                      <span className="font-mono text-[10px] text-[var(--text-muted)] shrink-0 pt-0.5 w-32 tabular-nums">
                        {formatDateTime(e.ts)}
                      </span>
                      <span className="chip shrink-0" style={{ color: meta.hue }}>
                        {e.actor}
                      </span>
                      <span className="flex-1 min-w-0">
                        <span className="font-bold">{meta.label}</span>
                        <span className="text-[var(--text-muted)]">
                          {" · "}
                          {ENTITY_LABEL[e.entity] ?? e.entity}
                        </span>
                        {e.entity_id !== null && (
                          <span className="font-mono text-[var(--text-muted)]"> #{e.entity_id}</span>
                        )}
                        {e.detail && (
                          <span className="text-[var(--text-secondary)]"> - {e.detail}</span>
                        )}
                      </span>
                    </div>
                  );
                })}
              </div>
            </section>
          ))}
        </div>
      )}
    </AppShell>
  );
}
