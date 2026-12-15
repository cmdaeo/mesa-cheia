import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { toast } from "../lib/toast";
import { Lock } from "lucide-react";
import { useAuth } from "../lib/auth";

export default function LoginModal({
  onClose,
  onSuccess,
}: {
  onClose: () => void;
  onSuccess: () => void;
}) {
  const [pw, setPw] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") onClose();
    }
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [onClose]);

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    if (!pw) return;
    setBusy(true);
    try {
      await api.login(pw);
      useAuth.getState().setAdmin(true);
      toast.success("Sessão iniciada");
      onSuccess();
    } catch {
      toast.error("Password incorreta");
    } finally {
      setBusy(false);
    }
  }

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="login-modal-title"
      className="fixed inset-0 bg-black/50 flex items-center justify-center p-4 z-50"
      onClick={onClose}
    >
      <form
        onSubmit={submit}
        onClick={(e) => e.stopPropagation()}
        className="surface-card rounded-lg p-5 max-w-sm w-full shadow-xl animate-rise"
      >
        <div className="flex items-center gap-2 mb-1">
          <Lock size={16} className="text-[var(--text-secondary)]" />
          <h2 id="login-modal-title" className="text-base font-bold">Acesso de Operador</h2>
        </div>
        <p className="text-xs text-[var(--text-secondary)] mb-4">
          Introduz a password definida no computador principal para gerir mesas e resultados.
        </p>
        <input
          type="password"
          autoFocus
          value={pw}
          onChange={(e) => setPw(e.target.value)}
          placeholder="Password"
          className="w-full h-10 px-3 rounded-md border border-[var(--border-strong)] bg-[var(--bg-canvas)] mb-4 text-sm focus:outline-none focus:border-[var(--wine)]"
        />
        <div className="flex justify-end gap-2">
          <button
            type="button"
            onClick={onClose}
            className="h-9 px-3 rounded-md border border-[var(--border-subtle)] text-xs font-medium hover:bg-[var(--bg-subtle)]"
          >
            Cancelar
          </button>
          <button
            type="submit"
            disabled={!pw || busy}
            className="h-9 px-4 rounded-md bg-[var(--text-primary)] text-[var(--bg-surface)] text-xs font-semibold disabled:opacity-40"
          >
            {busy ? "A validar…" : "Autenticar"}
          </button>
        </div>
      </form>
    </div>
  );
}
