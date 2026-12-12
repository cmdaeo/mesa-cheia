import { useEffect, useState } from "react";
import { useNavigate } from "react-router-dom";
import {
  ArrowRight, Users, User, Layers, Shuffle, Lock, Repeat, Sparkles, LayoutGrid,
} from "lucide-react";
import { api } from "../lib/api";
import type { Preset } from "../lib/types";
import { modeMeta } from "../lib/domain";
import { PLAYBOOK } from "../lib/playbook";
import { rulerLabel, victoryLabel } from "../lib/scoring";
import AppShell from "../components/AppShell";
import ModeCompare from "../components/ModeCompare";
import { toast } from "../lib/toast";

type EntryMode = "wizard" | "presets";
const ENTRY_KEY = "mc.new_tournament.entry";

export default function NewTournament() {
  const [entry, setEntry] = useState<EntryMode>(() =>
    localStorage.getItem(ENTRY_KEY) === "presets" ? "presets" : "wizard"
  );
  const [presets, setPresets] = useState<Preset[]>([]);
  const [loading, setLoading] = useState(true);
  const [compare, setCompare] = useState(false);
  const navigate = useNavigate();

  useEffect(() => {
    localStorage.setItem(ENTRY_KEY, entry);
  }, [entry]);

  useEffect(() => {
    api.listPresets()
      .then(setPresets)
      .catch((e) => toast.error(e instanceof Error ? e.message : String(e)))
      .finally(() => setLoading(false));
  }, []);

  return (
    <AppShell
      wide
      title="Novo torneio"
      subtitle={
        entry === "wizard"
          ? "Escolhe o ponto de partida e responde a algumas perguntas rápidas."
          : "Um preset é um formato de jogo + uma régua de pontuação sugerida. Tudo é editável a seguir."
      }
      showBack
      actions={
        <div className="seg">
          <button type="button" className="seg-item px-3" data-on={entry === "wizard"} onClick={() => setEntry("wizard")}>
            <Sparkles size={13} /> Por perguntas
          </button>
          <button type="button" className="seg-item px-3" data-on={entry === "presets"} onClick={() => setEntry("presets")}>
            <LayoutGrid size={13} /> Presets
          </button>
        </div>
      }
    >
      {entry === "wizard" ? (
        <div className="max-w-3xl mx-auto space-y-5 py-2 animate-rise">
          <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
            <DoorCard
              icon={<Users size={22} />}
              hue="var(--felt)"
              title="Equipas formadas"
              desc="Duplas ou equipas já definidas. Mata-mata, liga ou rondas abertas."
              onClick={() => navigate("/new-tournament/custom?kind=teams")}
            />
            <DoorCard
              icon={<User size={22} />}
              hue="var(--azure)"
              title="Pessoas individuais"
              desc="1v1, equipas sorteadas no início ou parceiros rotativos (FFA / Americano / Mexicano)."
              onClick={() => navigate("/new-tournament/custom?kind=solo")}
            />
            <DoorCard
              icon={<Layers size={22} />}
              hue="var(--violet)"
              title="Várias fases (Pipeline)"
              desc="Combina formatos em sequência: ex. FFA → 2v2, Grupos → Eliminatórias ou Consolação."
              onClick={() => navigate("/new-tournament/custom?kind=pipeline")}
            />
          </div>

          <div className="surface-card rounded-xl p-4 flex items-center justify-between gap-4 flex-wrap">
            <div className="text-xs text-[var(--text-secondary)]">
              <b className="text-[var(--text-primary)]">Queres configurar tudo passo a passo?</b>{" "}
              O assistente adapta as perguntas às tuas escolhas e permite combinar qualquer regra.
            </div>
            <button
              type="button"
              onClick={() => navigate("/new-tournament/custom")}
              className="btn btn-solid shrink-0"
            >
              Começar assistente <ArrowRight size={14} />
            </button>
          </div>
        </div>
      ) : (
        <>
          <div className="surface-card rounded-xl p-4 mb-4 flex items-start gap-3">
            <span className="text-lg shrink-0">🧭</span>
            <p className="text-xs text-[var(--text-secondary)] leading-relaxed">
              <b className="text-[var(--text-primary)]">Formato</b> decide quem inscreves, como as equipas se formam,
              como nascem as rondas e como o torneio fecha.{" "}
              <b className="text-[var(--text-primary)]">Pontuação</b> decide o que contas dentro de cada jogo e quanto vale cada resultado.
              São duas escolhas independentes - podes jogar sueca em liga, ou futebol com contagem por pessoa.
            </p>
          </div>

          {loading ? (
            <div className="surface-card rounded-xl p-14 text-center text-xs font-mono text-[var(--text-muted)]">A carregar formatos…</div>
          ) : (
            <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-4">
              {presets.map((p, i) => {
                const meta = modeMeta(p.mode);
                const pb = PLAYBOOK[p.mode];
                return (
                  <button key={p.id} onClick={() => navigate(`/new-tournament/${p.id}`)}
                    className="text-left rounded-xl surface-card hover:border-[var(--border-strong)] transition flex flex-col min-h-[268px] group relative overflow-hidden animate-rise"
                    style={{ animationDelay: `${i * 45}ms` }}>
                    <div className="absolute inset-x-0 top-0 h-1" style={{ background: `linear-gradient(90deg, ${meta.hue}, transparent)` }} />
                    <div className="p-5 pt-6 flex-1">
                      <div className="flex items-start justify-between gap-2 mb-3">
                        <div className="w-11 h-11 rounded-lg grid place-items-center text-xl"
                          style={{ background: `color-mix(in oklab, ${meta.hue} 14%, transparent)`, border: `1px solid color-mix(in oklab, ${meta.hue} 32%, transparent)` }}>
                          {p.icon}
                        </div>
                        <div className="flex flex-col items-end gap-1">
                          <span className="chip" style={{ color: meta.hue }}>
                            {p.registration === "individual" ? <Shuffle size={9} /> : <Users size={9} />}
                            {p.registration === "individual" ? "pessoas" : "equipas"}
                          </span>
                          <span className="chip" style={{ color: "var(--text-secondary)" }}>{p.team_size} por equipa</span>
                        </div>
                      </div>
                      <h2 className="text-base font-bold mb-1 tracking-tight group-hover:text-[var(--wine)] transition">{p.name}</h2>
                      <p className="text-[11px] text-[var(--text-secondary)] leading-relaxed mb-3">{p.description}</p>
                      <dl className="space-y-1">
                        {pb.pillars.slice(1).map((x) => (
                          <div key={x.label} className="flex gap-1.5 text-[10px] leading-snug">
                            <dt className="font-mono uppercase tracking-wider text-[var(--text-muted)] shrink-0 w-[54px]">{x.label}</dt>
                            <dd className="font-semibold flex-1 text-[var(--text-primary)]">{x.value}</dd>
                          </div>
                        ))}
                      </dl>
                    </div>
                    <div className="px-5 py-3 border-t border-[var(--border-subtle)] flex items-center justify-between gap-2 text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)]">
                      <span className="flex items-center gap-1.5 min-w-0">
                        <span className="truncate">{rulerLabel(p.scoring)}</span>
                        <span className="opacity-40">·</span>
                        {meta.closed ? <Lock size={9} className="shrink-0" /> : <Repeat size={9} className="shrink-0" />}
                        <span className="truncate hidden sm:inline">{victoryLabel(p.scoring, p.mode)}</span>
                      </span>
                      <ArrowRight size={14} className="group-hover:translate-x-1 transition shrink-0" />
                    </div>
                  </button>
                );
              })}
            </div>
          )}

          <div className="mt-5">
            <button onClick={() => setCompare((v) => !v)} className="btn mb-3">
              {compare ? "Fechar comparação" : "Não sabes qual escolher? Comparar os 5 formatos"}
            </button>
            {compare && <div className="animate-rise"><ModeCompare value="fixed_pairs" /></div>}
          </div>
        </>
      )}
    </AppShell>
  );
}

function DoorCard({ icon, hue, title, desc, onClick }: {
  icon: React.ReactNode; hue: string; title: string; desc: string; onClick: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="surface-card rounded-xl p-6 text-left hover:border-[var(--border-strong)] transition flex flex-col justify-between min-h-[210px] group relative overflow-hidden"
    >
      <div className="absolute inset-x-0 top-0 h-1" style={{ background: `linear-gradient(90deg, ${hue}, transparent)` }} />
      <div>
        <div
          className="w-12 h-12 rounded-xl grid place-items-center mb-4"
          style={{
            background: `color-mix(in oklab, ${hue} 14%, transparent)`,
            border: `1px solid color-mix(in oklab, ${hue} 32%, transparent)`,
            color: hue,
          }}
        >
          {icon}
        </div>
        <h2 className="text-base font-black tracking-tight mb-1.5 group-hover:text-[var(--wine)] transition">{title}</h2>
        <p className="text-xs text-[var(--text-secondary)] leading-relaxed">{desc}</p>
      </div>
      <div className="pt-4 flex items-center justify-between text-[11px] font-mono uppercase tracking-wider" style={{ color: hue }}>
        <span>Configurar</span>
        <ArrowRight size={14} className="group-hover:translate-x-1 transition" />
      </div>
    </button>
  );
}