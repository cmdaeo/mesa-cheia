import { useEffect, useState } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { ArrowRight, Dices, AlertTriangle, Loader2 } from "lucide-react";
import { api } from "../lib/api";
import type { GameMode, ScoringConfig, BehaviorConfig, BehaviorPatch } from "../lib/types";
import { modeMeta, sizeBounds, getBehaviorConfig } from "../lib/domain";
import { defaultScoring, normalizeScoring } from "../lib/scoring";
import AppShell from "../components/AppShell";
import ModePicker from "../components/ModePicker";
import ScoringPanel from "../components/ScoringPanel";
import AdvancedBehaviorPanel from "../components/AdvancedBehaviorPanel";
import SetupSummary from "../components/SetupSummary";
import { toast } from "../lib/toast";

const YEAR = () => String(new Date().getFullYear()).slice(-2);
const CARDS = [`Taça do Balcão ${YEAR()}`, "Torneio dos Campeões", "Jogo Fino", "Corte Fino", "Mesa pros Finos", "Clássico Nogueirense", "Puxa-Trunfo", "Masters de Sever"];
const BALL = [`Taça de Nogueira ${YEAR()}`, "Champions do Balcão", "Supertaça do Café", "Copa Sever", "Mundialito do Parque"];
const LEAGUE = [`Liga Nogueirense ${YEAR()}`, "Campeonato do Balcão", "Pontos Corridos de Sever", "Liga da Aldeia"];

const pool = (m: string) => (m === "knockout" ? BALL : m === "league" ? LEAGUE : CARDS);
const pick = (m: string, cur: string) => {
  const p = pool(m).filter((x) => x !== cur);
  return p[Math.floor(Math.random() * p.length)] ?? pool(m)[0];
};

export default function Setup() {
  const { presetId } = useParams();
  const navigate = useNavigate();
  const [presets, setPresets] = useState<any[]>([]);
  const [name, setName] = useState("");
  const [mode, setMode] = useState<GameMode>("fixed_pairs");
  const [size, setSize] = useState(2);
  const [scoring, setScoring] = useState<ScoringConfig>(defaultScoring("fixed_pairs"));
  const [behavior, setBehavior] = useState<BehaviorConfig>(getBehaviorConfig(null));
  const [forecast, setForecast] = useState(8);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.listPresets().then((list) => {
      setPresets(list);
      const p = list.find((x) => x.id === presetId) ?? list[0] ?? null;
      if (p) {
        setMode(p.mode);
        setSize(p.team_size);
        setScoring(normalizeScoring(p.scoring, p.mode));
        setBehavior(getBehaviorConfig({ mode: p.mode, config_json: JSON.stringify(p.scoring) } as any));
        setName(pick(p.mode, ""));
        setForecast(p.registration === "individual" ? p.team_size * 4 : 8);
      }
    }).catch((e) => toast.error(e instanceof Error ? e.message : String(e)));
  }, [presetId]);

  const bounds = sizeBounds(mode);

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    setError(null);
    if (!name.trim()) { setError("O nome do torneio é obrigatório."); return; }
    if (size < bounds.min || size > bounds.max) { setError(`O tamanho da equipa deve estar entre ${bounds.min} e ${bounds.max}.`); return; }
    
    setBusy(true);
    try {
      const configJson = JSON.stringify({ ...behavior });
      await api.createTournament({ 
        preset_id: presets.find(p => p.mode === mode)?.id || "fixed_teams", 
        name: name.trim(), 
        mode, 
        team_size: size, 
        scoring: {
          unit: scoring.unit, mode: scoring.mode, target: scoring.target,
          allow_draws: scoring.allow_draws, win_points: scoring.win_points,
          draw_points: scoring.draw_points, loss_points: scoring.loss_points,
          victory: scoring.victory, target_wins: scoring.target_wins,
        },
        extra_config: configJson ? JSON.parse(configJson) : undefined
      });
      navigate(`/registration/${t.id}`); // Note: API returns the created tournament
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally { 
      setBusy(false); 
    }
  }

  // Helper to merge behavior patch into state
  const handleBehaviorChange = (patch: BehaviorPatch) => {
    setBehavior(prev => ({ ...prev, ...patch }));
  };

  return (
    <AppShell wide title="Configurar Torneio" subtitle="Define as regras do jogo antes de inscrever os participantes" showBack backTo="/new-tournament">
      <form onSubmit={submit} className="grid grid-cols-1 xl:grid-cols-[1fr_380px] gap-6 items-start">
        <div className="space-y-6 min-w-0">
          <section className="surface-card rounded-xl p-5 space-y-4">
            <h2 className="text-sm font-bold uppercase tracking-wider text-[var(--text-secondary)] flex items-center gap-2">
              <Dices size={16} /> O Básico
            </h2>
            <div>
              <label className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)] block mb-1.5">Nome do Torneio</label>
              <div className="flex gap-2">
                <input autoFocus value={name} onChange={(e) => setName(e.target.value)}
                  placeholder="Ex.: Taça do Balcão" className="field flex-1 h-11 text-base font-bold" />
                <button type="button" onClick={() => setName((p) => pick(mode, p))}
                  className="btn h-11 px-3" title="Gerar nome aleatório">
                  <Dices size={16} />
                </button>
                <button type="button" onClick={() => setName("")}
                  className="btn h-11 px-3" title="Limpar">
                  ✕
                </button>
              </div>
            </div>
            <div>
              <label className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)] block mb-1.5">Formato de Jogo</label>
              <ModePicker
                value={mode} teamSize={size} participants={forecast} scoring={scoring}
                onChange={(m) => {
                  setMode(m);
                  const b = sizeBounds(m);
                  const nextSize = Math.min(b.max, Math.max(b.min, size));
                  setSize(nextSize);
                  setScoring((s) => normalizeScoring({
                    ...s,
                    allow_draws: m === "knockout" ? false : m === "league" ? true : s.allow_draws,
                    win_points: m === "knockout" || m === "league" ? 3 : s.win_points,
                    draw_points: m === "knockout" || m === "league" ? 1 : s.draw_points,
                  }, m));
                  setBehavior(getBehaviorConfig({ mode: m, config_json: "{}" } as any));
                  setName((p) => (p ? pick(m, p) : p));
                  setForecast(mode === "random_once" || mode === "rotating" ? Math.max(8, nextSize * 4) : 8);
                }}
              />
            </div>
            <div>
              <label className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)] block mb-1.5">
                Tamanho da Equipa
              </label>
              <div className="flex items-center gap-3">
                <button type="button" disabled={size <= bounds.min} onClick={() => setSize((v) => Math.max(bounds.min, v - 1))}
                  className="btn w-10 h-10 px-0 text-lg">−</button>
                <div className="flex-1 text-center">
                  <span className="text-2xl font-black" style={{ color: modeMeta(mode).hue }}>{size}</span>
                  <span className="text-sm text-[var(--text-muted)] font-medium"> vs {size}</span>
                </div>
                <button type="button" disabled={size >= bounds.max} onClick={() => setSize((v) => Math.min(bounds.max, v + 1))}
                  className="btn w-10 h-10 px-0 text-lg">+</button>
              </div>
            </div>
          </section>

          <section className="surface-card rounded-xl p-5 space-y-6">
            <ScoringPanel value={scoring} onChange={setScoring} mode={mode} teamSize={size} />
            <div className="border-t border-[var(--border-subtle)] pt-6">
              <AdvancedBehaviorPanel value={behavior} onChange={handleBehaviorChange} mode={mode} />
            </div ite>
          </section>
        </div>

        <div className="space-y-4 xl:sticky xl:top-20">
          <SetupSummary mode={mode} teamSize={size} participants={forecast} scoring={scoring} />
          {error && (
            <div className="rounded-lg p-3 text-[11px] leading-snug flex items-start gap-2"
              style={{ background: "color-mix(in oklab, var(--clay) 12%, transparent)", border: "1px solid color-mix(in oklab, var(--clay) 30%, transparent)", color: "var(--text-secondary)" }}>
              <AlertTriangle size={14} className="shrink-0 mt-0.5" style={{ color: "var(--clay)" }} />
              <span>{error}</span>
            </div>
          )}
          <button type="submit" disabled={!name.trim() || busy} 
            className="btn btn-go w-full h-12 text-base font-bold shadow-lg disabled:opacity-50 disabled:cursor-not-allowed">
            {busy ? <Loader2 size={18} className="animate-spin" /> : <ArrowRight size={18} />}
            {busy ? "A criar..." : "Criar Torneio e Inscrever"}
          </button>
          <p className="text-center text-[11px] text-[var(--text-muted)]">
            Podes alterar qualquer uma destas regras mais tarde na página de "Gestão".
          </p>
        </div>
      </form>
    </AppShell>
  );
}