import { useEffect, useMemo, useRef, useState } from "react";
import { ChevronLeft, ChevronRight, Undo2, Play, Table2, KeyRound } from "lucide-react";
import type { Match, TeamView } from "../lib/types";
import { groupByRound, isBracket, isBye, isReady, outcome, roundName, roundsOf, statusHue, STATUS_LABEL, teamShort } from "../lib/domain";

const CARD_W = 264, CARD_H = 132, GAP = 16, COL = 60;

interface Props {
  matches: Match[];
  teams: TeamView[];
  mode: string;
  isAdmin: boolean;
  suppressedNoTableIds?: Set<number>;
  onAssign: (id: number, table: number) => void;
  onUnassign: (id: number) => void;
  onOpenTablePicker?: (m: Match) => void;
  onPin?: (m: Match) => void;
  onStart: (id: number) => void;
  onRevert: (id: number) => void;
  onScore: (m: Match) => void;
}

export default function BracketView({
  matches,
  teams,
  mode,
  isAdmin,
  suppressedNoTableIds,
  onAssign,
  onUnassign,
  onOpenTablePicker,
  onPin,
  onStart,
  onRevert,
  onScore,
}: Props) {
  const scroller = useRef<HTMLDivElement>(null);
  const bracket = isBracket(mode);
  const byRound = useMemo(() => groupByRound(matches), [matches]);
  const rounds = useMemo(() => roundsOf(matches), [matches]);
  const live = useMemo(
    () => rounds.find((r) => byRound[r].some((m) => m.status !== "finished")) ?? rounds[rounds.length - 1] ?? 0,
    [rounds, byRound]
  );
  const [focus, setFocus] = useState(live);
  useEffect(() => setFocus(live), [live]);

  const byId = useMemo(() => new Map(teams.map((t) => [t.id, t])), [teams]);

  const layout = useMemo(() => {
    if (!bracket || !rounds.length) return null;
    const maxCount = Math.max(1, ...rounds.map((r) => byRound[r]?.length ?? 1));
    const height = maxCount * (CARD_H + GAP);
    const width = rounds.length * (CARD_W + COL) - COL;
    const pos = new Map<number, { x: number; y: number }>();

    rounds.forEach((r, ri) => {
      const list = byRound[r] ?? [];
      const count = Math.max(1, list.length);
      const slot = height / count;
      list.forEach((m, i) => {
        pos.set(m.id, {
          x: ri * (CARD_W + COL),
          y: i * slot + (slot - CARD_H) / 2,
        });
      });
    });

    const links: Array<{ id: string; d: string; live: boolean }> = [];
    rounds.forEach((r, ri) => {
      if (ri === rounds.length - 1) return;
      const curList = byRound[r] ?? [];
      const nextList = byRound[rounds[ri + 1]] ?? [];
      if (!nextList.length) return;
      curList.forEach((m, i) => {
        const parentIdx = Math.min(nextList.length - 1, Math.floor((i * nextList.length) / curList.length));
        const parent = nextList[parentIdx];
        const from = pos.get(m.id);
        const to = parent && pos.get(parent.id);
        if (!from || !to) return;
        const x1 = from.x + CARD_W;
        const y1 = from.y + CARD_H / 2;
        const x2 = to.x;
        const y2 = to.y + CARD_H / 2;
        const mid = (x1 + x2) / 2;
        links.push({
          id: `${m.id}-${parent.id}`,
          d: `M ${x1} ${y1} H ${mid} V ${y2} H ${x2}`,
          live: outcome(m) !== null,
        });
      });
    });

    return { pos, height, width, links };
  }, [bracket, rounds, byRound]);

  useEffect(() => {
    scroller.current
      ?.querySelector(`[data-round="${focus}"]`)
      ?.scrollIntoView({ behavior: "smooth", inline: "center", block: "nearest" });
  }, [focus]);

  if (!rounds.length) {
    return <div className="surface-card rounded-xl p-12 text-center text-sm text-[var(--text-muted)]">Ainda não há jogos gerados.</div>;
  }

  const step = (d: -1 | 1) => {
    const n = rounds[rounds.indexOf(focus) + d];
    if (n !== undefined) setFocus(n);
  };

  return (
    <div className="space-y-3">
      <div className="flex items-center gap-2 flex-wrap">
        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={() => step(-1)}
            disabled={rounds.indexOf(focus) <= 0}
            className="w-8 h-8 rounded-md surface-subtle hover:bg-[var(--bg-hover)] disabled:opacity-30 grid place-items-center"
            aria-label="Ronda anterior"
          >
            <ChevronLeft size={15} />
          </button>
          <button
            type="button"
            onClick={() => step(1)}
            disabled={rounds.indexOf(focus) >= rounds.length - 1}
            className="w-8 h-8 rounded-md surface-subtle hover:bg-[var(--bg-hover)] disabled:opacity-30 grid place-items-center"
            aria-label="Ronda seguinte"
          >
            <ChevronRight size={15} />
          </button>
        </div>
        <div className="flex gap-1 flex-wrap">
          {rounds.map((r) => (
            <button
              key={r}
              type="button"
              onClick={() => setFocus(r)}
              className="h-8 px-2.5 rounded-md text-[11px] font-mono font-bold border transition"
              style={{
                background: r === focus ? "var(--text-primary)" : "var(--bg-subtle)",
                color: r === focus ? "var(--bg-surface)" : "var(--text-secondary)",
                borderColor: r === focus ? "var(--text-primary)" : "var(--border-subtle)",
              }}
            >
              {bracket ? roundName(r, rounds.length) : `R${String(r).padStart(2, "0")}`}
            </button>
          ))}
        </div>
      </div>

      <div ref={scroller} className="overflow-x-auto pb-3 pt-5">
        {bracket && layout ? (
          <div className="relative" style={{ width: layout.width, height: layout.height, minWidth: layout.width }}>
            <svg className="absolute inset-0 pointer-events-none" width={layout.width} height={layout.height} aria-hidden="true">
              {layout.links.map((l) => (
                <path
                  key={l.id}
                  d={l.d}
                  fill="none"
                  strokeWidth={l.live ? 2 : 1.4}
                  stroke={l.live ? "var(--felt)" : "var(--border-strong)"}
                  strokeDasharray={l.live ? undefined : "4 4"}
                  opacity={l.live ? 0.85 : 0.5}
                />
              ))}
            </svg>
            {rounds.map((r, ri) => (
              <div
                key={r}
                data-round={r}
                className="absolute top-0 font-mono text-[10px] uppercase tracking-widest font-bold"
                style={{
                  left: ri * (CARD_W + COL),
                  width: CARD_W,
                  color: r === focus ? "var(--wine)" : "var(--text-muted)",
                  transform: "translateY(-18px)",
                }}
              >
                {roundName(r, rounds.length)}
              </div>
            ))}
            {rounds.flatMap((r) =>
              byRound[r].map((m) => {
                const p = layout.pos.get(m.id)!;
                return (
                  <div key={m.id} className="absolute" style={{ left: p.x, top: p.y, width: CARD_W }}>
                    <Card
                      m={m}
                      byId={byId}
                      isAdmin={isAdmin}
                      suppressedNoTableIds={suppressedNoTableIds}
                      onAssign={onAssign}
                      onUnassign={onUnassign}
                      onOpenTablePicker={onOpenTablePicker}
                      onPin={onPin}
                      onStart={onStart}
                      onRevert={onRevert}
                      onScore={onScore}
                    />
                  </div>
                );
              })
            )}
          </div>
        ) : (
          <div className="flex gap-4 items-start min-w-min">
            {rounds.map((r) => (
              <div key={r} data-round={r} className="flex flex-col gap-2.5 shrink-0" style={{ width: CARD_W }}>
                <div
                  className="px-3 py-1.5 rounded-md text-[10px] font-mono uppercase tracking-widest font-bold"
                  style={{
                    background: r === focus ? "var(--text-primary)" : "var(--bg-subtle)",
                    color: r === focus ? "var(--bg-surface)" : "var(--text-secondary)",
                  }}
                >
                  Jornada {String(r).padStart(2, "0")}
                </div>
                {byRound[r].map((m) => (
                  <Card
                    key={m.id}
                    m={m}
                    byId={byId}
                    isAdmin={isAdmin}
                    suppressedNoTableIds={suppressedNoTableIds}
                    onAssign={onAssign}
                    onUnassign={onUnassign}
                    onOpenTablePicker={onOpenTablePicker}
                    onPin={onPin}
                    onStart={onStart}
                    onRevert={onRevert}
                    onScore={onScore}
                  />
                ))}
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}

function Card({
  m,
  byId,
  isAdmin,
  suppressedNoTableIds,
  onAssign,
  onUnassign,
  onOpenTablePicker,
  onPin,
  onStart,
  onRevert,
  onScore,
}: {
  m: Match;
  byId: Map<number, TeamView>;
  isAdmin: boolean;
  suppressedNoTableIds?: Set<number>;
  onAssign: (id: number, t: number) => void;
  onUnassign: (id: number) => void;
  onOpenTablePicker?: (m: Match) => void;
  onPin?: (m: Match) => void;
  onStart: (id: number) => void;
  onRevert: (id: number) => void;
  onScore: (m: Match) => void;
}) {
  const [table, setTable] = useState("");
  const [showTableInput, setShowTableInput] = useState(false);
  const ready = isReady(m);
  const bye = isBye(m);
  const w = outcome(m);
  const hasTable = (m.table_id !== null && m.table_id > 0) || m.table_no > 0;
  const suppressNoTable =
    !hasTable &&
    (Boolean(suppressedNoTableIds?.has(m.id)) || m.status === "playing" || m.status === "finished");
  const canAssign = isAdmin && ready && (m.status === "draft" || (m.status === "pending" && !hasTable));
  const canStart = isAdmin && m.status === "pending" && ready;
  const canScore = isAdmin && m.status === "playing" && ready;
  const canRevert = isAdmin && m.status === "finished" && !bye;
  const parsedTable = parseInt(table, 10);
  const isWoResult =
    m.result_type === "forfeit" ||
    m.result_type === "forfeit_a" ||
    m.result_type === "forfeit_b" ||
    m.result_type === "wo_a" ||
    m.result_type === "wo_b" ||
    m.result_type === "withdrawal";

  return (
    <div className={`bracket-card ${m.status === "playing" ? "is-live" : ""} ${!ready ? "is-void" : ""}`}>
      <div className="flex justify-between items-center gap-2 px-2.5 py-1.5 border-b border-[var(--border-subtle)] bg-[var(--bg-subtle)] text-[9px] font-mono uppercase tracking-widest">
        {!suppressNoTable ? (
          <span className="font-bold flex items-center gap-1 truncate">
            <Table2 size={10} className="shrink-0" />
            <span className="truncate">
              {m.table_name
                ? m.table_name
                : m.table_no > 0
                ? `Mesa ${String(m.table_no).padStart(2, "0")}`
                : "Sem mesa"}
            </span>
          </span>
        ) : (
          <span />
        )}
        <div className="flex items-center gap-1.5 shrink-0">
          {m.result_type === "soft_draw" && (
            <span
              className="px-1 rounded text-[8px] font-bold"
              style={{ background: "color-mix(in oklab, var(--azure) 18%, transparent)", color: "var(--azure)" }}
            >
              Soft Draw
            </span>
          )}
          {isWoResult && (
            <span
              className="px-1 rounded text-[8px] font-bold"
              style={{ background: "color-mix(in oklab, var(--clay) 18%, transparent)", color: "var(--clay)" }}
            >
              W.O.
            </span>
          )}
          <span style={{ color: statusHue(m.status) }} className="font-bold">
            {bye ? "Isento" : STATUS_LABEL[m.status] ?? m.status}
          </span>
          {canRevert && (
            <button
              type="button"
              onClick={() => onRevert(m.id)}
              className="text-[var(--text-muted)] hover:text-[var(--clay)] transition"
              title="Reverter resultado"
              aria-label="Reverter resultado"
            >
              <Undo2 size={12} />
            </button>
          )}
        </div>
      </div>
      <Slot
        name={m.team_a_id > 0 ? teamShort(byId.get(m.team_a_id), m.team_a_id) : "A definir"}
        score={m.score_a}
        win={w === "a"}
        lose={w === "b"}
        blank={m.team_a_id <= 0}
      />
      <div className="border-t border-[var(--border-subtle)]" />
      <Slot
        name={
          bye
            ? "Isento (bye)"
            : m.team_b_id && m.team_b_id > 0
            ? teamShort(byId.get(m.team_b_id), m.team_b_id)
            : "A definir"
        }
        score={m.score_b}
        win={w === "b"}
        lose={w === "a"}
        blank={!bye && (!m.team_b_id || m.team_b_id <= 0)}
      />

      {canScore && (
        <div className="p-2 border-t border-[var(--border-subtle)] flex gap-1.5">
          {hasTable && onPin && (
            <button
              type="button"
              onClick={() => onPin(m)}
              className="btn h-8 px-2"
              title="PIN do Árbitro"
              aria-label="PIN do Árbitro"
            >
              <KeyRound size={12} />
            </button>
          )}
          <button type="button" onClick={() => onScore(m)} className="btn btn-solid flex-1 h-8">
            Lançar resultado
          </button>
        </div>
      )}

      {canAssign && m.status === "draft" && (
        onOpenTablePicker ? (
          <div className="p-2 border-t border-[var(--border-subtle)]">
            <button
              type="button"
              onClick={() => onOpenTablePicker(m)}
              className="btn btn-wine w-full h-8 text-xs"
            >
              <Table2 size={12} /> Selecionar mesa
            </button>
          </div>
        ) : (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              if (Number.isInteger(parsedTable) && parsedTable > 0) {
                onAssign(m.id, parsedTable);
                setTable("");
              }
            }}
            className="p-2 border-t border-[var(--border-subtle)] flex gap-1.5"
          >
            <input
              type="number"
              min={1}
              step={1}
              placeholder="Nº"
              value={table}
              onChange={(e) => setTable(e.target.value)}
              className="w-16 h-8 px-2 text-xs font-mono rounded border border-[var(--border-strong)] bg-[var(--bg-canvas)] focus:outline-none"
            />
            <button type="submit" disabled={!Number.isInteger(parsedTable) || parsedTable <= 0} className="btn btn-wine flex-1 h-8">
              Atribuir mesa
            </button>
          </form>
        )
      )}

      {canStart && (
        <div className="p-2 border-t border-[var(--border-subtle)] space-y-1.5">
          <div className="flex gap-1.5">
            {hasTable ? (
              onOpenTablePicker ? (
                <button
                  type="button"
                  onClick={() => onOpenTablePicker(m)}
                  className="btn h-8 px-2 text-xs"
                  title="Alterar mesa"
                  aria-label="Alterar mesa"
                >
                  <Table2 size={12} />
                </button>
              ) : (
                <button type="button" onClick={() => onUnassign(m.id)} className="btn h-8 px-2.5" title="Retirar mesa" aria-label="Retirar mesa">
                  <Undo2 size={12} />
                </button>
              )
            ) : (
              <button
                type="button"
                onClick={() => (onOpenTablePicker ? onOpenTablePicker(m) : setShowTableInput((v) => !v))}
                className="btn h-8 px-2.5 text-xs"
                title="Selecionar mesa"
              >
                <Table2 size={12} /> Mesa
              </button>
            )}
            {hasTable && onPin && (
              <button
                type="button"
                onClick={() => onPin(m)}
                className="btn h-8 px-2 text-xs"
                title="PIN do Árbitro"
                aria-label="PIN do Árbitro"
              >
                <KeyRound size={12} />
              </button>
            )}
            <button type="button" onClick={() => onStart(m.id)} className="btn btn-go flex-1 h-8">
              <Play size={12} /> Iniciar
            </button>
          </div>
          {!onOpenTablePicker && canAssign && showTableInput && (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                if (Number.isInteger(parsedTable) && parsedTable > 0) {
                  onAssign(m.id, parsedTable);
                  setTable("");
                  setShowTableInput(false);
                }
              }}
              className="flex gap-1.5"
            >
              <input
                type="number"
                min={1}
                step={1}
                placeholder="Nº"
                value={table}
                onChange={(e) => setTable(e.target.value)}
                className="w-16 h-7 px-2 text-xs font-mono rounded border border-[var(--border-strong)] bg-[var(--bg-canvas)] focus:outline-none"
              />
              <button type="submit" disabled={!Number.isInteger(parsedTable) || parsedTable <= 0} className="btn btn-wine flex-1 h-7 text-xs">
                Atribuir
              </button>
            </form>
          )}
        </div>
      )}

      {!ready && !bye && (
        <div className="px-2.5 py-1.5 border-t border-[var(--border-subtle)] text-[9px] font-mono uppercase tracking-wider text-[var(--text-muted)]">
          Aguarda apuramento
        </div>
      )}
    </div>
  );
}

function Slot({ name, score, win, lose, blank }: { name: string; score: number | null; win: boolean; lose: boolean; blank: boolean }) {
  return (
    <div className={`team-slot ${win ? "is-winner" : ""} ${lose ? "is-loser" : ""}`}>
      <span className={`text-xs truncate ${win ? "font-bold" : "font-medium"} ${blank ? "italic text-[var(--text-muted)]" : ""}`} title={name}>
        {name}
      </span>
      <span className="font-mono text-sm tabular-nums shrink-0 font-black" style={{ color: win ? "var(--felt)" : "var(--text-muted)" }}>
        {score ?? "-"}
      </span>
    </div>
  );
}
