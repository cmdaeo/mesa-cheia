import { useEffect, useState } from "react";
import { useNavigate } from "react-router-dom";
import {
  Plus,
  ArrowRight,
  Trash2,
  Users,
  Shuffle,
  RefreshCw,
  QrCode,
} from "lucide-react";
import { api, isDesktop } from "../lib/api";
import type { Preset, Tournament } from "../lib/types";
import { toast } from "../lib/toast";
import AppShell from "../components/AppShell";
import { PRODUCT_NAME } from "../lib/branding";
import { getMobileTournament } from "../lib/mobile";

const MODE_LABELS: Record<string, string> = {
  fixed_pairs: "Duplas Fixas",
  random_once: "Duplas Sorteadas",
  rotating: "Individual Rotativo",
};

const STATUS_META: Record<string, { label: string; dot: string; badge: string }> = {
  registration: {
    label: "Inscrições",
    dot: "bg-amber-500",
    badge: "border-amber-500/30 bg-amber-500/10 text-amber-700 dark:text-amber-300",
  },
  running: {
    label: "Em Curso",
    dot: "bg-[#1b6e44] dark:bg-[#4ade80]",
    badge: "border-[#1b6e44]/30 bg-[#1b6e44]/10 text-[#1b6e44] dark:text-[#4ade80]",
  },
  finished: {
    label: "Concluído",
    dot: "bg-stone-400",
    badge: "border-[var(--border-subtle)] bg-[var(--bg-subtle)] text-[var(--text-secondary)]",
  },
  aborted: {
    label: "Cancelado",
    dot: "bg-stone-400",
    badge: "border-[var(--border-subtle)] bg-[var(--bg-subtle)] text-[var(--text-muted)]",
  },
};

function ModeIcon({ mode }: { mode: string }) {
  if (mode === "random_once") return <Shuffle size={15} />;
  if (mode === "rotating") return <RefreshCw size={15} />;
  return <Users size={15} />;
}

function formatDate(ts: number) {
  return new Date(ts * 1000).toLocaleDateString("pt-PT", {
    day: "2-digit",
    month: "short",
    year: "numeric",
  });
}

export default function Home() {
  const [presets, setPresets] = useState<Preset[]>([]);
  const [tournaments, setTournaments] = useState<Tournament[]>([]);
  const navigate = useNavigate();

  async function refresh() {
    try {
      const [ps, ts] = await Promise.all([
        api.listPresets(),
        api.listTournaments(),
      ]);
      setPresets(ps);
      setTournaments(ts);
    } catch (e) {
      toast.error(String(e));
    }
  }

  useEffect(() => {
    refresh();
  }, []);

  if (!isDesktop && getMobileTournament() === null) {
    return (
      <div className="min-h-screen flex items-center justify-center p-6">
        <div className="surface-card rounded-lg p-8 max-w-sm w-full text-center">
          <div className="w-12 h-12 rounded-lg surface-subtle flex items-center justify-center mx-auto mb-4 text-[var(--brand-wine)]">
            <QrCode size={24} />
          </div>
          <h1 className="text-lg font-bold mb-1">{PRODUCT_NAME}</h1>
          <p className="text-xs text-[var(--text-secondary)] leading-relaxed">
            Lê o código QR apresentado no computador principal para acederes diretamente ao torneio em curso.
          </p>
        </div>
      </div>
    );
  }

  function open(t: Tournament) {
    navigate(
      t.status === "registration"
        ? `/registration/${t.id}`
        : `/tournament/${t.id}`
    );
  }

  async function onDelete(t: Tournament) {
    if (!window.confirm(`Apagar o torneio "${t.name}" permanentemente?`)) return;
    try {
      await api.deleteTournament(t.id);
      toast.success("Torneio removido");
      refresh();
    } catch (e) {
      toast.error(String(e));
    }
  }

  const running = tournaments.filter((t) => t.status === "running");
  const registration = tournaments.filter((t) => t.status === "registration");
  const finished = tournaments.filter(
    (t) => t.status === "finished" || t.status === "aborted"
  );

  return (
    <AppShell>
      {/* Topo Operacional */}
      <div className="flex flex-col sm:flex-row sm:items-end justify-between gap-4 pb-6 mb-6 border-b border-[var(--border-subtle)]">
        <div>
          <div className="text-[11px] font-mono uppercase tracking-widest text-[var(--text-muted)] mb-1">
            Painel de Torneios
          </div>
          <h1 className="text-2xl sm:text-3xl font-bold tracking-tight">
            {PRODUCT_NAME}
          </h1>
        </div>

        <div className="flex items-center gap-2">
          {running.length > 0 && (
            <button
              onClick={() => open(running[0])}
              className="h-10 px-4 rounded-md surface-card hover:bg-[var(--bg-subtle)] text-xs font-semibold flex items-center gap-2 transition"
            >
              <span className="w-2 h-2 rounded-full bg-[#1b6e44] dark:bg-[#4ade80]" />
              <span>Abrir: {running[0].name}</span>
              <ArrowRight size={14} />
            </button>
          )}
          {isDesktop && (
            <button
              onClick={() => navigate("/new-tournament")}
              className="h-10 px-4 rounded-md bg-[var(--brand-wine)] hover:opacity-90 text-white text-xs font-semibold flex items-center gap-2 transition"
            >
              <Plus size={16} />
              <span>Novo Torneio</span>
            </button>
          )}
        </div>
      </div>

      {tournaments.length === 0 ? (
        <div className="surface-card rounded-lg p-12 text-center">
          <p className="text-sm font-semibold mb-1">Sem torneios registados</p>
          <p className="text-xs text-[var(--text-secondary)] mb-5">
            Cria uma nova sessão para inscrever jogadores ou duplas e sortear as mesas.
          </p>
          {isDesktop && (
            <button
              onClick={() => navigate("/new-tournament")}
              className="h-9 px-4 rounded-md bg-[var(--text-primary)] text-[var(--bg-surface)] text-xs font-semibold inline-flex items-center gap-2"
            >
              <Plus size={14} />
              Criar Primeiro Torneio
            </button>
          )}
        </div>
      ) : (
        <div className="space-y-8">
          {running.length > 0 && (
            <TournamentSection
              title="Em Curso"
              count={running.length}
              items={running}
              presets={presets}
              onOpen={open}
              onDelete={onDelete}
            />
          )}
          {registration.length > 0 && (
            <TournamentSection
              title="Inscrições Abertas"
              count={registration.length}
              items={registration}
              presets={presets}
              onOpen={open}
              onDelete={onDelete}
            />
          )}
          {finished.length > 0 && (
            <TournamentSection
              title="Arquivo / Terminados"
              count={finished.length}
              items={finished}
              presets={presets}
              onOpen={open}
              onDelete={onDelete}
            />
          )}
        </div>
      )}
    </AppShell>
  );
}

function TournamentSection({
  title,
  count,
  items,
  presets,
  onOpen,
  onDelete,
}: {
  title: string;
  count: number;
  items: Tournament[];
  presets: Preset[];
  onOpen: (t: Tournament) => void;
  onDelete: (t: Tournament) => void;
}) {
  return (
    <section>
      <div className="flex items-center justify-between mb-2.5">
        <h2 className="text-xs font-mono uppercase tracking-wider text-[var(--text-secondary)] font-semibold">
          {title}
        </h2>
        <span className="text-xs font-mono text-[var(--text-muted)]">
          {count}
        </span>
      </div>

      <div className="surface-card rounded-lg divide-y divide-[var(--border-subtle)] overflow-hidden">
        {items.map((t) => {
          const status = STATUS_META[t.status] ?? STATUS_META.finished;
          const preset = presets.find((p) => p.id === t.preset_id);
          return (
            <div
              key={t.id}
              className="flex items-center justify-between gap-4 px-4 py-3 hover:bg-[var(--bg-subtle)]/50 transition"
            >
              <button
                onClick={() => onOpen(t)}
                className="flex-1 flex items-center gap-3.5 text-left min-w-0"
              >
                <div className="w-8 h-8 rounded-md surface-subtle flex items-center justify-center text-[var(--text-secondary)] shrink-0">
                  <ModeIcon mode={t.mode} />
                </div>

                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2.5">
                    <span className="text-sm font-semibold truncate">
                      {t.name}
                    </span>
                    <span
                      className={`text-[10px] font-mono uppercase px-2 py-0.5 rounded border ${status.badge} shrink-0`}
                    >
                      {status.label}
                    </span>
                  </div>
                  <div className="text-xs text-[var(--text-muted)] font-mono mt-0.5">
                    {preset?.name ?? MODE_LABELS[t.mode] ?? t.mode} ·{" "}
                    {formatDate(t.created_at)}
                  </div>
                </div>
              </button>

              <div className="flex items-center gap-1 shrink-0">
                <button
                  onClick={() => onOpen(t)}
                  className="h-8 px-3 rounded text-xs font-medium text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)] transition flex items-center gap-1"
                >
                  <span>Abrir</span>
                  <ArrowRight size={13} />
                </button>
                <button
                  onClick={() => onDelete(t)}
                  className="w-8 h-8 rounded flex items-center justify-center text-[var(--text-muted)] hover:text-red-600 hover:bg-red-500/10 transition"
                  title="Apagar torneio"
                >
                  <Trash2 size={14} />
                </button>
              </div>
            </div>
          );
        })}
      </div>
    </section>
  );
}