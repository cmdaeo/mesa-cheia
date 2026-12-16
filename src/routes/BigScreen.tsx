import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";
import { Maximize2, Minimize2, X, Clock, Trophy, RotateCcw, Sun, Moon, Sparkles, Eye, Table2 } from "lucide-react";
import { api, isDesktop } from "../lib/api";
import {
  getTournamentConfig,
  parseMatchSets,
  type Match,
  type Player,
  type TeamView,
  type Tournament as T,
} from "../lib/types";
import {
  eliminatedTeams, formatClock, formatElapsed, groupByRound, isBracket, isBye, isLeague,
  knockoutChampion, modeMeta, roundName, roundsOf, sortPlayers, sortTeams, standingsValue, teamLabel,
} from "../lib/domain";
import { rulerLabel, victoryLabel } from "../lib/scoring";
import { progressOf } from "../lib/playbook";
import ConnectionIndicator from "../components/ConnectionIndicator";

interface Dock {
  scale: number; columns: number; rotate: number;
  clock: boolean; standings: boolean; spotlight: boolean; grain: boolean; dark: boolean;
}
const DEFAULTS: Dock = { scale: 1, columns: 2, rotate: 0, clock: true, standings: true, spotlight: true, grain: true, dark: false };
const KEY = "mc.bigscreen.dock";
const loadDock = (): Dock => {
  try {
    const r = localStorage.getItem(KEY);
    if (r) return { ...DEFAULTS, ...(JSON.parse(r) as Partial<Dock>) };
  } catch { /* ignora */ }
  return DEFAULTS;
};

export default function BigScreen() {
  const { id } = useParams();
  const navigate = useNavigate();
  const tid = Number(id);
  const [t, setT] = useState<T | null>(null);
  const [matches, setMatches] = useState<Match[]>([]);
  const [teams, setTeams] = useState<TeamView[]>([]);
  const [players, setPlayers] = useState<Player[]>([]);
  const [tableNames, setTableNames] = useState<Record<number, string>>({});
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [fs, setFs] = useState(false);
  const [now, setNow] = useState(() => Date.now());
  const [page, setPage] = useState(0);
  const [dock, setDock] = useState<Dock>(loadDock);
  const [dockOpen, setDockOpen] = useState(true);
  const dockRef = useRef<HTMLDivElement>(null);
  const hideTimer = useRef<number | null>(null);
  const draggingRef = useRef(false);
  const set = <K extends keyof Dock>(k: K, v: Dock[K]) => setDock((d) => ({ ...d, [k]: v }));

  useEffect(() => { localStorage.setItem(KEY, JSON.stringify(dock)); }, [dock]);
  useEffect(() => {
    const h = window.setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(h);
  }, []);

  useEffect(() => {
    const clearHide = () => {
      if (hideTimer.current !== null) {
        window.clearTimeout(hideTimer.current);
        hideTimer.current = null;
      }
    };
    const scheduleHide = (delay = 500) => {
      if (draggingRef.current || hideTimer.current !== null) return;
      hideTimer.current = window.setTimeout(() => {
        hideTimer.current = null;
        if (!draggingRef.current) setDockOpen(false);
      }, delay);
    };

    // Peek inicial de 2.5s ao abrir o ecrã
    scheduleHide(2500);

    const onMouseMove = (e: MouseEvent) => {
      const rect = dockRef.current?.getBoundingClientRect();
      const inDock = rect ? e.clientY >= rect.top - 16 : false;
      const nearBottom = window.innerHeight - e.clientY <= 80;

      if (nearBottom || inDock || draggingRef.current) {
        clearHide();
        setDockOpen(true);
      } else {
        scheduleHide(500);
      }
    };

    const onMouseLeave = () => scheduleHide(450);
    const onPointerUp = () => { draggingRef.current = false; };

    window.addEventListener("mousemove", onMouseMove, { passive: true });
    window.addEventListener("pointerup", onPointerUp);
    document.documentElement.addEventListener("mouseleave", onMouseLeave);
    return () => {
      clearHide();
      window.removeEventListener("mousemove", onMouseMove);
      window.removeEventListener("pointerup", onPointerUp);
      document.documentElement.removeEventListener("mouseleave", onMouseLeave);
    };
  }, []);

  const refresh = useCallback(async () => {
    try {
      const [tt, ms, ts, ps, dash] = await Promise.all([
        api.getTournament(tid),
        api.listMatches(tid),
        api.listTeams(tid),
        api.listPlayers(tid),
        api.tvDashboard(tid).catch(() => null),
      ]);
      setT(tt);
      setMatches(ms);
      setTeams(ts);
      setPlayers(ps);
      if (dash) {
        const names: Record<number, string> = {};
        for (const v of [...dash.active_matches, ...dash.up_next]) {
          if (v.table_name) names[v.match_id] = v.table_name;
        }
        setTableNames(names);
      }
      setError(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }, [tid]);

  useEffect(() => { if (Number.isFinite(tid) && tid > 0) refresh(); }, [tid, refresh]);

  useEffect(() => {
    if (!Number.isFinite(tid) || tid <= 0) return;
    if (isDesktop) {
      const h = window.setInterval(refresh, 2000);
      return () => clearInterval(h);
    }
    let ws: WebSocket | null = null, closed = false, retry = 1000;
    const url = `${window.location.protocol === "https:" ? "wss:" : "ws:"}//${window.location.host}/api/ws`;
    const connect = () => {
      if (closed) return;
      ws = new WebSocket(url);
      ws.onmessage = (ev) => {
        try {
          const m = JSON.parse(ev.data);
          if (m?.type === "refresh" && (m.tournament_id === tid || m.tournament_id == null)) refresh();
        } catch { /* ignora */ }
      };
      ws.onclose = () => { if (!closed) { window.setTimeout(connect, retry); retry = Math.min(retry * 2, 15000); } };
      ws.onerror = () => {};
    };
    connect();
    return () => { closed = true; ws?.close(); };
  }, [tid, refresh]);

  useEffect(() => {
    const on = () => setFs(!!document.fullscreenElement);
    document.addEventListener("fullscreenchange", on);
    return () => document.removeEventListener("fullscreenchange", on);
  }, []);

  const mode = t?.mode ?? "fixed_pairs";
  const meta = modeMeta(mode);
  const cfg = getTournamentConfig(t);
  const s = cfg.scoring;
  const bracket = isBracket(mode);
  const league = isLeague(mode);
  const individual = mode === "rotating";
  const byPoints = league || s.victory === "points";

  const byRound = useMemo(() => groupByRound(matches), [matches]);
  const rounds = useMemo(() => roundsOf(matches), [matches]);
  const current = useMemo(
    () => rounds.find((r) => byRound[r].some((m) => m.status !== "finished")) ?? rounds[rounds.length - 1] ?? 0,
    [rounds, byRound]
  );
  const cur = byRound[current] ?? [];
  const byId = useMemo(() => new Map(teams.map((x) => [x.id, x])), [teams]);
  const rankedTeams = useMemo(() => sortTeams(teams, mode, s, t?.tiebreakers, matches), [teams, mode, s, t?.tiebreakers, matches]);
  const rankedPlayers = useMemo(() => sortPlayers(players, s), [players, s]);
  const playing = cur.filter((m) => m.status === "playing");
  const pending = cur.filter((m) => m.status === "pending");
  const done = cur.filter((m) => m.status === "finished").length;
  const champId = bracket ? knockoutChampion(matches) : null;
  const out = bracket ? eliminatedTeams(matches) : new Set<number>();
  const finished = t?.status === "finished";

  const raceTarget = !bracket && !league && s.victory !== "rounds";

  const champName = (() => {
    if (champId) return teamLabel(byId.get(champId), champId);
    if (raceTarget) {
      if (individual) {
        const p = rankedPlayers.find((x) => progressOf(s, x) >= s.target_wins);
        if (p) return p.name;
      } else {
        const x = rankedTeams.find((v) => progressOf(s, v) >= s.target_wins);
        if (x) return teamLabel(x);
      }
    }
    if (!finished) return null;
    return individual ? rankedPlayers[0]?.name ?? null : rankedTeams[0] ? teamLabel(rankedTeams[0]) : null;
  })();

  const perPage = Math.max(1, dock.columns * 2);
  const pages = Math.max(1, Math.ceil(playing.length / perPage));
  useEffect(() => { if (page >= pages) setPage(0); }, [pages, page]);
  useEffect(() => {
    if (dock.rotate <= 0 || pages <= 1) return;
    const h = window.setInterval(() => setPage((p) => (p + 1) % pages), dock.rotate * 1000);
    return () => clearInterval(h);
  }, [dock.rotate, pages]);
  const shown = playing.slice(page * perPage, page * perPage + perPage);

  const tableLabel = (m: Match) =>
    m.table_name?.trim() ||
    tableNames[m.id] ||
    (m.table_no > 0 ? `MESA ${String(m.table_no).padStart(2, "0")}` : "SEM MESA");

  async function toggleFs() {
    try {
      if (!document.fullscreenElement) await document.documentElement.requestFullscreen();
      else await document.exitFullscreen();
    } catch { /* ignora */ }
  }
  async function close() {
    if (isDesktop) {
      try {
        const { getCurrentWindow } = await import("@tauri-apps/api/window");
        await getCurrentWindow().close();
        return;
      } catch { /* ignora */ }
    }
    navigate(`/tournament/${tid}`);
  }

  const Controls = (
    <div className="fixed top-3 right-3 z-50 flex gap-1.5 opacity-35 hover:opacity-100 transition">
      <button onClick={toggleFs} className="w-9 h-9 rounded-lg surface-card grid place-items-center" title="Ecrã inteiro">
        {fs ? <Minimize2 size={15} /> : <Maximize2 size={15} />}
      </button>
      <button onClick={close} className="w-9 h-9 rounded-lg surface-card grid place-items-center" title="Fechar">
        <X size={15} />
      </button>
    </div>
  );

  if (loading) {
    return (
      <div className={`${dock.dark ? "dark" : ""} min-h-screen felt-field grid place-items-center`}>
        {Controls}
        <p className="font-mono text-sm uppercase tracking-[0.3em] text-[var(--text-muted)]">A carregar painel…</p>
      </div>
    );
  }
  if (error || !t) {
    return (
      <div className={`${dock.dark ? "dark" : ""} min-h-screen felt-field grid place-items-center p-8`}>
        {Controls}
        <div className="surface-overlay rounded-xl p-8 text-center max-w-md">
          <h1 className="text-lg font-bold mb-2">Painel indisponível</h1>
          <p className="text-xs text-[var(--text-secondary)] mb-6">{error}</p>
          <Link to="/" className="btn btn-solid">Voltar ao início</Link>
        </div>
      </div>
    );
  }

  return (
    <div className={`${dock.dark ? "dark" : ""} min-h-screen`}>
      <div className={`min-h-screen felt-field relative flex flex-col ${dock.grain ? "grain" : ""}`}>
        <div
          className="pointer-events-none absolute -top-40 -left-32 w-[560px] h-[560px] rounded-full animate-drift"
          style={{ background: `radial-gradient(circle, color-mix(in oklab, ${meta.hue} 30%, transparent), transparent 65%)` }}
        />
        {Controls}
        <ConnectionIndicator />

        <div className="relative z-10 flex flex-col min-h-screen" style={{ fontSize: `${dock.scale}rem` }}>
          <header className="px-[1.6em] py-[1em] border-b border-[var(--border-subtle)] flex items-center justify-between gap-6">
            <div className="min-w-0">
              <div className="flex items-center gap-2 mb-1 flex-wrap">
                <span className="chip" style={{ color: meta.hue }}>{meta.glyph} {meta.label}</span>
                <span className="chip" style={{ color: "var(--text-secondary)" }}>
                  {bracket ? roundName(current, rounds.length) : `Ronda ${String(current).padStart(2, "0")}`}
                </span>
                <span className="chip" style={{ color: "var(--brass)" }}>{rulerLabel(s)}</span>
              </div>
              <h1 className="text-[2.4em] font-black tracking-tighter truncate leading-none">{t.name}</h1>
              <div className="flex items-center gap-3 text-[0.8em] font-mono text-[var(--text-secondary)] mt-1.5 flex-wrap">
                <span>{done}/{cur.length} concluídos</span>
                <span>·</span>
                <span>{playing.length} em jogo</span>
                <span>·</span>
                <span>{victoryLabel(s, mode)}</span>
              </div>
            </div>
            {dock.clock && (
              <div className="font-mono text-[3em] font-black tabular-nums tracking-tighter shrink-0 leading-none">
                {formatClock(new Date(now))}
              </div>
            )}
          </header>

          {champName && (
            <div
              className="mx-[1.6em] mt-[1em] p-[1.2em] rounded-xl relative overflow-hidden flex items-center justify-between gap-5"
              style={{ border: "2px solid var(--brass)", background: "color-mix(in oklab, var(--brass) 14%, transparent)" }}
            >
              <div className="absolute inset-0 champion-sheen pointer-events-none" />
              <div className="flex items-center gap-4 relative z-10 min-w-0">
                <Trophy className="w-[2.6em] h-[2.6em] shrink-0" style={{ color: "var(--brass)" }} />
                <div className="min-w-0">
                  <div className="text-[0.7em] font-mono uppercase tracking-[0.25em] font-bold" style={{ color: "var(--brass)" }}>
                    {bracket ? "Campeão" : "Vencedor"}
                  </div>
                  <div className="text-[2em] font-black truncate leading-tight">{champName}</div>
                </div>
              </div>
              <div className="font-mono text-[1.3em] font-black relative z-10 shrink-0" style={{ color: "var(--brass)" }}>
                {bracket ? "FINAL" : victoryLabel(s, mode).toUpperCase()}
              </div>
            </div>
          )}

          <div className={`flex-1 grid gap-[1.2em] p-[1.6em] min-h-0 ${dock.standings ? "xl:grid-cols-[1fr_25em]" : "grid-cols-1"}`}>
            <div className="flex flex-col min-h-0">
              <div className="flex items-center justify-between mb-[0.7em]">
                <h2 className="text-[0.8em] font-mono uppercase tracking-[0.2em] font-bold text-[var(--text-secondary)]">
                  Mesas em jogo · {playing.length}
                </h2>
                {pages > 1 && (
                  <div className="flex items-center gap-1.5">
                    {Array.from({ length: pages }).map((_, i) => (
                      <button
                        key={i}
                        onClick={() => setPage(i)}
                        className="w-2 h-2 rounded-full transition"
                        style={{ background: i === page ? meta.hue : "var(--border-strong)" }}
                        aria-label={`Página ${i + 1}`}
                      />
                    ))}
                  </div>
                )}
              </div>

              {shown.length > 0 ? (
                <div className="grid gap-[0.9em] content-start" style={{ gridTemplateColumns: `repeat(${dock.columns}, minmax(0, 1fr))` }}>
                  {shown.map((m) => {
                    const parsedSets = parseMatchSets(m);
                    return (
                      <div
                        key={m.id}
                        className="surface-card rounded-xl overflow-hidden flex flex-col"
                        style={dock.spotlight ? { boxShadow: "var(--glow)", borderColor: "color-mix(in oklab, var(--felt) 45%, var(--border-subtle))" } : undefined}
                      >
                        <div className="px-[0.9em] py-[0.55em] bg-[var(--text-primary)] text-[var(--bg-surface)] flex items-center justify-between font-mono">
                          <span className="text-[1.05em] font-black tracking-wide flex items-center gap-1.5 uppercase">
                            <Table2 size={14} />{tableLabel(m)}
                          </span>
                          <span className="flex items-center gap-1.5 text-[0.8em] font-bold opacity-90 tabular-nums">
                            <Clock size={13} />{formatElapsed(m.started_at ? now / 1000 - m.started_at : 0)}
                          </span>
                        </div>
                        <div className="p-[1em] divide-y divide-[var(--border-subtle)]">
                          <div className="pb-[0.5em] text-[1.3em] font-bold truncate">
                            {teamLabel(byId.get(m.team_a_id), m.team_a_id)}
                          </div>
                          <div className="pt-[0.5em] text-[1.3em] font-bold truncate">
                            {teamLabel(byId.get(m.team_b_id ?? 0), m.team_b_id)}
                          </div>
                          {parsedSets.length > 0 && (
                            <div className="pt-[0.45em] text-[0.75em] font-mono text-[var(--text-muted)] tabular-nums">
                              Sets: {parsedSets.map(([a, b]) => `${a}-${b}`).join(" · ")}
                            </div>
                          )}
                        </div>
                      </div>
                    );
                  })}
                </div>
              ) : (
                <div className="flex-1 surface-card rounded-xl grid place-items-center p-[3em] text-center">
                  <div>
                    <p className="text-[1.6em] font-black mb-1 tracking-tight">
                      {pending.length > 0
                        ? `${bracket ? roundName(current, rounds.length) : `Ronda ${current}`} pronta a iniciar`
                        : "Sem mesas em jogo de momento"}
                    </p>
                    <p className="text-[0.85em] text-[var(--text-secondary)] font-mono">Aguarda indicação da organização</p>
                  </div>
                </div>
              )}

              {pending.length > 0 && (
                <div className="mt-[1.2em]">
                  <h3 className="text-[0.7em] font-mono uppercase tracking-[0.2em] text-[var(--text-muted)] font-bold mb-[0.6em]">
                    Próximas mesas · {pending.length}
                  </h3>
                  <div className="grid gap-[0.6em]" style={{ gridTemplateColumns: `repeat(${Math.min(3, dock.columns + 1)}, minmax(0,1fr))` }}>
                    {pending.slice(0, 9).map((m) => (
                      <div key={m.id} className="surface-subtle rounded-lg px-[0.8em] py-[0.6em] text-[0.75em]">
                        <div className="font-mono font-bold mb-0.5 uppercase" style={{ color: meta.hue }}>
                          {tableLabel(m)}
                        </div>
                        <div className="font-semibold truncate">
                          {teamLabel(byId.get(m.team_a_id), m.team_a_id)} vs{" "}
                          {isBye(m) ? "Isento" : teamLabel(byId.get(m.team_b_id ?? 0), m.team_b_id)}
                        </div>
                      </div>
                    ))}
                  </div>
                </div>
              )}
            </div>

            {dock.standings && (
              <div className="surface-card rounded-xl flex flex-col overflow-hidden min-h-0">
                <div className="px-[1em] py-[0.7em] border-b border-[var(--border-subtle)] bg-[var(--bg-subtle)] flex items-center justify-between font-mono text-[0.7em] uppercase tracking-[0.2em] font-bold">
                  <span>{individual ? "Individual" : league ? "Classificação" : "Percurso"}</span>
                  <span style={{ color: meta.hue }}>{byPoints ? "Pts" : "Vit"}</span>
                </div>
                <div className="flex-1 overflow-y-auto divide-y divide-[var(--border-subtle)] text-[0.85em]">
                  {individual
                    ? rankedPlayers.map((p, i) => (
                        <div key={p.id} className="flex items-center gap-3 px-[1em] py-[0.6em]">
                          <span className="w-6 font-mono font-bold text-[var(--text-muted)]">{String(i + 1).padStart(2, "0")}</span>
                          <span className="flex-1 min-w-0 truncate font-bold">{p.name}</span>
                          {champName === p.name && <span>🏆</span>}
                          <span className="font-mono font-black tabular-nums" style={{ color: champName === p.name ? "var(--brass)" : "var(--felt)" }}>
                            {standingsValue(p, mode, s)}
                          </span>
                        </div>
                      ))
                    : rankedTeams.map((x, i) => {
                        const champ = bracket ? champId === x.id : champId === x.id || (finished && i === 0 && !!champName);
                        const gone = out.has(x.id) || x.withdrawn;
                        return (
                          <div
                            key={x.id}
                            className="flex items-center gap-3 px-[1em] py-[0.6em]"
                            style={gone && !champ ? { opacity: 0.45 } : undefined}
                          >
                            <span className="w-6 font-mono font-bold text-[var(--text-muted)]">{String(i + 1).padStart(2, "0")}</span>
                            <span className="flex-1 min-w-0 truncate font-bold">{teamLabel(x)}</span>
                            {champ && <span>🏆</span>}
                            <span className="font-mono font-black tabular-nums" style={{ color: champ ? "var(--brass)" : "var(--felt)" }}>
                              {standingsValue(x, mode, s)}
                            </span>
                          </div>
                        );
                      })}
                </div>
              </div>
            )}
          </div>

          <div
            ref={dockRef}
            onPointerDown={() => { draggingRef.current = true; }}
            onFocusCapture={() => {
              if (hideTimer.current !== null) {
                window.clearTimeout(hideTimer.current);
                hideTimer.current = null;
              }
              setDockOpen(true);
            }}
            className={`fixed bottom-0 inset-x-0 z-40 border-t border-[var(--border-subtle)] bg-[color-mix(in_oklab,var(--bg-surface)_92%,transparent)] backdrop-blur-xl px-4 py-2.5 transition-all duration-300 ease-out ${
              dockOpen
                ? "translate-y-0 opacity-100 pointer-events-auto"
                : "translate-y-full opacity-0 pointer-events-none"
            }`}
          >
            <div className="flex items-center gap-4 flex-wrap text-[11px]">
              <Slider label="Escala" value={dock.scale} min={0.7} max={1.7} step={0.05} onChange={(v) => set("scale", v)} fmt={(v) => `${v.toFixed(2)}×`} hue={meta.hue} />
              <Stepper label="Colunas" value={dock.columns} min={1} max={4} onChange={(v) => set("columns", v)} hue={meta.hue} />
              <Slider label="Rotação" value={dock.rotate} min={0} max={30} step={1} onChange={(v) => set("rotate", v)} fmt={(v) => (v === 0 ? "off" : `${v}s`)} hue={meta.hue} />
              <Toggle label="Relógio" on={dock.clock} onClick={() => set("clock", !dock.clock)} icon={<Clock size={11} />} hue={meta.hue} />
              <Toggle label="Tabela" on={dock.standings} onClick={() => set("standings", !dock.standings)} icon={<Eye size={11} />} hue={meta.hue} />
              <Toggle label="Holofote" on={dock.spotlight} onClick={() => set("spotlight", !dock.spotlight)} icon={<Sparkles size={11} />} hue={meta.hue} />
              <Toggle label="Grão" on={dock.grain} onClick={() => set("grain", !dock.grain)} icon={<Sparkles size={11} />} hue={meta.hue} />
              <Toggle label={dock.dark ? "Escuro" : "Claro"} on={dock.dark} onClick={() => set("dark", !dock.dark)} icon={dock.dark ? <Moon size={11} /> : <Sun size={11} />} hue={meta.hue} />
              <button onClick={() => setDock(DEFAULTS)} className="btn h-7 px-2.5 text-[10px] ml-auto">
                <RotateCcw size={11} /> Repor
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

function Slider({ label, value, min, max, step, onChange, fmt, hue }: {
  label: string; value: number; min: number; max: number; step: number;
  onChange: (v: number) => void; fmt: (v: number) => string; hue: string;
}) {
  return (
    <label className="flex items-center gap-2 font-mono uppercase tracking-wider text-[var(--text-secondary)]">
      <span className="text-[9px]">{label}</span>
      <input type="range" min={min} max={max} step={step} value={value} onChange={(e) => onChange(Number(e.target.value))} className="w-20" />
      <span className="tabular-nums font-bold w-10 text-right" style={{ color: hue }}>{fmt(value)}</span>
    </label>
  );
}

function Stepper({ label, value, min, max, onChange, hue }: {
  label: string; value: number; min: number; max: number; onChange: (v: number) => void; hue: string;
}) {
  return (
    <div className="flex items-center gap-1.5 font-mono uppercase tracking-wider text-[var(--text-secondary)]">
      <span className="text-[9px]">{label}</span>
      <div className="flex gap-0.5">
        {Array.from({ length: max - min + 1 }, (_, i) => min + i).map((n) => (
          <button
            key={n}
            onClick={() => onChange(n)}
            className="w-6 h-6 rounded font-bold text-[10px] border transition"
            style={{
              background: n === value ? hue : "var(--bg-subtle)",
              color: n === value ? "#fff" : "var(--text-secondary)",
              borderColor: n === value ? hue : "var(--border-subtle)",
            }}
          >
            {n}
          </button>
        ))}
      </div>
    </div>
  );
}

function Toggle({ label, on, onClick, icon, hue }: { label: string; on: boolean; onClick: () => void; icon: React.ReactNode; hue: string }) {
  return (
    <button
      onClick={onClick}
      aria-pressed={on}
      className="h-7 px-2.5 rounded-md font-mono uppercase tracking-wider text-[10px] font-bold border flex items-center gap-1.5 transition"
      style={{
        background: on ? `color-mix(in oklab, ${hue} 16%, transparent)` : "var(--bg-subtle)",
        color: on ? hue : "var(--text-muted)",
        borderColor: on ? `color-mix(in oklab, ${hue} 36%, transparent)` : "var(--border-subtle)",
      }}
    >
      {icon}{label}
    </button>
  );
}