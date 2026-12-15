import { useMemo } from "react";
import { Target, Users, Shield, Trophy, Handshake, Info } from "lucide-react";
import { POINTS_MAX, SCORE_MAX, type ScoringConfig } from "../lib/types";
import { clamp, isClosedMode, SCORE_MODES, scoreModeMeta, normalizeScoring, UNITS, VICTORIES } from "../lib/scoring";

interface Props {
  value: ScoringConfig;
  onChange: (next: ScoringConfig) => void;
  mode: string;
  teamSize: number;
  disabled?: boolean;
  sections?: "all" | "match" | "tournament";
}

const POINT_KEYS = [
  ["win_points", "Vitória", "var(--felt)"],
  ["draw_points", "Empate", "var(--azure)"],
  ["loss_points", "Derrota", "var(--clay)"],
] as const;

const QUICK_SCORING_PRESETS: Array<{
  id: string;
  label: string;
  detail: string;
  patch: Partial<ScoringConfig>;
}> = [
  {
    id: "sueca",
    label: "Sueca (120)",
    detail: "Total 120",
    patch: { mode: "split", unit: "team", target: 120, min_lead: null, point_cap: null },
  },
  {
    id: "table_tennis",
    label: "Ténis de Mesa",
    detail: "11 pts · dif. 2",
    patch: { mode: "race", unit: "team", target: 11, min_lead: 2, point_cap: null },
  },
  {
    id: "badminton",
    label: "Badminton",
    detail: "21 pts · dif. 2 · teto 30",
    patch: { mode: "race", unit: "team", target: 21, min_lead: 2, point_cap: 30 },
  },
  {
    id: "volleyball",
    label: "Voleibol",
    detail: "25 pts · dif. 2",
    patch: { mode: "race", unit: "team", target: 25, min_lead: 2, point_cap: null },
  },
];

export default function ScoringPanel({ value, onChange, mode, teamSize, disabled, sections = "all" }: Props) {
  const set = (patch: Partial<ScoringConfig>) => onChange(normalizeScoring({ ...value, ...patch }, mode));
  const sm = scoreModeMeta(value.mode);
  const closed = isClosedMode(mode);
  const hasMinLead = value.mode === "race" && (value.min_lead ?? 1) >= 2;
  const showMatch = sections === "all" || sections === "match";
  const showTournament = sections === "all" || sections === "tournament";

  const example = useMemo(() => {
    if (value.mode === "split") {
      return `Ex: Num jogo de ${value.target}, se um lado lançar ${Math.floor(value.target / 2) + 10}, o outro fica automaticamente com ${Math.floor(value.target / 2) - 10}.`;
    }
    if (value.mode === "race" && (value.min_lead ?? 1) >= 2) {
      const lead = value.min_lead ?? 2;
      return value.point_cap
        ? `Ex: Ganha quem chegar a ${value.target} com ${lead}+ pontos de vantagem (morte súbita aos ${value.point_cap}, ex: ${value.point_cap}-${value.point_cap - 1}).`
        : `Ex: Ganha quem chegar a ${value.target} com ${lead}+ pontos de vantagem (ex: ${value.target + 1}-${value.target + 1 - lead}).`;
    }
    if (value.unit === "player") {
      return `Ex: Se um jogador lançar 2 pontos, a equipa soma ${2 * teamSize} pontos no total.`;
    }
    return "Ex: Marcador livre, ganha quem tiver mais no final.";
  }, [value.mode, value.target, value.min_lead, value.point_cap, value.unit, teamSize]);

  return (
    <div className="space-y-6">
      {showMatch && (
      <div>
        <Label icon={<Target size={14} />} text="Como se decide um jogo?" />

        <div className="flex items-center gap-1.5 flex-wrap mb-3">
          <span className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)] mr-1">
            Modelos:
          </span>
          {QUICK_SCORING_PRESETS.map((qp) => {
            const active =
              value.mode === qp.patch.mode &&
              value.target === qp.patch.target &&
              (value.min_lead ?? null) === (qp.patch.min_lead ?? null) &&
              (value.point_cap ?? null) === (qp.patch.point_cap ?? null);
            return (
              <button
                key={qp.id}
                type="button"
                disabled={disabled}
                onClick={() => set(qp.patch)}
                className="h-7 px-2.5 rounded-md text-[11px] font-semibold border transition disabled:opacity-40 whitespace-nowrap"
                style={{
                  background: active ? "color-mix(in oklab, var(--felt) 16%, var(--bg-surface))" : "var(--bg-subtle)",
                  borderColor: active ? "var(--felt)" : "var(--border-subtle)",
                  color: active ? "var(--felt)" : "var(--text-secondary)",
                }}
                title={qp.detail}
              >
                {qp.label} <span className="opacity-70 font-mono text-[10px]">({qp.detail})</span>
              </button>
            );
          })}
        </div>

        <div className="grid grid-cols-1 sm:grid-cols-3 gap-2 mb-3">
          {SCORE_MODES.map((m) => {
            const on = value.mode === m.id;
            return (
              <button
                key={m.id}
                type="button"
                disabled={disabled}
                aria-pressed={on}
                onClick={() =>
                  set({
                    mode: m.id,
                    target: m.id === "split" ? 120 : m.id === "race" ? 11 : value.target,
                  })
                }
                className="text-left rounded-lg p-3 border transition disabled:opacity-40"
                style={{
                  background: on ? `color-mix(in oklab, ${m.hue} 12%, var(--bg-surface))` : "var(--bg-surface)",
                  borderColor: on ? m.hue : "var(--border-subtle)",
                  boxShadow: on ? `0 0 0 1px ${m.hue}` : "none",
                }}
              >
                <div className="text-xs font-bold mb-1" style={{ color: on ? m.hue : "var(--text-primary)" }}>
                  {m.label}
                </div>
                <div className="text-[11px] text-[var(--text-secondary)] leading-snug">{m.hint}</div>
              </button>
            );
          })}
        </div>

        {value.mode !== "free" && (
          <div className="ml-1 space-y-4">
            <div>
              <Label
                text={value.mode === "race" ? "Primeiro lado a chegar a" : "Total fixo a dividir"}
                trailing={<span className="font-mono text-sm font-black" style={{ color: sm.hue }}>{value.target}</span>}
              />
              <NumberStepper
                value={value.target}
                min={1}
                max={SCORE_MAX}
                steps={[10, 1]}
                disabled={disabled}
                onChange={(v) => set({ target: v })}
                presets={value.mode === "split" ? [40, 60, 120, 200] : [5, 11, 15, 21, 25, 30]}
              />
            </div>

            {value.mode === "race" && (
              <div className="p-3 rounded-lg surface-subtle border border-[var(--border-subtle)] space-y-3">
                <div className="flex items-start justify-between gap-3">
                  <div className="min-w-0">
                    <div className="text-xs font-bold">Vantagem mínima de pontos (Deuce)</div>
                    <p className="text-[11px] text-[var(--text-muted)] mt-0.5 leading-snug">
                      Exige diferença mínima de pontos para fechar o jogo ou set (ex.: 2 pontos no Badminton ou Ténis de Mesa).
                    </p>
                  </div>
                  <button
                    type="button"
                    className="switch shrink-0"
                    data-on={hasMinLead}
                    disabled={disabled}
                    onClick={() =>
                      set(
                        hasMinLead
                          ? { min_lead: null, point_cap: null }
                          : { min_lead: 2 }
                      )
                    }
                    aria-pressed={hasMinLead}
                    aria-label="Vantagem mínima de pontos"
                  />
                </div>

                {hasMinLead && (
                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 pt-2 border-t border-[var(--border-subtle)]">
                    <div>
                      <label className="block text-[11px] font-bold text-[var(--text-secondary)] mb-1">
                        Diferença mínima (pontos)
                      </label>
                      <input
                        type="number"
                        min={2}
                        max={SCORE_MAX}
                        value={value.min_lead ?? 2}
                        disabled={disabled}
                        onChange={(e) => {
                          const parsed = parseInt(e.target.value, 10);
                          set({ min_lead: Number.isFinite(parsed) ? Math.max(2, parsed) : 2 });
                        }}
                        className="w-full h-9 px-2.5 text-center font-mono text-sm font-black rounded-md border border-[var(--border-strong)] bg-[var(--bg-canvas)] focus:outline-none focus:border-[var(--felt)] tabular-nums"
                      />
                    </div>

                    <div>
                      <label className="block text-[11px] font-bold text-[var(--text-secondary)] mb-1">
                        Teto morte súbita (opcional)
                      </label>
                      <div className="flex items-center gap-1.5">
                        <input
                          type="number"
                          min={value.target + 1}
                          max={SCORE_MAX}
                          placeholder="Sem teto"
                          value={value.point_cap ?? ""}
                          disabled={disabled}
                          onChange={(e) => {
                            const raw = e.target.value.trim();
                            if (!raw) {
                              set({ point_cap: null });
                              return;
                            }
                            const parsed = parseInt(raw, 10);
                            set({ point_cap: Number.isFinite(parsed) && parsed > 0 ? parsed : null });
                          }}
                          className="flex-1 min-w-0 h-9 px-2.5 text-center font-mono text-sm font-black rounded-md border border-[var(--border-strong)] bg-[var(--bg-canvas)] focus:outline-none focus:border-[var(--felt)] tabular-nums"
                        />
                        {value.point_cap != null && (
                          <button
                            type="button"
                            disabled={disabled}
                            onClick={() => set({ point_cap: null })}
                            className="h-9 px-2 rounded-md border border-[var(--border-subtle)] bg-[var(--bg-canvas)] text-[10px] font-mono text-[var(--text-muted)] hover:text-[var(--text-primary)]"
                            title="Remover teto"
                          >
                            Limpar
                          </button>
                        )}
                      </div>
                    </div>
                  </div>
                )}
              </div>
            )}
          </div>
        )}

        <div className="mt-3 p-3 rounded-lg bg-[var(--bg-subtle)] border border-[var(--border-subtle)] flex gap-2 text-[11px] text-[var(--text-secondary)] leading-snug">
          <Info size={14} className="shrink-0 mt-0.5" style={{ color: "var(--azure)" }} />
          <span>
            <strong>Unidade de contagem:</strong> {UNITS.find((u) => u.id === value.unit)?.hint} {example}
          </span>
        </div>
      </div>
      )}

      {showMatch && value.mode !== "split" && (
        <div>
          <Label icon={<Users size={14} />} text="Quem marca os pontos?" />
          <div className="seg">
            {UNITS.map((u) => (
              <button
                key={u.id}
                type="button"
                className="seg-item"
                data-on={value.unit === u.id}
                disabled={disabled}
                onClick={() => set({ unit: u.id })}
                title={u.hint}
              >
                {u.id === "team" ? <Shield size={14} /> : <Users size={14} />}
                {u.label}
              </button>
            ))}
          </div>
        </div>
      )}

      {showTournament && (
      <div>
        <Label icon={<Trophy size={14} />} text="Como se vence o torneio?" />
        <div className="seg mb-3">
          {VICTORIES.map((v) => {
            if (closed && v.id !== "wins") return null;
            return (
              <button
                key={v.id}
                type="button"
                className="seg-item"
                data-on={value.victory === v.id}
                disabled={disabled}
                onClick={() => set({ victory: v.id })}
                title={v.hint}
              >
                {v.label}
              </button>
            );
          })}
        </div>

        {!closed && value.victory !== "rounds" && (
          <div className="ml-1">
            <Label
              text="Alvo de vitórias/pontos"
              trailing={<span className="font-mono text-sm font-black" style={{ color: "var(--felt)" }}>{value.target_wins}</span>}
            />
            <NumberStepper
              value={value.target_wins}
              min={1}
              max={SCORE_MAX}
              steps={[5, 1]}
              disabled={disabled}
              onChange={(v) => set({ target_wins: v })}
              presets={[3, 5, 7, 10, 15]}
            />
          </div>
        )}
      </div>
      )}

      {showTournament && (value.victory === "points" || value.victory === "rounds") && (
        <div>
          <Label icon={<Handshake size={14} />} text="Tabela de pontos (Vitória / Empate / Derrota)" />
          <div className="grid grid-cols-3 gap-2">
            {POINT_KEYS.map(([key, label, hue]) => (
              <div key={key} className="rounded-lg surface-subtle p-2">
                <div className="text-[10px] font-mono uppercase tracking-wider mb-1.5" style={{ color: hue }}>
                  {label}
                </div>
                <div className="flex items-center gap-1">
                  <button
                    type="button"
                    disabled={disabled || value[key] <= 0}
                    onClick={() => set({ [key]: clamp(value[key] - 1, 0, POINTS_MAX) })}
                    className="w-7 h-7 rounded border border-[var(--border-subtle)] grid place-items-center disabled:opacity-25 hover:bg-[var(--bg-hover)]"
                    aria-label={`Menos um ponto por ${label.toLowerCase()}`}
                  >
                    −
                  </button>
                  <input
                    type="number"
                    min={0}
                    max={POINTS_MAX}
                    value={value[key]}
                    disabled={disabled}
                    onChange={(e) => set({ [key]: clamp(Number(e.target.value), 0, POINTS_MAX) })}
                    className="flex-1 min-w-0 h-7 text-center font-mono text-sm font-black rounded border border-[var(--border-strong)] bg-[var(--bg-canvas)] focus:outline-none tabular-nums"
                  />
                  <button
                    type="button"
                    disabled={disabled || value[key] >= POINTS_MAX}
                    onClick={() => set({ [key]: clamp(value[key] + 1, 0, POINTS_MAX) })}
                    className="w-7 h-7 rounded border border-[var(--border-subtle)] grid place-items-center disabled:opacity-25 hover:bg-[var(--bg-hover)]"
                    aria-label={`Mais um ponto por ${label.toLowerCase()}`}
                  >
                    +
                  </button>
                </div>
              </div>
            ))}
          </div>
          <p className="text-[11px] text-[var(--text-muted)] mt-2 leading-snug">
            Regra: O valor da vitória deve ser sempre ≥ empate ≥ derrota, e ganhar tem de valer mais do que perder.
          </p>
        </div>
      )}

      {showMatch && !closed && (
        <div className="space-y-3 pt-2 border-t border-[var(--border-subtle)]">
          <div className="flex items-start justify-between gap-3">
            <div className="min-w-0">
              <div className="text-sm font-bold flex items-center gap-1.5"><Handshake size={14} /> Permitir empates</div>
              <p className="text-[11px] text-[var(--text-muted)] mt-1 leading-snug">
                {value.allow_draws
                  ? `Um empate vale ${value.draw_points} ponto(s) para cada lado.`
                  : "O jogo tem de ter um vencedor. Empates serão rejeitados."}
              </p>
            </div>
            <button
              type="button"
              className="switch shrink-0"
              data-on={value.allow_draws}
              disabled={disabled}
              onClick={() => set({ allow_draws: !value.allow_draws })}
              aria-pressed={value.allow_draws}
              aria-label="Permitir empates"
            />
          </div>

          <div className="flex items-start justify-between gap-3 pt-2 border-t border-[var(--border-subtle)]">
            <div className="min-w-0">
              <div className="text-sm font-bold flex items-center gap-1.5">
                <Shield size={14} style={{ color: "var(--azure)" }} /> Permitir Soft Draw (Admin Override)
              </div>
              <p className="text-[11px] text-[var(--text-muted)] mt-1 leading-snug">
                Permite ao administrador fechar manualmente um jogo ou prolongamento empatado como empate ({value.draw_points} pt).
              </p>
            </div>
            <button
              type="button"
              className="switch shrink-0"
              data-on={Boolean(value.allow_soft_draw)}
              disabled={disabled}
              onClick={() => set({ allow_soft_draw: !value.allow_soft_draw })}
              aria-pressed={Boolean(value.allow_soft_draw)}
              aria-label="Permitir Soft Draw (Admin Override)"
            />
          </div>
        </div>
      )}
    </div>
  );
}

function Label({ icon, text, trailing }: { icon?: React.ReactNode; text: string; trailing?: React.ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-2 mb-2">
      <span className="text-xs font-bold uppercase tracking-wider text-[var(--text-secondary)] flex items-center gap-1.5">
        {icon}
        {text}
      </span>
      {trailing}
    </div>
  );
}

function NumberStepper({
  value,
  min,
  max,
  steps,
  presets,
  disabled,
  onChange,
}: {
  value: number;
  min: number;
  max: number;
  steps: [number, number];
  presets: number[];
  disabled?: boolean;
  onChange: (v: number) => void;
}) {
  const [big, small] = steps;
  const btn =
    "rounded-md border border-[var(--border-subtle)] bg-[var(--bg-subtle)] hover:bg-[var(--bg-hover)] font-mono text-[11px] font-bold disabled:opacity-25";
  return (
    <div>
      <div className="flex items-center gap-1.5">
        <button
          type="button"
          disabled={disabled || value <= min}
          onClick={() => onChange(clamp(value - big, min, max))}
          className={`w-11 h-9 ${btn}`}
          aria-label={`Menos ${big}`}
        >
          −{big}
        </button>
        <button
          type="button"
          disabled={disabled || value <= min}
          onClick={() => onChange(clamp(value - small, min, max))}
          className={`w-9 h-9 ${btn}`}
          aria-label={`Menos ${small}`}
        >
          −{small}
        </button>
        <input
          type="number"
          min={min}
          max={max}
          value={value}
          disabled={disabled}
          onChange={(e) => onChange(clamp(Number(e.target.value), min, max))}
          className="flex-1 min-w-0 h-9 text-center font-mono text-base font-black rounded-md border border-[var(--border-strong)] bg-[var(--bg-canvas)] focus:outline-none focus:border-[var(--felt)] tabular-nums"
        />
        <button
          type="button"
          disabled={disabled || value >= max}
          onClick={() => onChange(clamp(value + small, min, max))}
          className={`w-9 h-9 ${btn}`}
          aria-label={`Mais ${small}`}
        >
          +{small}
        </button>
        <button
          type="button"
          disabled={disabled || value >= max}
          onClick={() => onChange(clamp(value + big, min, max))}
          className={`w-11 h-9 ${btn}`}
          aria-label={`Mais ${big}`}
        >
          +{big}
        </button>
      </div>
      <div className="flex gap-1 mt-2 flex-wrap">
        {presets.map((n) => (
          <button
            key={n}
            type="button"
            disabled={disabled}
            onClick={() => onChange(n)}
            className="h-6 px-2 rounded font-mono text-[10px] font-bold border transition disabled:opacity-30"
            style={{
              background: value === n ? "var(--text-primary)" : "var(--bg-subtle)",
              color: value === n ? "var(--bg-surface)" : "var(--text-secondary)",
              borderColor: "var(--border-subtle)",
            }}
          >
            {n}
          </button>
        ))}
      </div>
    </div>
  );
}
