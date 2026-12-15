import { useEffect, useState } from "react";
import { AlertTriangle, Check, Loader2, Pencil, X } from "lucide-react";

interface ConfirmModalProps {
  title: string;
  message: string;
  confirmLabel?: string;
  cancelLabel?: string;
  tone?: "danger" | "warn" | "felt" | "azure";
  busy?: boolean;
  onConfirm: () => void | Promise<void>;
  onCancel: () => void;
}

export function ConfirmModal({
  title,
  message,
  confirmLabel = "Confirmar",
  cancelLabel = "Cancelar",
  tone = "warn",
  busy = false,
  onConfirm,
  onCancel,
}: ConfirmModalProps) {
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape" && !busy) onCancel();
    }
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [busy, onCancel]);

  const hue =
    tone === "danger"
      ? "var(--clay)"
      : tone === "felt"
      ? "var(--felt)"
      : tone === "azure"
      ? "var(--azure)"
      : "var(--brass)";

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="confirm-modal-title"
      className="fixed inset-0 z-[120] grid place-items-center p-4"
      style={{ background: "var(--scrim)" }}
      onClick={() => !busy && onCancel()}
    >
      <div
        className="surface-overlay rounded-xl p-5 max-w-md w-full animate-rise"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-start justify-between gap-3 mb-3">
          <div className="flex items-center gap-2 min-w-0">
            <AlertTriangle size={18} className="shrink-0" style={{ color: hue }} />
            <h2 id="confirm-modal-title" className="text-base font-bold truncate">
              {title}
            </h2>
          </div>
          <button
            type="button"
            disabled={busy}
            onClick={onCancel}
            aria-label="Fechar"
            className="w-7 h-7 rounded grid place-items-center hover:bg-[var(--bg-hover)] shrink-0 disabled:opacity-40"
          >
            <X size={15} />
          </button>
        </div>
        <p className="text-xs text-[var(--text-secondary)] leading-relaxed whitespace-pre-line mb-5">
          {message}
        </p>
        <div className="flex justify-end gap-2">
          <button type="button" disabled={busy} onClick={onCancel} className="btn">
            {cancelLabel}
          </button>
          <button
            type="button"
            disabled={busy}
            onClick={onConfirm}
            className={tone === "danger" ? "btn btn-danger" : "btn btn-go"}
          >
            {busy ? <Loader2 size={13} className="animate-spin" /> : <Check size={13} />}
            {confirmLabel}
          </button>
        </div>
      </div>
    </div>
  );
}

interface PromptModalProps {
  title: string;
  message?: string;
  label?: string;
  defaultValue?: string;
  placeholder?: string;
  confirmLabel?: string;
  cancelLabel?: string;
  busy?: boolean;
  onConfirm: (value: string) => void | Promise<void>;
  onCancel: () => void;
}

export function PromptModal({
  title,
  message,
  label,
  defaultValue = "",
  placeholder = "",
  confirmLabel = "Confirmar",
  cancelLabel = "Cancelar",
  busy = false,
  onConfirm,
  onCancel,
}: PromptModalProps) {
  const [value, setValue] = useState(defaultValue);

  useEffect(() => {
    setValue(defaultValue);
  }, [defaultValue]);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape" && !busy) onCancel();
    }
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [busy, onCancel]);

  function submit(e: React.FormEvent) {
    e.preventDefault();
    const trimmed = value.trim();
    if (!trimmed || busy) return;
    onConfirm(trimmed);
  }

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="prompt-modal-title"
      className="fixed inset-0 z-[120] grid place-items-center p-4"
      style={{ background: "var(--scrim)" }}
      onClick={() => !busy && onCancel()}
    >
      <form
        onSubmit={submit}
        onClick={(e) => e.stopPropagation()}
        className="surface-overlay rounded-xl p-5 max-w-md w-full animate-rise"
      >
        <div className="flex items-start justify-between gap-3 mb-2">
          <div className="flex items-center gap-2 min-w-0">
            <Pencil size={16} className="shrink-0" style={{ color: "var(--azure)" }} />
            <h2 id="prompt-modal-title" className="text-base font-bold truncate">
              {title}
            </h2>
          </div>
          <button
            type="button"
            disabled={busy}
            onClick={onCancel}
            aria-label="Fechar"
            className="w-7 h-7 rounded grid place-items-center hover:bg-[var(--bg-hover)] shrink-0 disabled:opacity-40"
          >
            <X size={15} />
          </button>
        </div>

        {message && (
          <p className="text-xs text-[var(--text-secondary)] leading-relaxed mb-3">
            {message}
          </p>
        )}

        {label && (
          <label className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)] block mb-1.5">
            {label}
          </label>
        )}

        <input
          type="text"
          autoFocus
          value={value}
          onChange={(e) => setValue(e.target.value)}
          placeholder={placeholder}
          disabled={busy}
          className="field mb-5"
        />

        <div className="flex justify-end gap-2">
          <button type="button" disabled={busy} onClick={onCancel} className="btn">
            {cancelLabel}
          </button>
          <button type="submit" disabled={!value.trim() || busy} className="btn btn-go">
            {busy ? <Loader2 size={13} className="animate-spin" /> : <Check size={13} />}
            {confirmLabel}
          </button>
        </div>
      </form>
    </div>
  );
}
