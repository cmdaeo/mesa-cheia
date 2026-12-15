import { create } from "zustand";
import { X, Check, AlertCircle, Info, Undo2 } from "lucide-react";

type Kind = "success" | "error" | "info";
interface Action { label: string; run: () => void }
interface Toast { id: number; kind: Kind; message: string; action?: Action }

interface State {
  toasts: Toast[];
  push: (kind: Kind, message: string, action?: Action, ms?: number) => void;
  dismiss: (id: number) => void;
}

let seq = 1;

export const useToast = create<State>((set) => ({
  toasts: [],
  push: (kind, message, action, ms = action ? 8000 : kind === "error" ? 6500 : 4000) => {
    const id = seq++;
    set((s) => ({ toasts: [...s.toasts.slice(-3), { id, kind, message, action }] }));
    window.setTimeout(() => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })), ms);
  },
  dismiss: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),
}));

export const toast = {
  success: (m: string) => useToast.getState().push("success", m),
  error: (m: string) => useToast.getState().push("error", m),
  info: (m: string) => useToast.getState().push("info", m),
  undo: (m: string, run: () => void) => useToast.getState().push("info", m, { label: "Desfazer", run }),
};

export function Toaster() {
  const { toasts, dismiss } = useToast();
  return (
    <div className="fixed bottom-4 right-4 z-[120] flex flex-col gap-2 pointer-events-none">
      {toasts.map((t) => {
        const Icon = t.kind === "success" ? Check : t.kind === "error" ? AlertCircle : Info;
        const tone = t.kind === "success" ? "var(--felt)" : t.kind === "error" ? "var(--clay)" : "var(--azure)";
        return (
          <div
            key={t.id}
            className="pointer-events-auto surface-overlay px-3.5 py-2.5 rounded-lg flex items-center gap-3 min-w-[280px] max-w-sm animate-toast"
            style={{ borderLeft: `3px solid ${tone}` }}
          >
            <Icon size={16} className="shrink-0" style={{ color: tone }} />
            <span className="flex-1 text-xs font-medium leading-snug">{t.message}</span>
            {t.action && (
              <button
                onClick={() => { t.action?.run(); dismiss(t.id); }}
                className="btn h-7 px-2 text-[11px]"
                style={{ color: tone, borderColor: tone }}
              >
                <Undo2 size={12} />{t.action.label}
              </button>
            )}
            <button onClick={() => dismiss(t.id)} className="opacity-45 hover:opacity-100 p-1" aria-label="Fechar">
              <X size={14} />
            </button>
          </div>
        );
      })}
    </div>
  );
}
