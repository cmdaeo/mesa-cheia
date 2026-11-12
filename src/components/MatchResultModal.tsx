import { useEffect } from "react";
import type { Match } from "../lib/types";

interface Props {
  match: Match;
  teamAName: string;
  teamBName: string;
  onClose: () => void;
  onSubmit: (match_id: number, type: string, a?: number, b?: number) => void;
}

export default function MatchResultModal({
  match,
  teamAName,
  teamBName,
  onClose,
  onSubmit,
}: Props) {
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") onClose();
      if (e.key === "1") onSubmit(match.id, "normal");
      if (e.key === "2") onSubmit(match.id, "bandeira");
      if (e.key === "3") onSubmit(match.id, "capote");
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [match.id, onClose, onSubmit]);

  return (
    <div
      className="fixed inset-0 bg-black/80 backdrop-blur-sm flex items-center justify-center p-4 z-50"
      onClick={onClose}
    >
      <div
        className="bg-slate-900 rounded-3xl p-6 max-w-md w-full border border-slate-800 shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="text-xs text-slate-500 mb-1">
          Mesa {match.table_no} · Ronda {match.round}
        </div>
        <h2 className="text-2xl font-bold mb-6 leading-tight">
          {teamAName}
          <span className="text-slate-600 mx-2 text-lg">vs</span>
          {teamBName}
        </h2>

        <div className="space-y-3">
          <ResultButton
            onClick={() => onSubmit(match.id, "normal")}
            color="emerald"
            title="Vitória Normal"
            subtitle="Vitória por pontos"
            hint="1"
          />
          <ResultButton
            onClick={() => onSubmit(match.id, "bandeira")}
            color="orange"
            title="Bandeira"
            subtitle="120 - 0"
            hint="2"
          />
          <ResultButton
            onClick={() => onSubmit(match.id, "capote")}
            color="red"
            title="Capote"
            subtitle="40 - 0"
            hint="3"
          />
        </div>

        <button
          onClick={onClose}
          className="w-full mt-4 text-sm text-slate-500 hover:text-slate-300 py-2"
        >
          Cancelar (Esc)
        </button>
      </div>
    </div>
  );
}

function ResultButton({
  onClick,
  color,
  title,
  subtitle,
  hint,
}: {
  onClick: () => void;
  color: "emerald" | "orange" | "red";
  title: string;
  subtitle: string;
  hint: string;
}) {
  const bg =
    color === "emerald"
      ? "bg-emerald-600 hover:bg-emerald-500"
      : color === "orange"
      ? "bg-orange-600 hover:bg-orange-500"
      : "bg-red-600 hover:bg-red-500";
  return (
    <button
      onClick={onClick}
      className={`${bg} w-full h-20 rounded-2xl flex items-center justify-between px-5 transition active:scale-[0.98]`}
    >
      <div className="text-left">
        <div className="text-lg font-bold">{title}</div>
        <div className="text-xs opacity-80 font-mono">{subtitle}</div>
      </div>
      <span className="text-2xl opacity-40 font-mono">{hint}</span>
    </button>
  );
}