import { useCallback, useEffect, useState } from "react";
import { Plus, Trash2, Tag, RefreshCw, Loader2, ChevronUp, ChevronDown } from "lucide-react";
import { api } from "../lib/api";
import type { AutoAssignReport, TableConfig } from "../lib/types";
import { toast } from "../lib/toast";
import { ConfirmModal } from "./ConfirmDialog";
import AutoAssignRecapModal from "./AutoAssignRecapModal";

const TAG_PRESETS = [
  { id: "finals_only", label: "Apenas Finais", color: "var(--wine)" },
  { id: "final_capable", label: "Capaz p/ Finais", color: "var(--brass)" },
  { id: "semi_capable", label: "Capaz p/ Meias", color: "var(--azure)" },
  { id: "small_only", label: "Apenas Pequenas", color: "var(--violet)" },
  { id: "not_for_finals", label: "Não p/ Finais", color: "var(--clay)" },
];

interface Props {
  tournamentId: number;
  onAutoAssign?: () => void;
}

export default function TableManager({ tournamentId, onAutoAssign }: Props) {
  const [tables, setTables] = useState<TableConfig[]>([]);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState<string | null>(null);
  const [newName, setNewName] = useState("");
  const [newTags, setNewTags] = useState<string[]>([]);
  const [pendingDelete, setPendingDelete] = useState<TableConfig | null>(null);
  const [autoAssignPreview, setAutoAssignPreview] = useState<AutoAssignReport | null>(null);

  const refresh = useCallback(async () => {
    try {
      const list = await api.listTables(tournamentId);
      setTables(list.sort((a, b) => a.display_order - b.display_order));
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }, [tournamentId]);

  useEffect(() => {
    refresh();
  }, [refresh]);

  async function createTable(e: React.FormEvent) {
    e.preventDefault();
    if (!newName.trim()) return;
    setBusy("create");
    try {
      await api.createTable(tournamentId, {
        tournament_id: tournamentId,
        name: newName.trim(),
        tags: newTags,
        display_order: tables.length + 1,
      });
      setNewName("");
      setNewTags([]);
      toast.success("Mesa criada");
      refresh();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(null);
    }
  }

  async function confirmDeleteTable() {
    if (!pendingDelete) return;
    const id = pendingDelete.id;
    setPendingDelete(null);
    setBusy(`del-${id}`);
    try {
      await api.deleteTable(id);
      toast.success("Mesa apagada");
      refresh();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(null);
    }
  }

  async function moveTable(idx: number, dir: -1 | 1) {
    const target = idx + dir;
    if (target < 0 || target >= tables.length) return;
    const current = tables[idx];
    const swapWith = tables[target];
    setBusy(`move-${current.id}`);
    try {
      await Promise.all([
        api.updateTable(current.id, { display_order: swapWith.display_order }),
        api.updateTable(swapWith.id, { display_order: current.display_order }),
      ]);
      refresh();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(null);
    }
  }

  async function toggleTag(tableId: number, tag: string, active: boolean) {
    const t = tables.find((x) => x.id === tableId);
    if (!t) return;
    const tags = active ? [...t.tags, tag] : t.tags.filter((x) => x !== tag);
    setBusy(`tag-${tableId}`);
    try {
      await api.updateTable(tableId, { tags });
      refresh();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(null);
    }
  }

  async function handleAutoAssign() {
    setBusy("auto");
    try {
      const preview = await api.previewAutoAssign(tournamentId);
      setAutoAssignPreview(preview);
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(null);
    }
  }

  async function confirmAutoAssign() {
    setBusy("auto");
    try {
      const result = await api.autoAssignNext(tournamentId);
      const assigned = result?.assigned ?? [];
      if (assigned.length === 1) {
        toast.success(`Jogo #${assigned[0].match_id} atribuído à ${assigned[0].table_name}`);
      } else if (assigned.length > 1) {
        const summary = assigned.map((a) => `#${a.match_id} → ${a.table_name}`).join(", ");
        toast.success(`${assigned.length} jogos atribuídos (${summary})`);
      } else {
        const skipReason = result?.skipped?.[0]?.reason;
        toast.info(
          skipReason
            ? `Nenhum jogo atribuído: ${skipReason}`
            : "Nenhum jogo disponível para atribuir"
        );
      }
      setAutoAssignPreview(null);
      await refresh();
      onAutoAssign?.();
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(null);
    }
  }

  return (
    <div className="surface-card rounded-xl overflow-hidden">
      <div
        className="px-4 py-2.5 border-b border-[var(--border-subtle)] flex items-center justify-between gap-3"
        style={{ background: "color-mix(in oklab, var(--wine) 8%, var(--bg-subtle))" }}
      >
        <span className="flex items-center gap-2 text-xs font-bold" style={{ color: "var(--wine)" }}>
          <Tag size={14} /> Mesas & Atribuição Automática
        </span>
        <button type="button" onClick={handleAutoAssign} disabled={busy === "auto"} className="btn btn-go h-8">
          {busy === "auto" ? <Loader2 size={12} className="animate-spin" /> : <RefreshCw size={12} />}
          Auto-Atribuir Próximo
        </button>
      </div>

      <div className="p-4 space-y-3">
        <form onSubmit={createTable} className="space-y-2">
          <div className="flex gap-2 flex-wrap">
            <input
              value={newName}
              onChange={(e) => setNewName(e.target.value)}
              placeholder="Nome da mesa (ex: Campo Central)"
              className="field flex-1 min-w-[200px]"
            />
            <button type="submit" disabled={busy === "create" || !newName.trim()} className="btn btn-solid">
              {busy === "create" ? <Loader2 size={13} className="animate-spin" /> : <Plus size={13} />}
              Criar
            </button>
          </div>
          {newName.trim().length > 0 && (
            <div className="flex flex-wrap gap-1">
              {TAG_PRESETS.map((tag) => {
                const active = newTags.includes(tag.id);
                return (
                  <button
                    key={tag.id}
                    type="button"
                    onClick={() =>
                      setNewTags((prev) => (active ? prev.filter((x) => x !== tag.id) : [...prev, tag.id]))
                    }
                    className="h-6 px-2 rounded text-[10px] font-bold border transition"
                    style={{
                      background: active ? `color-mix(in oklab, ${tag.color} 20%, transparent)` : "transparent",
                      borderColor: active ? tag.color : "var(--border-subtle)",
                      color: active ? tag.color : "var(--text-muted)",
                    }}
                  >
                    {tag.label}
                  </button>
                );
              })}
            </div>
          )}
        </form>

        {loading ? (
          <div className="py-8 text-center text-xs text-[var(--text-muted)]">A carregar mesas…</div>
        ) : tables.length === 0 ? (
          <div className="py-8 text-center text-xs text-[var(--text-muted)]">
            Nenhuma mesa criada. O sistema usará números genéricos (Mesa 1, Mesa 2…).
          </div>
        ) : (
          <div className="space-y-2">
            {tables.map((t, idx) => (
              <div key={t.id} className="rounded-lg surface-subtle p-3">
                <div className="flex items-center gap-2 mb-2">
                  <div className="flex flex-col gap-0.5 text-[var(--text-muted)]">
                    <button
                      type="button"
                      onClick={() => moveTable(idx, -1)}
                      disabled={idx === 0 || !!busy}
                      aria-label="Mover mesa para cima"
                      className="hover:text-[var(--text-primary)] disabled:opacity-30"
                    >
                      <ChevronUp size={13} />
                    </button>
                    <button
                      type="button"
                      onClick={() => moveTable(idx, 1)}
                      disabled={idx === tables.length - 1 || !!busy}
                      aria-label="Mover mesa para baixo"
                      className="hover:text-[var(--text-primary)] disabled:opacity-30"
                    >
                      <ChevronDown size={13} />
                    </button>
                  </div>
                  <span className="font-bold text-sm flex-1 truncate">{t.name}</span>
                  <span className="text-[10px] font-mono text-[var(--text-muted)]">#{t.display_order}</span>
                  <button
                    type="button"
                    onClick={() => setPendingDelete(t)}
                    disabled={busy === `del-${t.id}`}
                    aria-label={`Apagar ${t.name}`}
                    className="w-7 h-7 rounded grid place-items-center text-[var(--text-muted)] hover:text-[var(--clay)] hover:bg-[color-mix(in_oklab,var(--clay)_12%,transparent)] transition disabled:opacity-30"
                  >
                    <Trash2 size={13} />
                  </button>
                </div>
                <div className="flex flex-wrap gap-1">
                  {TAG_PRESETS.map((tag) => {
                    const active = t.tags.includes(tag.id);
                    return (
                      <button
                        key={tag.id}
                        type="button"
                        onClick={() => toggleTag(t.id, tag.id, !active)}
                        disabled={busy === `tag-${t.id}`}
                        className="h-6 px-2 rounded text-[10px] font-bold border transition disabled:opacity-40"
                        style={{
                          background: active ? `color-mix(in oklab, ${tag.color} 20%, transparent)` : "transparent",
                          borderColor: active ? tag.color : "var(--border-subtle)",
                          color: active ? tag.color : "var(--text-muted)",
                        }}
                      >
                        {tag.label}
                      </button>
                    );
                  })}
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      {pendingDelete && (
        <ConfirmModal
          title={`Apagar "${pendingDelete.name}"?`}
          message="Os jogos atualmente atribuídos a esta mesa voltam a ficar sem mesa."
          confirmLabel="Apagar mesa"
          tone="danger"
          onCancel={() => setPendingDelete(null)}
          onConfirm={confirmDeleteTable}
        />
      )}
      {autoAssignPreview && (
        <AutoAssignRecapModal
          tables={tables}
          preview={autoAssignPreview}
          onConfirm={confirmAutoAssign}
          onCancel={() => setAutoAssignPreview(null)}
        />
      )}
    </div>
  );
}
