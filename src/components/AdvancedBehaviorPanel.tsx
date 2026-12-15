import { useEffect, useState } from "react";
import { Shuffle, Users, Clock, ShieldAlert } from "lucide-react";
import type { BehaviorConfig, BehaviorPatch, GameMode } from "../lib/types";

interface Props {
  value: BehaviorConfig;
  onChange: (next: BehaviorPatch) => void;
  mode: GameMode;
  disabled?: boolean;
  bare?: boolean;
}

const PAIRINGS = [
  { id: "level" as const, label: "Por Nível (Suíço)", hint: "Quem ganha, joga com quem ganha." },
  { id: "random" as const, label: "Aleatório", hint: "Sorteio puro a cada ronda." },
  { id: "mexicano" as const, label: "Mexicano", hint: "1º+4º vs 2º+3º. Máxima competitividade." },
  { id: "americano" as const, label: "Americano", hint: "Parcerias otimizadas para rodar com todos." },
];

const DRAW_ORDERS = [
  { id: "shuffle" as const, label: "Sorteio (Seed)", hint: "Reproduzível com a mesma seed." },
  { id: "arrival" as const, label: "Chegada", hint: "Agrupa pela ordem de inscrição." },
  { id: "pots" as const, label: "Potes", hint: "1 de cada pote por equipa (ex: 1 forte + 1 fraco)." },
  { id: "seeded" as const, label: "Seeding Manual", hint: "Ordena pelo 'Pote' definido no jogador." },
];

export default function AdvancedBehaviorPanel({ value, onChange, mode, disabled, bare = false }: Props) {
  const [cooldown, setCooldown] = useState(value.rematch_cooldown);

  useEffect(() => {
    setCooldown(value.rematch_cooldown);
  }, [value.rematch_cooldown]);

  const set = (patch: BehaviorPatch) => onChange(patch);

  return (
    <div className={bare ? "space-y-6" : "surface-card rounded-xl p-5 space-y-6"}>
      {!bare && (
        <h2 className="text-sm font-bold uppercase tracking-wider text-[var(--text-secondary)] flex items-center gap-2">
          <Shuffle size={16} /> Comportamento & Sorteio
        </h2>
      )}

      <div>
        <label className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)] block mb-2">
          Emparelhamento
        </label>
        <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
          {PAIRINGS.map((p) => {
            const isSpecial = p.id === "mexicano" || p.id === "americano";
            const isDisabled = disabled || (isSpecial && mode !== "rotating" && mode !== "random_once");
            const isActive = value.pairing === p.id;
            return (
              <button
                key={p.id}
                type="button"
                disabled={isDisabled}
                aria-pressed={isActive}
                onClick={() => set({ pairing: p.id })}
                className={`text-left rounded-lg p-3 border transition disabled:opacity-40 ${isActive ? "ring-1 ring-[var(--felt)]" : ""}`}
                style={{
                  background: isActive ? "color-mix(in oklab, var(--felt) 12%, var(--bg-surface))" : "var(--bg-surface)",
                  borderColor: isActive ? "var(--felt)" : "var(--border-subtle)",
                }}
              >
                <div className="text-xs font-bold mb-1" style={{ color: isActive ? "var(--felt)" : "var(--text-primary)" }}>
                  {p.label}
                </div>
                <div className="text-[11px] text-[var(--text-secondary)] leading-snug">{p.hint}</div>
              </button>
            );
          })}
        </div>
      </div>

      <div>
        <label className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)] block mb-2">
          Ordem de Sorteio (Formação de Equipas)
        </label>
        <div className="seg">
          {DRAW_ORDERS.map((d) => (
            <button
              key={d.id}
              type="button"
              className="seg-item"
              data-on={value.draw_order === d.id}
              disabled={disabled}
              onClick={() => set({ draw_order: d.id })}
              title={d.hint}
            >
              {d.label}
            </button>
          ))}
        </div>
        {value.draw_order === "pots" && (
          <p className="text-[11px] text-[var(--text-muted)] mt-2">
            Define o "Pote" (1-99) de cada jogador na aba <b>Gestão</b>. O sistema pegará 1 de cada pote para formar equipas equilibradas.
          </p>
        )}
      </div>

      <div className="grid grid-cols-1 md:grid-cols-2 gap-4 pt-2 border-t border-[var(--border-subtle)]">
        <div>
          <label className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)] flex items-center gap-1.5 mb-2">
            <Clock size={12} /> Cooldown de Reencontro
          </label>
          <div className="flex items-center gap-2">
            <input
              type="number"
              min={0}
              max={20}
              value={cooldown}
              disabled={disabled}
              onChange={(e) => {
                const raw = parseInt(e.target.value, 10);
                const val = Number.isNaN(raw) ? 0 : Math.max(0, Math.min(20, raw));
                setCooldown(val);
                set({ rematch_cooldown: val });
              }}
              className="field w-20 text-center font-mono"
            />
            <span className="text-xs text-[var(--text-muted)]">
              {cooldown === 0 ? "Evitar para sempre (se possível)" : `Rondas de espera: ${cooldown}`}
            </span>
          </div>
        </div>
        <div className="space-y-3">
          <div className="flex items-start justify-between gap-3">
            <div className="min-w-0">
              <div className="text-sm font-bold flex items-center gap-1.5"><ShieldAlert size={14} /> Reverter qualquer ronda</div>
              <p className="text-[11px] text-[var(--text-muted)] mt-0.5">Permite corrigir resultados de rondas antigas, não só da última.</p>
            </div>
            <button
              type="button"
              className="switch"
              data-on={value.revert_any_round}
              aria-pressed={value.revert_any_round}
              aria-label="Reverter qualquer ronda"
              disabled={disabled}
              onClick={() => set({ revert_any_round: !value.revert_any_round })}
            />
          </div>
          <div className="flex items-start justify-between gap-3">
            <div className="min-w-0">
              <div className="text-sm font-bold flex items-center gap-1.5"><Users size={14} /> Inscrições tardias</div>
              <p className="text-[11px] text-[var(--text-muted)] mt-0.5">Permite adicionar pessoas/equipas depois de o torneio arrancar.</p>
            </div>
            <button
              type="button"
              className="switch"
              data-on={value.late_registration}
              aria-pressed={value.late_registration}
              aria-label="Inscrições tardias"
              disabled={disabled}
              onClick={() => set({ late_registration: !value.late_registration })}
            />
          </div>
          <div className="flex items-start justify-between gap-3">
            <div className="min-w-0">
              <div className="text-sm font-bold flex items-center gap-1.5"><Users size={14} /> Bye dá vitória</div>
              <p className="text-[11px] text-[var(--text-muted)] mt-0.5">Equipa isenta numa ronda ímpar soma 1 vitória automática (1:0).</p>
            </div>
            <button
              type="button"
              className="switch"
              data-on={value.bye_grants_win}
              aria-pressed={value.bye_grants_win}
              aria-label="Bye dá vitória"
              disabled={disabled}
              onClick={() => set({ bye_grants_win: !value.bye_grants_win })}
            />
          </div>
        </div>
      </div>
    </div>
  );
}
