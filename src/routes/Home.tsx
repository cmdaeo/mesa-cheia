import { useEffect, useMemo, useState } from "react";
import { useNavigate } from "react-router-dom";
import {
  Plus,
  ArrowRight,
  Trash2,
  QrCode,
  ClipboardList,
  Search,
  Radio,
  Trophy,
  Users,
} from "lucide-react";
import { api, isDesktop } from "../lib/api";
import type { Preset, Tournament } from "../lib/types";
import { toast } from "../lib/toast";
import AppShell from "../components/AppShell";
import { PRODUCT_NAME } from "../lib/branding";
import { getMobileTournament } from "../lib/mobile";
import { formatDate, modeMeta } from "../lib/domain";

const STATUS_META: Record<string, { label: string; hue: string }> = {
  registration: { label: "Inscrições", hue: "var(--brass)" },
  running: { label: "Em curso", hue: "var(--felt)" },
  finished: { label: "Concluído", hue: "var(--text-muted)" },
  aborted: { label: "Cancelado", hue: "var(--clay)" },
};

type SortKey = "recent" | "name" | "status";

export default function Home() {
  const [presets, setPresets] = useState<Preset[]>([]);
  const [tournaments, setTournaments] = useState<Tournament[]>([]);
  const [query, setQuery] = useState("");
  const [modeFilter, setModeFilter] = useState("all");
  const [statusFilter, setStatusFilter] = useState("all");
  const [sort, setSort] = useState<SortKey>("recent");
  const navigate = useNavigate();

  async function refresh() {
    try {
      const [ps, ts] = await Promise.all([api.listPresets(), api.listTournaments()]);
      setPresets(ps);
      setTournaments(ts);
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    }
  }

  useEffect(() => {
    refresh();
    const id = window.setInterval(refresh, 8000);
    return () => clearInterval(id);
  }, []);

  const visible = useMemo(() => {
    const q = query.trim().toLowerCase();
    let list = tournaments.filter((t) => {
      if (modeFilter !== "all" && t.mode !== modeFilter) return false;
      if (statusFilter !== "all" && t.status !== statusFilter) return false;
      if (!q) return true;
      return (
        t.name.toLowerCase().includes(q) ||
        modeMeta(t.mode).label.toLowerCase().includes(q)
      );
    });
    list = [...list].sort((a, b) => {
      if (sort === "name") return a.name.localeCompare(b.name, "pt");
      if (sort === "status") return a.status.localeCompare(b.status) || b.created_at - a.created_at;
      return b.created_at - a.created_at;
    });
    return list;
  }, [tournaments, query, modeFilter, statusFilter, sort]);

  const stats = useMemo(() => {
    const running = tournaments.filter((t) => t.status === "running").length;
    const registration = tournaments.filter((t) => t.status === "registration").length;
    const finished = tournaments.filter((t) => t.status === "finished").length;
    return { running, registration, finished, total: tournaments.length };
  }, [tournaments]);

  if (!isDesktop && getMobileTournament() === null) {
    return (
      <div className="min-h-screen felt-field grain relative flex items-center justify-center p-6">
        <div className="surface-overlay rounded-2xl p-8 max-w-sm w-full text-center animate-rise relative z-10">
          <div
            className="w-14 h-14 rounded-xl flex items-center justify-center mx-auto mb-4"
            style={{ background: "color-mix(in oklab, var(--wine) 16%, transparent)", color: "var(--wine)" }}
          >
            <QrCode size={26} />
          </div>
          <h1 className="text-xl font-black mb-1 tracking-tight">{PRODUCT_NAME}</h1>
          <p className="text-xs text-[var(--text-secondary)] leading-relaxed">
            Lê o código QR apresentado no computador principal para entrares diretamente
            no torneio em curso.
          </p>
        </div>
      </div>
    );
  }

  const open = (t: Tournament) =>
    navigate(t.status === "registration" ? `/registration/${t.id}` : `/tournament/${t.id}`);

  async function onDelete(t: Tournament) {
    if (
      !window.confirm(
        `Apagar "${t.name}" permanentemente?\n\nJogos, equipas e histórico serão removidos. Esta ação não pode ser desfeita.`
      )
    )
      return;
    const snapshot = tournaments;
    setTournaments((list) => list.filter((x) => x.id !== t.id));
    try {
      await api.deleteTournament(t.id);
      toast.success("Torneio removido");
      refresh();
    } catch (e) {
      setTournaments(snapshot);
      toast.error(e instanceof Error ? e.message : String(e));
    }
  }

  const running = tournaments.find((t) => t.status === "running");

  return (
    <AppShell>
      <section className="relative overflow-hidden rounded-2xl mesh-hero grain border border-[var(--border-subtle)] p-6 sm:p-8 mb-6">
        <div className="relative z-10 flex flex-col lg:flex-row lg:items-end justify-between gap-6">
          <div className="min-w-0">
            <div className="text-[10px] font-mono uppercase tracking-[0.24em] text-[var(--text-muted)] mb-2">
              Gestão de torneios presenciais
            </div>
            <h1 className="text-3xl sm:text-5xl font-black tracking-tighter leading-none mb-3">
              {PRODUCT_NAME}
            </h1>
            <p className="text-sm text-[var(--text-secondary)] max-w-md leading-relaxed">
              Sueca em duplas, futebol de eliminatória e ligas de pontos corridos -
              mesas, resultados e ecrã grande, tudo na mesma rede.
            </p>
            <div className="flex flex-wrap gap-2 mt-4">
              <Stat icon={<Radio size={12} />} label="Em curso" value={stats.running} hue="var(--felt)" />
              <Stat icon={<Users size={12} />} label="Inscrições" value={stats.registration} hue="var(--brass)" />
              <Stat icon={<Trophy size={12} />} label="Concluídos" value={stats.finished} hue="var(--azure)" />
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2 shrink-0">
            {running && (
              <button onClick={() => open(running)} className="btn btn-go h-10 px-4">
                <span className="w-2 h-2 rounded-full bg-white animate-live" />
                Abrir {running.name}
                <ArrowRight size={14} />
              </button>
            )}
            {isDesktop && (
              <>
                <button onClick={() => navigate("/audit")} className="btn h-10 px-4">
                  <ClipboardList size={14} /> Auditoria
                </button>
                <button onClick={() => navigate("/new-tournament")} className="btn btn-wine h-10 px-4">
                  <Plus size={16} /> Novo torneio
                </button>
              </>
            )}
          </div>
        </div>
      </section>

      <div className="flex flex-wrap items-center gap-2 mb-4">
        <div className="relative flex-1 min-w-[200px]">
          <Search
            size={14}
            className="absolute left-3 top-1/2 -translate-y-1/2 text-[var(--text-muted)] pointer-events-none"
          />
          <input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Procurar torneio…"
            className="field pl-9"
          />
        </div>
        <select value={modeFilter} onChange={(e) => setModeFilter(e.target.value)} className="field w-auto">
          <option value="all">Todos os formatos</option>
          {[...new Set(tournaments.map((t) => t.mode))].map((m) => (
            <option key={m} value={m}>
              {modeMeta(m).label}
            </option>
          ))}
        </select>
        <select value={statusFilter} onChange={(e) => setStatusFilter(e.target.value)} className="field w-auto">
          <option value="all">Todos os estados</option>
          <option value="registration">Inscrições</option>
          <option value="running">Em curso</option>
          <option value="finished">Concluídos</option>
        </select>
        <select value={sort} onChange={(e) => setSort(e.target.value as SortKey)} className="field w-auto">
          <option value="recent">Mais recentes</option>
          <option value="name">Nome A-Z</option>
          <option value="status">Por estado</option>
        </select>
      </div>

      {visible.length === 0 ? (
        <div className="surface-card rounded-xl p-14 text-center">
          <p className="text-sm font-bold mb-1">
            {tournaments.length === 0 ? "Sem torneios registados" : "Nada corresponde ao filtro"}
          </p>
          <p className="text-xs text-[var(--text-secondary)] mb-5">
            {tournaments.length === 0
              ? "Cria a primeira sessão para inscrever equipas e sortear as mesas."
              : "Ajusta a pesquisa ou limpa os filtros."}
          </p>
          {isDesktop && tournaments.length === 0 && (
            <button onClick={() => navigate("/new-tournament")} className="btn btn-solid">
              <Plus size={14} /> Criar primeiro torneio
            </button>
          )}
        </div>
      ) : (
        <div className="surface-card rounded-xl divide-y divide-[var(--border-subtle)] overflow-hidden">
          {visible.map((t, i) => {
            const meta = modeMeta(t.mode);
            const st = STATUS_META[t.status] ?? STATUS_META.finished;
            const preset = presets.find((p) => p.id === t.preset_id);
            return (
              <div
                key={t.id}
                className="flex items-center gap-3 px-4 py-3 hover:bg-[var(--bg-subtle)] transition animate-rise"
                style={{ animationDelay: `${Math.min(i, 8) * 28}ms` }}
              >
                <button onClick={() => open(t)} className="flex-1 flex items-center gap-3.5 text-left min-w-0">
                  <div
                    className="w-10 h-10 rounded-lg flex items-center justify-center text-base shrink-0"
                    style={{
                      background: `color-mix(in oklab, ${meta.hue} 14%, transparent)`,
                      border: `1px solid color-mix(in oklab, ${meta.hue} 30%, transparent)`,
                    }}
                  >
                    {meta.glyph}
                  </div>
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2 flex-wrap">
                      <span className="text-sm font-bold truncate">{t.name}</span>
                      <span className="chip" style={{ color: st.hue }}>
                        {t.status === "running" && (
                          <span className="w-1.5 h-1.5 rounded-full bg-current animate-live" />
                        )}
                        {st.label}
                      </span>
                    </div>
                    <div className="text-[11px] text-[var(--text-muted)] font-mono mt-0.5 truncate">
                      {preset?.name ?? meta.label} · {formatDate(t.created_at)}
                    </div>
                  </div>
                </button>
                <div className="flex items-center gap-1 shrink-0">
                  <button onClick={() => open(t)} className="btn h-8 px-2.5">
                    Abrir <ArrowRight size={13} />
                  </button>
                  {isDesktop && (
                    <button
                      onClick={() => onDelete(t)}
                      className="w-8 h-8 rounded-md flex items-center justify-center text-[var(--text-muted)] hover:text-[var(--clay)] hover:bg-[color-mix(in_oklab,var(--clay)_12%,transparent)] transition"
                      title="Apagar torneio"
                    >
                      <Trash2 size={14} />
                    </button>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      )}
    </AppShell>
  );
}

function Stat({
  icon,
  label,
  value,
  hue,
}: {
  icon: React.ReactNode;
  label: string;
  value: number;
  hue: string;
}) {
  return (
    <div
      className="flex items-center gap-2 px-3 py-1.5 rounded-lg"
      style={{
        background: `color-mix(in oklab, ${hue} 12%, var(--bg-surface))`,
        border: `1px solid color-mix(in oklab, ${hue} 26%, transparent)`,
      }}
    >
      <span style={{ color: hue }}>{icon}</span>
      <span className="font-mono text-lg font-black tabular-nums" style={{ color: hue }}>
        {value}
      </span>
      <span className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-secondary)]">
        {label}
      </span>
    </div>
  );
}