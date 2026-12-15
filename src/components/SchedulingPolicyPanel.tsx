import { useEffect, useState } from "react";
import { Clock, Users, Calendar, ShieldAlert, Trash2, Plus } from "lucide-react";
import type { SchedulingPolicy, ReadinessCondition, ConditionLogic } from "../lib/types";

interface Props {
  value: SchedulingPolicy;
  onChange: (next: SchedulingPolicy) => void;
}

const CONDITION_TYPES: ReadinessCondition["type"][] = [
  "min_tournament_games_elapsed",
  "min_minutes_elapsed",
  "min_distinct_opponents_played",
  "all_other_tables_busy_first",
  "manual_approval_required",
  "exclude_tables",
];

export default function SchedulingPolicyPanel({ value, onChange }: Props) {
  const replaceCondition = (idx: number, nextCond: ReadinessCondition) => {
    onChange({
      ...value,
      conditions: value.conditions.map((c, i) => (i === idx ? nextCond : c)),
    });
  };

  const removeCondition = (idx: number) => {
    onChange({
      ...value,
      conditions: value.conditions.filter((_, i) => i !== idx),
    });
  };

  const addCondition = (type: ReadinessCondition["type"]) => {
    let newCond: ReadinessCondition;
    switch (type) {
      case "min_tournament_games_elapsed":
        newCond = { type, count: 1 };
        break;
      case "min_minutes_elapsed":
        newCond = { type, minutes: 5 };
        break;
      case "min_distinct_opponents_played":
        newCond = { type, count: 1 };
        break;
      case "all_other_tables_busy_first":
        newCond = { type };
        break;
      case "manual_approval_required":
        newCond = { type };
        break;
      case "exclude_tables":
        newCond = { type, table_ids: [] };
        break;
    }
    onChange({
      ...value,
      conditions: [...value.conditions, newCond],
    });
  };

  const availableTypes = CONDITION_TYPES.filter(
    (t) => !value.conditions.some((c) => c.type === t)
  );

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between">
        <div className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)] flex items-center gap-1.5">
          <ShieldAlert size={14} /> Política de Agendamento
        </div>
        <label className="flex items-center gap-2 text-xs cursor-pointer select-none">
          <input
            type="checkbox"
            checked={value.enabled}
            onChange={(e) => onChange({ ...value, enabled: e.target.checked })}
            className="accent-[var(--felt)]"
          />
          <span className={value.enabled ? "text-[var(--text-primary)] font-semibold" : "text-[var(--text-muted)]"}>
            Ativar restrições
          </span>
        </label>
      </div>

      {!value.enabled ? (
        <div className="text-[11px] text-[var(--text-muted)] italic p-3 rounded-lg surface-subtle">
          As equipas podem ser atribuídas a mesas imediatamente, sem restrições de descanso ou aprovação.
        </div>
      ) : (
        <>
          <div className="flex items-center gap-2 mb-2">
            <span className="text-[10px] font-mono uppercase text-[var(--text-muted)]">Lógica:</span>
            <select
              value={value.logic}
              onChange={(e) => onChange({ ...value, logic: e.target.value as ConditionLogic })}
              className="h-7 px-2 rounded border border-[var(--border-strong)] bg-[var(--bg-canvas)] text-xs"
            >
              <option value="all">TODAS as condições devem ser satisfeitas</option>
              <option value="any">BASTA UMA condição ser satisfeita</option>
            </select>
          </div>

          <div className="space-y-2">
            {value.conditions.map((cond, idx) => (
              <div key={cond.type} className="flex items-start gap-2 p-2.5 rounded-lg surface-subtle group">
                <div className="flex-1 space-y-2">
                  {cond.type === "min_tournament_games_elapsed" && (
                    <div className="flex items-center gap-2 text-xs flex-wrap">
                      <Calendar size={14} className="text-[var(--azure)] shrink-0" />
                      <span>Mínimo de</span>
                      <input
                        type="number"
                        min={1}
                        max={20}
                        value={cond.count}
                        onChange={(e) =>
                          replaceCondition(idx, {
                            type: "min_tournament_games_elapsed",
                            count: Math.max(1, Number(e.target.value) || 1),
                          })
                        }
                        className="w-16 h-7 text-center rounded border border-[var(--border-strong)] bg-[var(--bg-canvas)]"
                      />
                      <span>jogo(s) no torneio antes de poder jogar novamente.</span>
                    </div>
                  )}
                  {cond.type === "min_minutes_elapsed" && (
                    <div className="flex items-center gap-2 text-xs flex-wrap">
                      <Clock size={14} className="text-[var(--brass)] shrink-0" />
                      <span>Pausa mínima de</span>
                      <input
                        type="number"
                        min={1}
                        max={120}
                        value={cond.minutes}
                        onChange={(e) =>
                          replaceCondition(idx, {
                            type: "min_minutes_elapsed",
                            minutes: Math.max(1, Number(e.target.value) || 1),
                          })
                        }
                        className="w-16 h-7 text-center rounded border border-[var(--border-strong)] bg-[var(--bg-canvas)]"
                      />
                      <span>minutos entre jogos.</span>
                    </div>
                  )}
                  {cond.type === "min_distinct_opponents_played" && (
                    <div className="flex items-center gap-2 text-xs flex-wrap">
                      <Users size={14} className="text-[var(--violet)] shrink-0" />
                      <span>Pelo menos</span>
                      <input
                        type="number"
                        min={1}
                        max={20}
                        value={cond.count}
                        onChange={(e) =>
                          replaceCondition(idx, {
                            type: "min_distinct_opponents_played",
                            count: Math.max(1, Number(e.target.value) || 1),
                          })
                        }
                        className="w-16 h-7 text-center rounded border border-[var(--border-strong)] bg-[var(--bg-canvas)]"
                      />
                      <span>adversário(s) diferente(s) devem jogar antes.</span>
                    </div>
                  )}
                  {cond.type === "all_other_tables_busy_first" && (
                    <div className="flex items-center gap-2 text-xs">
                      <ShieldAlert size={14} className="text-[var(--clay)] shrink-0" />
                      <span>Todas as outras mesas livres devem ser ocupadas primeiro.</span>
                    </div>
                  )}
                  {cond.type === "manual_approval_required" && (
                    <div className="flex items-center gap-2 text-xs">
                      <ShieldAlert size={14} className="text-[var(--wine)] shrink-0" />
                      <span>Atribuição de mesa requer aprovação manual do operador.</span>
                    </div>
                  )}
                  {cond.type === "exclude_tables" && (
                    <ExcludeTablesInput
                      tableIds={cond.table_ids}
                      onChange={(table_ids) => replaceCondition(idx, { type: "exclude_tables", table_ids })}
                    />
                  )}
                </div>
                <button
                  type="button"
                  onClick={() => removeCondition(idx)}
                  aria-label="Remover condição"
                  className="opacity-70 group-hover:opacity-100 p-1.5 rounded hover:bg-[var(--bg-hover)] text-[var(--clay)] transition mt-0.5"
                >
                  <Trash2 size={14} />
                </button>
              </div>
            ))}
          </div>

          {availableTypes.length > 0 && (
            <div className="relative">
              <select
                className="w-full h-9 px-3 pr-8 rounded-md border border-[var(--border-strong)] bg-[var(--bg-canvas)] text-xs appearance-none cursor-pointer"
                onChange={(e) => {
                  if (e.target.value) {
                    addCondition(e.target.value as ReadinessCondition["type"]);
                    e.target.value = "";
                  }
                }}
                value=""
              >
                <option value="" disabled>
                  Adicionar restrição...
                </option>
                {availableTypes.map((t) => (
                  <option key={t} value={t}>
                    {t === "min_tournament_games_elapsed" && "Mínimo de jogos no torneio"}
                    {t === "min_minutes_elapsed" && "Pausa mínima em minutos"}
                    {t === "min_distinct_opponents_played" && "Mínimo de adversários diferentes"}
                    {t === "all_other_tables_busy_first" && "Todas as outras mesas ocupadas primeiro"}
                    {t === "manual_approval_required" && "Aprovação manual obrigatória"}
                    {t === "exclude_tables" && "Excluir mesas específicas"}
                  </option>
                ))}
              </select>
              <Plus size={14} className="absolute right-2.5 top-1/2 -translate-y-1/2 text-[var(--text-muted)] pointer-events-none" />
            </div>
          )}
        </>
      )}
    </div>
  );
}

function ExcludeTablesInput({
  tableIds,
  onChange,
}: {
  tableIds: number[];
  onChange: (ids: number[]) => void;
}) {
  const [raw, setRaw] = useState(() => tableIds.join(", "));

  useEffect(() => {
    const parsed = raw
      .split(/[\s,]+/)
      .map((s) => parseInt(s, 10))
      .filter((n) => Number.isInteger(n) && n > 0);
    if (parsed.join(",") !== tableIds.join(",")) {
      setRaw(tableIds.join(", "));
    }
  }, [tableIds]);

  const handleChange = (text: string) => {
    setRaw(text);
    const parsed = Array.from(
      new Set(
        text
          .split(/[\s,]+/)
          .map((s) => parseInt(s, 10))
          .filter((n) => Number.isInteger(n) && n > 0)
      )
    );
    onChange(parsed);
  };

  return (
    <div className="flex items-center gap-2 text-xs">
      <ShieldAlert size={14} className="text-[var(--text-muted)] shrink-0" />
      <span>Excluir mesas (nº):</span>
      <input
        type="text"
        value={raw}
        onChange={(e) => handleChange(e.target.value)}
        onBlur={() => setRaw(tableIds.join(", "))}
        placeholder="Ex: 1, 3"
        className="flex-1 h-7 px-2 rounded border border-[var(--border-strong)] bg-[var(--bg-canvas)] font-mono"
      />
    </div>
  );
}
