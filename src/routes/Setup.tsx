import { useEffect, useState } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { Dices, ArrowRight } from "lucide-react";
import { api } from "../lib/api";
import type { Preset } from "../lib/types";
import { toast } from "../lib/toast";
import AppShell from "../components/AppShell";

const QUICK_WINS = [5, 7, 10, 12, 15];

const YEAR_SHORT = () => String(new Date().getFullYear()).slice(-2);
const YEAR_FULL = () => String(new Date().getFullYear());

const RANDOM_NAMES: Array<string> = [
  `SuecaCopa ${YEAR_SHORT()}`,
  "Sueca Champions League",
  `Grand Prix de Aveiro ${YEAR_SHORT()}`,
  `Grand Prix de Nogueira ${YEAR_SHORT()}`,
  `Nogueira Masters ${YEAR_SHORT()}`,
  "Taça dos Campeões de Sueca",
  "Supertaça",
  "Liga Nogueirense da Sueca",
  `Mundial de Sueca ${YEAR_SHORT()}`,
  `Tour de Sueca ${YEAR_FULL()}`,

  "Jogo Fino",
  "Corte Fino",
  "Sueca a Fino",
  "Sueca de Alta Pressão",
  "Bebe Fino, Joga Fino",
  "És Fino na Sueca?",
  "Gostas de Finos ou das Finas?",
  "Mesa pros Finos, Cama pra Finas",

  "Clássico Nogueirense",
  `Troféu Café Nogueirense ${YEAR_SHORT()}`,
  "Masters de Sever",
  "Taça das 4 Riscas",
  "Puxa-Trunfo",
];

function pickRandomName(current: string): string {
  const pool = RANDOM_NAMES.filter((n) => n !== current);
  return pool[Math.floor(Math.random() * pool.length)] ?? RANDOM_NAMES[0];
}

export default function Setup() {
  const { presetId } = useParams();
  const navigate = useNavigate();
  const [preset, setPreset] = useState<Preset | null>(null);
  const [name, setName] = useState(() => pickRandomName(""));
  const [targetWins, setTargetWins] = useState(10);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    api
      .listPresets()
      .then((list) => {
        const found = list.find((p) => p.id === presetId) ?? null;
        setPreset(found);
      })
      .catch((e) => toast.error(String(e)));
  }, [presetId]);

  function randomizeName() {
    setName((prev) => pickRandomName(prev));
  }

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    if (!presetId || !name.trim()) return;
    setBusy(true);
    try {
      const created = await api.createTournament({
        preset_id: presetId,
        name: name.trim(),
        target_wins: targetWins,
      });
      navigate(`/registration/${created.id}`);
    } catch (err) {
      toast.error(String(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <AppShell
      title="Configurar Torneio"
      subtitle={preset?.name}
      showBack
      backTo="/new-tournament"
    >
      <form
        onSubmit={submit}
        className="max-w-lg mx-auto surface-card rounded-lg p-6 space-y-6"
      >
        {preset && (
          <div className="pb-4 border-b border-[var(--border-subtle)] flex items-start justify-between gap-4">
            <div>
              <div className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)] mb-1">
                Formato Selecionado
              </div>
              <div className="text-base font-bold">{preset.name}</div>
              <p className="text-xs text-[var(--text-secondary)] mt-0.5">
                {preset.description}
              </p>
            </div>
            <span className="text-[10px] font-mono uppercase px-2 py-0.5 rounded surface-subtle text-[var(--text-secondary)] shrink-0">
              {preset.registration === "pairs" ? "Duplas" : "Individual"}
            </span>
          </div>
        )}

        {/* Nome do Torneio + Randomizer */}
        <div>
          <div className="flex items-center justify-between mb-2">
            <label className="text-xs font-semibold uppercase tracking-wider text-[var(--text-secondary)]">
              Nome do Torneio
            </label>
            <button
              type="button"
              onClick={randomizeName}
              className="text-xs font-mono text-[var(--brand-wine)] hover:underline flex items-center gap-1"
              title="Gerar outro nome aleatório"
            >
              <Dices size={13} />
              <span>Sortear nome</span>
            </button>
          </div>

          <div className="flex gap-2">
            <input
              type="text"
              autoFocus
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="Ex: Taça do Balcão"
              className="flex-1 h-11 px-3.5 rounded-md border border-[var(--border-strong)] bg-[var(--bg-canvas)] text-sm font-medium focus:outline-none focus:border-[var(--brand-wine)]"
            />
            <button
              type="button"
              onClick={randomizeName}
              className="w-11 h-11 rounded-md surface-subtle hover:bg-[var(--bg-hover)] flex items-center justify-center text-[var(--text-secondary)] hover:text-[var(--text-primary)] transition shrink-0"
              title="Sortear nome"
            >
              <Dices size={18} />
            </button>
          </div>
        </div>

        {/* Objetivo de Vitórias */}
        <div>
          <div className="flex items-center justify-between mb-2">
            <label className="text-xs font-semibold uppercase tracking-wider text-[var(--text-secondary)]">
              Vitórias para Ganhar
            </label>
            <span className="text-xs font-mono font-bold text-[var(--brand-wine)]">
              {targetWins} {targetWins === 1 ? "vitória" : "vitórias"}
            </span>
          </div>

          <div className="flex items-center gap-2 mb-2.5">
            {QUICK_WINS.map((w) => (
              <button
                key={w}
                type="button"
                onClick={() => setTargetWins(w)}
                className={`flex-1 h-9 rounded-md font-mono text-xs font-bold border transition ${
                  targetWins === w
                    ? "bg-[var(--text-primary)] text-[var(--bg-surface)] border-[var(--text-primary)]"
                    : "surface-subtle text-[var(--text-secondary)] hover:bg-[var(--bg-hover)]"
                }`}
              >
                {w}
              </button>
            ))}
          </div>

          <input
            type="number"
            min={1}
            max={100}
            value={targetWins}
            onChange={(e) =>
              setTargetWins(
                Math.max(1, Math.min(100, Number(e.target.value) || 1))
              )
            }
            className="w-full h-10 px-3 rounded-md border border-[var(--border-subtle)] bg-[var(--bg-canvas)] text-xs font-mono focus:outline-none"
          />
        </div>

        <div className="pt-2 flex justify-end gap-2">
          <button
            type="button"
            onClick={() => navigate("/new-tournament")}
            className="h-10 px-4 rounded-md border border-[var(--border-subtle)] text-xs font-medium hover:bg-[var(--bg-subtle)]"
          >
            Cancelar
          </button>
          <button
            type="submit"
            disabled={!name.trim() || busy}
            className="h-10 px-5 rounded-md bg-[#1b6e44] hover:bg-[#155836] text-white text-xs font-semibold disabled:opacity-40 flex items-center gap-2 transition"
          >
            <span>{busy ? "A criar…" : "Continuar para Inscrições"}</span>
            <ArrowRight size={14} />
          </button>
        </div>
      </form>
    </AppShell>
  );
}