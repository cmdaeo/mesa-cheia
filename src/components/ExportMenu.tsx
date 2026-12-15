import { useEffect, useRef, useState } from "react";
import { Download, Database, FileText, FileJson, Loader2 } from "lucide-react";
import { api, isDesktop } from "../lib/api";
import { toast } from "../lib/toast";
import { useAuth } from "../lib/auth";

export default function ExportMenu({
  tournamentId,
  tournamentName,
}: {
  tournamentId: number;
  tournamentName: string;
}) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const ref = useRef<HTMLDivElement>(null);
  const { isAdmin } = useAuth();
  const canBackup = isDesktop || isAdmin;

  useEffect(() => {
    if (!open) return;
    function onDown(e: MouseEvent) {
      if (ref.current && !ref.current.contains(e.target as Node)) setOpen(false);
    }
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") setOpen(false);
    }
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);

  const safeName =
    tournamentName
      .normalize("NFD")
      .replace(/[\u0300-\u036f]/g, "")
      .replace(/[^a-zA-Z0-9]+/g, "_")
      .replace(/^_|_$/g, "")
      .slice(0, 48) || "torneio";

  function download(filename: string, content: string, mime: string) {
    const blob = new Blob([content], { type: mime });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  async function run(kind: "csv" | "json" | "backup") {
    setBusy(kind);
    try {
      if (kind === "csv") {
        download(`${safeName}.csv`, await api.exportTournamentCsv(tournamentId), "text/csv;charset=utf-8");
        toast.success("CSV exportado");
      } else if (kind === "json") {
        download(
          `${safeName}.json`,
          await api.exportTournamentJson(tournamentId),
          "application/json"
        );
        toast.success("JSON exportado");
      } else {
        const path = await api.manualBackup();
        toast.success(`Backup criado: ${path.split(/[/\\]/).pop()}`);
      }
      setOpen(false);
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(null);
    }
  }

  const Item = ({
    kind,
    icon,
    label,
  }: {
    kind: "csv" | "json" | "backup";
    icon: React.ReactNode;
    label: string;
  }) => (
    <button
      type="button"
      onClick={() => run(kind)}
      disabled={!!busy}
      className="w-full text-left px-3 py-2 text-xs rounded-md hover:bg-[var(--bg-hover)] flex items-center gap-2 text-[var(--text-secondary)] disabled:opacity-50 transition"
    >
      {icon}
      <span className="flex-1">{label}</span>
      {busy === kind && <Loader2 size={12} className="animate-spin" />}
    </button>
  );

  return (
    <div className="relative" ref={ref}>
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        aria-expanded={open}
        aria-haspopup="menu"
        className="btn"
        title="Exportar e cópias de segurança"
      >
        <Download size={14} />
        <span className="hidden sm:inline">Exportar</span>
      </button>
      {open && (
        <div role="menu" className="absolute right-0 mt-1 w-60 rounded-lg surface-overlay z-50 p-1 animate-rise">
          <Item kind="csv" icon={<FileText size={13} />} label="Classificação + jogos (CSV)" />
          <Item kind="json" icon={<FileJson size={13} />} label="Arquivo completo (JSON)" />
          {canBackup && (
            <>
              <div className="my-1 border-t border-[var(--border-subtle)]" />
              <Item kind="backup" icon={<Database size={13} />} label="Backup manual da base" />
            </>
          )}
        </div>
      )}
    </div>
  );
}
