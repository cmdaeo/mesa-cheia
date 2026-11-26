import { useEffect, useMemo, useState } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { Dices, ArrowRight, Minus, Plus, Target } from "lucide-react";
import { api } from "../lib/api";
import type { GameMode, Preset, ScoringConfig } from "../lib/types";
import { formatShape, isIndividual, modeMeta, sizeBounds } from "../lib/domain";
import { defaultScoring, normalizeScoring, rulerLabel, scoringError, victoryLabel } from "../lib/scoring";
import { workedExample } from "../lib/playbook";
import AppShell from "../components/AppShell";
import ModePicker from "../components/ModePicker";
import FormatSimulator from "../components/FormatSimulator";
import ScoringPanel from "../components/ScoringPanel";
import { toast } from "../lib/toast";

const YEAR = () => String(new Date().getFullYear()).slice(-2);
const CARDS = [`SuecaCopa ${YEAR()}`, "Taça dos Campeões", "Jogo Fino", "Corte Fino", "Mesa pros Finos", "Clássico Nogueirense", "Puxa-Trunfo", "Masters de Sever", "Sueca de Alta-Pressão", "Bebe Fino, Joga Fino", "Gostas dos finos ou das finas?"];
const BALL = [`Taça de Nogueira ${YEAR()}`, "Champions do Balcão", "Supertaça do Café", "Copa Sever", "Mundialito do Parque", "Troféu 4 Riscas"];
const LEAGUE = [`Liga Nogueirense ${YEAR()}`, "Campeonato do Balcão", "Pontos Corridos de Sever", "Liga da Aldeia"];
const pool = (m: string) => (m === "knockout" ? BALL : m === "league" ? LEAGUE : CARDS);
const pick = (m: string, cur: string) => {
  const p = pool(m).filter((x) => x !== cur);
  return p[Math.floor(Math.random() * p.length)] ?? pool(m)[0];
};

export default function Setup() {
  const { presetId } = useParams();
  const navigate = useNavigate();
  const [preset, setPreset] = useState<Preset | null>(null);
  const [name, setName] = useState("");
  const [mode, setMode] = useState<GameMode>("fixed_pairs");
  const [size, setSize] = useState(2);
  const [scoring, setScoring] = useState<ScoringConfig>(defaultScoring("fixed_pairs"));
  const [forecast, setForecast] = useState(8);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    api.listPresets().then((list) => {
      const p = list.find((x) => x.id === presetId) ?? list[0] ?? null;
      setPreset(p);
      if (p) {
        setMode(p.mode); setSize(p.team_size);
        setScoring(normalizeScoring(p.scoring, p.mode));
        setName(pick(p.mode, ""));
        setForecast(isIndividual(p.mode) ? p.team_size * 4 : 8);
      }
    }).catch((e) => toast.error(e instanceof Error ? e.message : String(e)));
  }, [presetId]);

  const meta = modeMeta(mode);
  const bounds = sizeBounds(mode);
  const shape = useMemo(() => formatShape(mode, forecast, size, scoring.target_wins), [mode, forecast, size, scoring.target_wins]);
  const example = useMemo(() => workedExample(mode, forecast, size, scoring), [mode, forecast, size, scoring]);
  const error = scoringError(scoring, mode);

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    if (!preset || !name.trim()) return;
    if (error) { toast.error(error); return; }
    setBusy(true);
    try {
      const t = await api.createTournament({ preset_id: preset.id, name: name.trim(), mode, team_size: size, scoring });
      navigate(`/registration/${t.id}`);
    } catch (err) {
      toast.error(err instanceof Error ? err.message : String(err));
    } finally { setBusy(false); }
  }

  return (
    <AppShell wide title="Configurar torneio" subtitle={preset?.name} showBack backTo="/new-tournament">
      <form onSubmit={submit} className="grid grid-cols-1 xl:grid-cols-[1fr_352px] gap-5 items-start">
        <div className="space-y-5 min-w-0">
          <section className="surface-card rounded-xl p-5 space-y-6">
            <div>
              <div className="flex items-center justify-between mb-2">
                <label className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)]">Nome do torneio</label>
                <button type="button" onClick={() => setName((p) => pick(mode, p))}
                  className="text-xs font-mono text-[var(--wine)] hover:underline flex items-center gap-1">
                  <Dices size={13} /> Sortear nome
                </button>
              </div>
              <input autoFocus value={name} onChange={(e) => setName(e.target.value)}
                placeholder="Ex.: Taça do Balcão" className="field h-12 text-base font-bold" />
            </div>

            <div>
              <label className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)] block mb-1">Formato de jogo</label>
              <p className="text-[11px] text-[var(--text-muted)] mb-2.5 leading-snug">
                Cada cartão diz quem inscreves, como nascem as rondas e como o torneio fecha.
                O painel por baixo explica o formato selecionado passo a passo.
              </p>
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
                  setName((p) => (p ? pick(m, p) : p));
                  setForecast(isIndividual(m) ? Math.max(8, nextSize * 4) : 8);
                }}
              />
            </div>

            <div>
              <div className="flex items-center justify-between mb-2">
                <label className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)]">Pessoas por equipa</label>
                <span className="font-mono text-lg font-black" style={{ color: meta.hue }}>{size}</span>
              </div>
              <div className="flex items-center gap-2">
                <button type="button" disabled={size <= bounds.min} onClick={() => setSize((v) => Math.max(bounds.min, v - 1))}
                  className="btn w-9 px-0" aria-label="Menos um"><Minus size={13} /></button>
                <input type="range" min={bounds.min} max={bounds.max} value={size}
                  onChange={(e) => setSize(Number(e.target.value))} className="flex-1" />
                <button type="button" disabled={size >= bounds.max} onClick={() => setSize((v) => Math.min(bounds.max, v + 1))}
                  className="btn w-9 px-0" aria-label="Mais um"><Plus size={13} /></button>
              </div>
              <div className="flex gap-1.5 mt-2 flex-wrap">
                {[1, 2, 3, 5, 7, 11].filter((n) => n >= bounds.min && n <= bounds.max).map((n) => (
                  <button key={n} type="button" onClick={() => setSize(n)}
                    className="h-7 px-2.5 rounded-md font-mono text-[11px] font-bold border transition"
                    style={{
                      background: size === n ? meta.hue : "var(--bg-subtle)",
                      color: size === n ? "#fff" : "var(--text-secondary)",
                      borderColor: size === n ? meta.hue : "var(--border-subtle)",
                    }}>{n}v{n}</button>
                ))}
              </div>
              <p className="text-[11px] text-[var(--text-muted)] mt-2 leading-snug">
                {isIndividual(mode)
                  ? `${forecast} pessoas → ${shape.teams} equipas de ${size}. O total de inscritos tem de ser múltiplo de ${size}.`
                  : `Cada inscrição cria uma equipa de exatamente ${size} pessoa(s).`}
              </p>
            </div>
          </section>

          <section className="surface-card rounded-xl overflow-hidden">
            <div className="px-4 py-2.5 border-b border-[var(--border-subtle)] flex items-center justify-between gap-3"
              style={{ background: "color-mix(in oklab, var(--brass) 8%, var(--bg-subtle))" }}>
              <span className="flex items-center gap-2 text-xs font-bold" style={{ color: "var(--brass)" }}>
                <Target size={14} /> Pontuação
              </span>
              <span className="text-[10px] font-mono text-[var(--text-muted)] truncate">{rulerLabel(scoring)}</span>
            </div>
            <div className="p-4">
              <ScoringPanel value={scoring} onChange={setScoring} mode={mode} teamSize={size} />
            </div>
          </section>

          <div className="flex justify-end gap-2">
            <button type="button" onClick={() => navigate("/new-tournament")} className="btn h-10 px-4">Cancelar</button>
            <button type="submit" disabled={!name.trim() || busy || !!error} className="btn btn-go h-10 px-5">
              {busy ? "A criar…" : "Continuar para inscrições"}<ArrowRight size={14} />
            </button>
          </div>
        </div>

        <aside className="space-y-4 xl:sticky xl:top-20">
          <FormatSimulator mode={mode} teamSize={size} targetWins={scoring.target_wins}
            participants={forecast} onParticipants={setForecast} />

          <div className="surface-card rounded-xl p-4">
            <div className="text-[10px] font-mono uppercase tracking-[0.2em] text-[var(--text-muted)] font-bold mb-2.5">Resumo</div>
            <dl className="space-y-1.5 text-xs">
              <Line k="Formato" v={`${meta.glyph} ${meta.label}`} />
              <Line k="Inscreves" v={meta.registration === "individual" ? "Pessoas" : "Equipas"} />
              <Line k="Equipa de" v={`${size} pessoa(s)`} />
              <Line k="Rondas" v={meta.closed ? "Automáticas" : "Manuais"} />
              <Line k="Jogo" v={rulerLabel(scoring)} />
              <Line k="Empates" v={scoring.allow_draws && mode !== "knockout" ? "permitidos" : "não"} />
              <Line k="Tabela" v={`${scoring.win_points} / ${scoring.draw_points} / ${scoring.loss_points}`} />
              <Line k="Fecha em" v={victoryLabel(scoring, mode)} />
            </dl>
          </div>

          <div className="surface-card rounded-xl p-4">
            <div className="text-[10px] font-mono uppercase tracking-[0.2em] text-[var(--text-muted)] font-bold mb-2.5">
              O que vai acontecer
            </div>
            <ul className="space-y-1.5">
              {example.lines.map((l) => (
                <li key={l} className="flex gap-2 text-[11px] leading-snug text-[var(--text-secondary)]">
                  <span className="shrink-0 mt-[5px] w-1 h-1 rounded-full" style={{ background: meta.hue }} />
                  <span>{l}</span>
                </li>
              ))}
            </ul>
            {example.warning && (
              <p className="mt-2.5 text-[11px] leading-snug rounded-md px-2.5 py-1.5"
                style={{ background: "color-mix(in oklab, var(--clay) 11%, transparent)", color: "var(--text-secondary)" }}>
                {example.warning}
              </p>
            )}
          </div>
        </aside>
      </form>
    </AppShell>
  );
}

const Line = ({ k, v }: { k: string; v: string }) => (
  <div className="flex justify-between gap-3">
    <dt className="text-[var(--text-muted)] shrink-0">{k}</dt>
    <dd className="font-semibold text-right truncate">{v}</dd>
  </div>
);