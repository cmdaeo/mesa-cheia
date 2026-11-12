import { create } from "zustand";
import { X, Check, AlertCircle, Info } from "lucide-react";

type ToastKind = "success" | "error" | "info";

interface Toast {
  id: number;
  kind: ToastKind;
  message: string;
}

interface ToastState {
  toasts: Toast[];
  push: (kind: ToastKind, message: string) => void;
  dismiss: (id: number) => void;
}

let nextId = 1;

export const useToast = create<ToastState>((set) => ({
  toasts: [],
  push: (kind, message) => {
    const id = nextId++;
    set((s) => ({ toasts: [...s.toasts, { id, kind, message }] }));
    setTimeout(() => {
      set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) }));
    }, 4000);
  },
  dismiss: (id) =>
    set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),
}));

export const toast = {
  success: (m: string) => useToast.getState().push("success", m),
  error: (m: string) => useToast.getState().push("error", m),
  info: (m: string) => useToast.getState().push("info", m),
};

export function Toaster() {
  const { toasts, dismiss } = useToast();
  return (
    <div className="fixed bottom-4 right-4 z-50 flex flex-col gap-2 pointer-events-none">
      {toasts.map((t) => {
        const Icon =
          t.kind === "success"
            ? Check
            : t.kind === "error"
            ? AlertCircle
            : Info;
        const indicator =
          t.kind === "success"
            ? "border-l-4 border-l-[#1b6e44] dark:border-l-[#248f59]"
            : t.kind === "error"
            ? "border-l-4 border-l-red-600"
            : "border-l-4 border-l-amber-600";
        return (
          <div
            key={t.id}
            className={`pointer-events-auto surface-card ${indicator} px-3.5 py-2.5 rounded-md shadow-lg flex items-center gap-3 min-w-[260px] max-w-sm animate-toast`}
          >
            <Icon size={16} className="shrink-0 opacity-80" />
            <span className="flex-1 text-xs font-medium">{t.message}</span>
            <button
              onClick={() => dismiss(t.id)}
              className="opacity-50 hover:opacity-100 p-1"
              aria-label="Fechar"
            >
              <X size={14} />
            </button>
          </div>
        );
      })}
    </div>
  );
}