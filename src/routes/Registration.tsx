import { useEffect, useRef, useState } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { Play, ClipboardPaste, Users, Plus } from "lucide-react";
import { api } from "../lib/api";
import type { Player, TeamWithPlayers, Tournament } from "../lib/types";
import { toast } from "../lib/toast";
import AppShell from "../components/AppShell";

export default function Registration() {
  const { id } = useParams();
  const navigate = useNavigate();
  const tid = Number(id);
  const [tournament, setTournament] = useState<Tournament | null>(null);
  const [players, setPlayers] = useState<Player[]>([]);
  const [teams, setTeams] = useState<TeamWithPlayers[]>([]);
  const [nameA, setNameA] = useState("");
  const [nameB, setNameB] = useState("");
  const [bulk, setBulk] = useState<string>("");
  const [bulkOpen, setBulkOpen] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);

  const isFixedPairs = tournament?.mode === "fixed_pairs";
  const entries = isFixedPairs ? teams.length : players.length;
  const min = isFixedPairs ? 2 : 4;
  const needsEven = !isFixedPairs && entries % 2 !== 0;
  const canStart = entries >= min && !needsEven;

  async function refresh() {
    try {
      const [t, ps, ts] = await Promise.all([
        api.getTournament(tid),
        api.listPlayers(tid),
        api.listTeams(tid),
      ]);
      setTournament(t);
      setPlayers(ps);
      setTeams(ts);
    } catch (e) {
      toast.error(String(e));
    }
  }

  useEffect(() => {
    refresh();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tid]);

  async function addPair(e: React.FormEvent) {
    e.preventDefault();
    if (!nameA.trim() || !nameB.trim()) return;
    try {
      await api.addTeamPair(tid, nameA.trim(), nameB.trim());
      setNameA("");
      setNameB("");
      inputRef.current?.focus();
      refresh();
    } catch (e) {
      toast.error(String(e));
    }
  }

  async function addPlayer(e: React.FormEvent) {
    e.preventDefault();
    if (!nameA.trim()) return;
    try {
      await api.addPlayer(tid, nameA.trim());
      setNameA("");
      inputRef.current?.focus();
      refresh();
    } catch (e) {
      toast.error(String(e));
    }
  }

  async function addBulk() {
    const lines = bulk
      .split("\n")
      .map((l) => l.trim())
      .filter(Boolean);
    if (!lines.length) return;
    try {
      for (const line of lines) {
        if (isFixedPairs) {
          const [a, b] = line.split("&").map((s) => s.trim());
          if (a && b) await api.addTeamPair(tid, a, b);
        } else {
          await api.addPlayer(tid, line);
        }
      }
      setBulk("");
      setBulkOpen(false);
      refresh();
      toast.success(`${lines.length} registo(s) adicionado(s)`);
    } catch (e) {
      toast.error(String(e));
    }
  }

  async function start() {
    try {
      await api.startTournament(tid);
      navigate(`/tournament/${tid}`);
    } catch (e) {
      toast.error(String(e));
    }
  }

  return (
    <AppShell
      title={tournament?.name ?? "Inscrições"}
      subtitle={
        isFixedPairs
          ? `${entries} dupla(s) · mín. ${min}`
          : `${entries} jogador(es) · mín. ${min} (nº par)`
      }
      showBack
      actions={
        <button
          onClick={start}
          disabled={!canStart}
          className="h-9 px-4 rounded-md bg-[#1b6e44] hover:bg-[#155836] text-white text-xs font-semibold disabled:opacity-35 flex items-center gap-1.5 transition"
        >
          <Play size={13} />
          <span>Arrancar Torneio</span>
        </button>
      }
    >
      {/* Barra de Entrada Rápida */}
      <div className="surface-card rounded-lg p-4 mb-6">
        <div className="flex items-center justify-between mb-3">
          <span className="text-xs font-mono uppercase tracking-wider text-[var(--text-secondary)] font-semibold">
            {isFixedPairs ? "Nova Dupla" : "Novo Jogador"}
          </span>
          <button
            type="button"
            onClick={() => setBulkOpen((v) => !v)}
            className="text-xs text-[var(--text-secondary)] hover:text-[var(--text-primary)] flex items-center gap-1.5 font-medium"
          >
            <ClipboardPaste size={13} />
            <span>{bulkOpen ? "Fechar lista em massa" : "Colar lista"}</span>
          </button>
        </div>

        {isFixedPairs ? (
          <form
            onSubmit={addPair}
            className="grid grid-cols-1 sm:grid-cols-[1fr_auto_1fr_auto] gap-2"
          >
            <input
              ref={inputRef}
              value={nameA}
              onChange={(e) => setNameA(e.target.value)}
              placeholder="Nome do Jogador 1"
              className="h-11 px-3.5 text-sm rounded-md bg-[var(--bg-canvas)] border border-[var(--border-strong)] focus:outline-none focus:border-[var(--brand-wine)]"
              autoFocus
            />
            <span className="text-xs font-mono text-[var(--text-muted)] self-center text-center px-1">
              &
            </span>
            <input
              value={nameB}
              onChange={(e) => setNameB(e.target.value)}
              placeholder="Nome do Jogador 2"
              className="h-11 px-3.5 text-sm rounded-md bg-[var(--bg-canvas)] border border-[var(--border-strong)] focus:outline-none focus:border-[var(--brand-wine)]"
            />
            <button
              type="submit"
              className="h-11 px-5 text-xs font-semibold rounded-md bg-[var(--text-primary)] text-[var(--bg-surface)] hover:opacity-90 flex items-center justify-center gap-1.5"
            >
              <Plus size={15} />
              <span>Inscrever</span>
            </button>
          </form>
        ) : (
          <form onSubmit={addPlayer} className="flex gap-2">
            <input
              ref={inputRef}
              value={nameA}
              onChange={(e) => setNameA(e.target.value)}
              placeholder="Nome do jogador (Enter para adicionar)"
              className="flex-1 h-11 px-3.5 text-sm rounded-md bg-[var(--bg-canvas)] border border-[var(--border-strong)] focus:outline-none focus:border-[var(--brand-wine)]"
              autoFocus
            />
            <button
              type="submit"
              className="h-11 px-5 text-xs font-semibold rounded-md bg-[var(--text-primary)] text-[var(--bg-surface)] hover:opacity-90 flex items-center gap-1.5"
            >
              <Plus size={15} />
              <span>Inscrever</span>
            </button>
          </form>
        )}

        {bulkOpen && (
          <div className="mt-4 pt-4 border-t border-[var(--border-subtle)]">
            <p className="text-xs text-[var(--text-secondary)] mb-2">
              {isFixedPairs
                ? "Uma dupla por linha no formato: Jogador A & Jogador B"
                : "Um jogador por linha:"}
            </p>
            <textarea
              value={bulk}
              onChange={(e) => setBulk(e.target.value)}
              placeholder={
                isFixedPairs
                  ? "João & Maria\nPedro & Ana\nRui & Sofia"
                  : "João\nMaria\nPedro\nAna"
              }
              rows={5}
              className="w-full px-3 py-2 rounded-md bg-[var(--bg-canvas)] border border-[var(--border-strong)] focus:outline-none font-mono text-xs"
            />
            <div className="flex justify-end mt-2">
              <button
                type="button"
                onClick={addBulk}
                className="h-9 px-4 text-xs font-semibold rounded-md surface-subtle hover:bg-[var(--bg-hover)]"
              >
                Importar Linhas
              </button>
            </div>
          </div>
        )}
      </div>

      {/* Estado de Prontidão */}
      <div className="flex items-center justify-between text-xs font-mono mb-2.5 px-1">
        <span className="uppercase tracking-wider text-[var(--text-secondary)] font-semibold">
          Inscritos ({entries})
        </span>
        {needsEven ? (
          <span className="text-amber-600 dark:text-amber-400">
            Adiciona mais 1 jogador para formar número par
          </span>
        ) : entries < min ? (
          <span className="text-[var(--text-muted)]">
            Faltam {min - entries} para o mínimo ({min})
          </span>
        ) : (
          <span className="text-[#1b6e44] dark:text-[#4ade80] font-semibold">
            Pronto para sortear Ronda 01
          </span>
        )}
      </div>

      {/* Lista Tabelada */}
      {entries === 0 ? (
        <div className="surface-card rounded-lg py-14 text-center text-[var(--text-muted)]">
          <Users size={32} className="mx-auto mb-2.5 opacity-40" />
          <p className="text-xs">Nenhum participante inscrito.</p>
        </div>
      ) : (
        <div className="surface-card rounded-lg divide-y divide-[var(--border-subtle)] overflow-hidden">
          {isFixedPairs
            ? teams.map((t, i) => (
                <div
                  key={t.team.id}
                  className="flex items-center gap-3 px-4 py-2.5 text-sm"
                >
                  <span className="w-7 text-xs font-mono text-[var(--text-muted)]">
                    #{String(i + 1).padStart(2, "0")}
                  </span>
                  <span className="font-semibold">{t.player_a_name}</span>
                  <span className="text-[var(--text-muted)] font-mono text-xs">
                    &
                  </span>
                  <span className="font-semibold">
                    {t.player_b_name ?? "?"}
                  </span>
                </div>
              ))
            : players.map((p, i) => (
                <div
                  key={p.id}
                  className="flex items-center gap-3 px-4 py-2.5 text-sm"
                >
                  <span className="w-7 text-xs font-mono text-[var(--text-muted)]">
                    #{String(i + 1).padStart(2, "0")}
                  </span>
                  <span className="font-semibold">{p.name}</span>
                </div>
              ))}
        </div>
      )}
    </AppShell>
  );
}