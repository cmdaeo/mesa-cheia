import { useEffect, useState } from "react";
import { X, KeyRound, Copy, Check, Smartphone, Loader2, Clock } from "lucide-react";
import { api } from "../lib/api";
import type { TableConfig } from "../lib/types";
import { toast } from "../lib/toast";

interface Props {
  table: TableConfig;
  onClose: () => void;
}

export default function RefereePinModal({ table, onClose }: Props) {
  const [pin, setPin] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);
  const [duration, setDuration] = useState(3600);

  useEffect(() => {
    generatePin();
  }, []);

  async function generatePin() {
    setBusy(true);
    try {
      const p = await api.generateRefereePin(table.id, duration);
      setPin(p);
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }

  async function copyPin() {
    if (!pin) return;
    try {
      const url = `${window.location.origin}/referee?pin=${pin}&table=${table.id}`;
      await navigator.clipboard.writeText(url);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
      toast.success("Link copiado");
    } catch {
      toast.error("Não foi possível copiar");
    }
  }

  return (
    <div className="fixed inset-0 z-[110] grid place-items-center p-4" style={{ background: "var(--scrim)" }} onClick={onClose}>
      <div className="surface-overlay rounded-xl p-5 max-w-md w-full animate-rise" onClick={(e) => e.stopPropagation()}>
        <div className="flex items-center justify-between mb-4">
          <div className="flex items-center gap-2">
            <KeyRound size={18} style={{ color: "var(--wine)" }} />
            <h2 className="text-base font-bold">PIN de Árbitro · {table.name}</h2>
          </div>
          <button onClick={onClose} className="w-8 h-8 rounded grid place-items-center hover:bg-[var(--bg-hover)]">
            <X size={16} />
          </button>
        </div>

        <p className="text-xs text-[var(--text-secondary)] mb-4 leading-snug">
          Partilha este PIN com o árbitro da mesa. Ele poderá submeter o resultado diretamente do telemóvel, sem precisar de password de operador.
        </p>

        {busy ? (
          <div className="py-10 text-center">
            <Loader2 size={24} className="animate-spin mx-auto mb-2" style={{ color: "var(--wine)" }} />
            <p className="text-xs text-[var(--text-muted)]">A gerar PIN…</p>
          </div>
        ) : pin ? (
          <>
            <div className="rounded-xl p-6 text-center mb-4"
              style={{ background: "color-mix(in oklab, var(--wine) 10%, transparent)", border: "2px dashed var(--wine)" }}>
              <div className="text-[10px] font-mono uppercase tracking-widest text-[var(--text-muted)] mb-1">PIN de 4 dígitos</div>
              <div className="font-mono text-5xl font-black tracking-wider" style={{ color: "var(--wine)" }}>
                {pin}
              </div>
            </div>

            <div className="flex items-center gap-2 mb-4">
              <Clock size={14} className="text-[var(--text-muted)]" />
              <span className="text-xs text-[var(--text-secondary)]">Válido por:</span>
              <select value={duration} onChange={(e) => setDuration(Number(e.target.value))} className="field h-8 text-xs flex-1">
                <option value={1800}>30 minutos</option>
                <option value={3600}>1 hora</option>
                <option value={7200}>2 horas</option>
                <option value={14400}>4 horas</option>
                <option value={86400}>24 horas</option>
              </select>
            </div>

            <div className="flex gap-2">
              <button onClick={generatePin} className="btn flex-1">
                <KeyRound size={13} /> Gerar novo PIN
              </button>
              <button onClick={copyPin} className="btn btn-go flex-1">
                {copied ? <Check size={13} /> : <Copy size={13} />}
                {copied ? "Copiado" : "Copiar link"}
              </button>
            </div>

            <div className="mt-4 p-3 rounded-lg surface-subtle flex items-start gap-2">
              <Smartphone size={14} className="shrink-0 mt-0.5" style={{ color: "var(--azure)" }} />
              <p className="text-[11px] text-[var(--text-secondary)] leading-snug">
                O árbitro abre o link no telemóvel, vê o jogo atual da mesa e submete o marcador. O PIN é de uso único.
              </p>
            </div>
          </>
        ) : null}
      </div>
    </div>
  );
}