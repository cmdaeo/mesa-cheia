import { useEffect, useState } from "react";
import { useNavigate } from "react-router-dom";
import { Users, Shuffle, RefreshCw, ArrowRight } from "lucide-react";
import { api } from "../lib/api";
import type { Preset } from "../lib/types";
import { toast } from "../lib/toast";
import AppShell from "../components/AppShell";

function PresetIcon({ mode }: { mode: string }) {
  if (mode === "random_once") return <Shuffle size={20} />;
  if (mode === "rotating") return <RefreshCw size={20} />;
  return <Users size={20} />;
}

export default function NewTournament() {
  const [presets, setPresets] = useState<Preset[]>([]);
  const [loading, setLoading] = useState(true);
  const navigate = useNavigate();

  useEffect(() => {
    api
      .listPresets()
      .then(setPresets)
      .catch((e) => toast.error(String(e)))
      .finally(() => setLoading(false));
  }, []);

  return (
    <AppShell
      title="Novo Torneio"
      subtitle="Seleciona a modalidade e formato de emparelhamento"
      showBack
    >
      {loading ? (
        <div className="surface-card rounded-lg p-12 text-center text-xs font-mono text-[var(--text-muted)]">
          A carregar formatos…
        </div>
      ) : (
        <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
          {presets.map((p) => (
            <button
              key={p.id}
              onClick={() => navigate(`/new-tournament/${p.id}`)}
              className="text-left p-5 rounded-lg surface-card hover:border-[var(--brand-wine)] transition flex flex-col justify-between min-h-[180px] group"
            >
              <div>
                <div className="flex items-center justify-between gap-2 mb-4">
                  <div className="w-9 h-9 rounded-md surface-subtle flex items-center justify-center text-[var(--brand-wine)]">
                    <PresetIcon mode={p.mode} />
                  </div>
                  <span className="text-[10px] font-mono uppercase tracking-wider px-2 py-0.5 rounded surface-subtle text-[var(--text-secondary)]">
                    {p.registration === "pairs" ? "Inscrição por Duplas" : "Inscrição Individual"}
                  </span>
                </div>

                <h2 className="text-base font-bold mb-1.5 group-hover:text-[var(--brand-wine)] transition">
                  {p.name}
                </h2>
                <p className="text-xs text-[var(--text-secondary)] leading-relaxed">
                  {p.description}
                </p>
              </div>

              <div className="pt-4 mt-4 border-t border-[var(--border-subtle)] flex items-center justify-between text-xs font-semibold text-[var(--text-secondary)] group-hover:text-[var(--text-primary)]">
                <span>Configurar</span>
                <ArrowRight size={14} />
              </div>
            </button>
          ))}
        </div>
      )}
    </AppShell>
  );
}