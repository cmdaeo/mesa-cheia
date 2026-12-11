import { useMemo } from "react";
import { Check, Users, Trophy, Target, Info } from "lucide-react";
import type { GameMode, ScoringConfig } from "../lib/types";
import { modeMeta } from "../lib/domain";

interface Props {
  mode: GameMode;
  teamSize: number;
  participants: number;
  scoring: ScoringConfig;
}

export default function SetupSummary({ mode, teamSize, participants, scoring }: Props) {
  const meta = modeMeta(mode);
  
  const summary = useMemo(() => {
    const lines: string[] = [];
    
    // 1. Format & Registration
    if (meta.registration === "individual") {
      lines.push(`Vais inscrever **pessoas individualmente**. No arranque, o sistema vai agrupá-las automaticamente em equipas de **${teamSize}**.`);
      const missing = participants % teamSize;
      if (missing !== 0 && participants > 0) {
        lines.push(`⚠️ Faltam **${teamSize - missing}** pessoas para fechar a última equipa.`);
      }
    } else {
      lines.push(`Vais inscrever **equipas já formadas** de **${teamSize}** pessoas.`);
    }

    // 2. Match Scoring
    if (scoring.mode === "split") {
      lines.push(`Cada jogo é um total fixo de **${scoring.target}** pontos (ex: 70-50 na sueca).`);
    } else if (scoring.mode === "race") {
      lines.push(`Cada jogo termina quando um lado chega a **${scoring.target}** pontos.`);
    } else {
      lines.push(`Marcador livre: ganha quem tiver mais pontos/golos no final do tempo.`);
    }

    if (scoring.unit === "player" && scoring.mode !== "split") {
      lines.push(`👤 **Contagem por pessoa**: Se lançares 2-1 numa equipa de ${teamSize}, a equipa soma ${2 * teamSize}-${1 * teamSize}.`);
    }

    // 3. Tournament Victory
    if (mode === "knockout") {
      lines.push(`🏆 **Eliminatória**: Não há empates. O torneio fecha automaticamente quando a final for jogada.`);
    } else if (mode === "league") {
      lines.push(`🏆 **Liga**: Todos jogam contra todos. O vencedor será quem somar mais pontos na tabela no final de todas as jornadas.`);
    } else {
      const targetLabel = scoring.victory === "points" ? "pontos na tabela" : scoring.victory === "rounds" ? "rondas jogadas" : "vitórias";
      lines.push(`🏆 O torneio termina quando uma equipa atingir **${scoring.target_wins}** ${targetLabel}.`);
    }

    return lines;
  }, [mode, teamSize, participants, scoring, meta]);

  return (
    <div className="surface-card rounded-xl p-5 sticky top-20">
      <div className="flex items-center gap-2 mb-4">
        <div className="w-8 h-8 rounded-lg bg-[var(--bg-subtle)] grid place-items-center text-[var(--text-primary)]">
          <Info size={16} />
        </div>
        <h3 className="text-sm font-bold uppercase tracking-wider text-[var(--text-secondary)]">Resumo da Configuração</h3>
      </div>
      
      <div className="space-y-3">
        {summary.map((line, i) => (
          <div key={i} className="flex gap-3 text-sm leading-relaxed text-[var(--text-secondary)]">
            <Check size={16} className="shrink-0 mt-0.5" style={{ color: "var(--felt)" }} />
            <span dangerouslySetInnerHTML={{ __html: line.replace(/\*\*(.*?)\*\*/g, '<strong class="text-[var(--text-primary)] font-semibold">$1</strong>') }} />
          </div>
        ))}
      </div>

      <div className="mt-5 pt-4 border-t border-[var(--border-subtle)] grid grid-cols-2 gap-3">
        <div className="text-center p-2 rounded-lg bg-[var(--bg-subtle)]">
          <div className="text-xs text-[var(--text-muted)] uppercase tracking-wider mb-1">Formato</div>
          <div className="font-bold text-[var(--text-primary)] flex items-center justify-center gap-1">
            {meta.glyph} {meta.short}
          </div>
        </div>
        <div className="text-center p-2 rounded-lg bg-[var(--bg-subtle)]">
          <div className="text-xs text-[var(--text-muted)] uppercase tracking-wider mb-1">Tamanho</div>
          <div className="font-bold text-[var(--text-primary)] flex items-center justify-center gap-1">
            <Users size={14} /> {teamSize}v{teamSize}
          </div>
        </div>
      </div>
    </div>
  );
}