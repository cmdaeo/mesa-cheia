import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { Play, ClipboardPaste, Users, Plus, Trash2, Settings2, AlertTriangle, Loader2 } from "lucide-react";
import { api } from "../lib/api";
import { getTournamentConfig, type Player, type TeamWithPlayers, type Tournament } from "../lib/types";
import { formatShape, isClosed, isIndividual, modeMeta, teamLabel } from "../lib/domain";
import { PLAYBOOK } from "../lib/playbook";
import AppShell from "../components/AppShell";
import FormatSimulator from "../components/FormatSimulator";
import ModePlaybook from "../components/ModePlaybook";
import { toast } from "../lib/toast";
import { useAuth } from "../lib/auth";

export default function Registration() {
  const { id } = useParams();
  const navigate = useNavigate();
  const tid = Number(id);
  const { isAdmin } = useAuth();

  const [t, setT] = useState<Tournament | null>(null);
  const [players, setPlayers] = useState<Player[]>([]);
  const [teams, setTeams] = useState<TeamWithPlayers[]>([]);
  const [members, setMembers] = useState<string[]>(["", ""]);
  const [teamName, setTeamName] = useState("");
  const [solo, setSolo] = useState("");
  const [bulk, setBulk] = useState("");
  const [bulkOpen, setBulkOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [loading, setLoading] = useState(true);
  const first = useRef<HTMLInputElement>(null);

  const cfg = useMemo(() => getTournamentConfig(t), [t]);
  const mode = t?.mode ?? "fixed_pairs";
  const meta = modeMeta(mode);
  const pb = PLAYBOOK[mode];
  const individual = isIndividual(mode);
  const size = cfg.team_size;
  /** Só knockout e liga aceitam pessoas avulsas e agrupam-nas no arranque. */
  const acceptsLoose = mode === "knockout" || mode === "league";

  const refresh = useCallback(async () => {
    try {
      const [tt, ps, ts] = await Promise.all([api.getTournament(tid), api.listPlayers(tid), api.listTeams(tid)]);
      setT(tt); setPlayers(ps); setTeams(ts);
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally { setLoading(false); }
  }, [tid]);

  useEffect(() => { if (Number.isFinite(tid) && tid > 0) refresh(); else setLoading(false); }, [tid, refresh]);
  useEffect(() => { setMembers((p) => Array.from({ length: size }, (_, i) => p[i] ?? "")); }, [size]);

  const loose = useMemo(() => {
    const used = new Set(teams.flatMap((x) => x.members.map((m) => m.player_id)));
    return players.filter((p) => !used.has(p.id));
  }, [players, teams]);

  const forecast = individual ? players.length : teams.length + (acceptsLoose ? Math.floor(loose.length / size) : 0);
  const shape = formatShape(mode, forecast, size, cfg.target_wins);

  const ready = individual
    ? players.length >= size * 2 && players.length % size === 0
    : teams.length >= 2 || (acceptsLoose && loose.length >= size * 2 && loose.length % size === 0);

  const readiness = useMemo(() => {
    if (individual) {
      if (players.length < size * 2) return `Faltam ${size * 2 - players.length} pessoa(s) para o mínimo de ${size * 2}`;
      if (players.length % size !== 0) return `O total tem de ser múltiplo de ${size} - falta(m) ${size - (players.length % size)}`;
      return `${shape.teams} equipas de ${size} prontas a sortear`;
    }
    if (teams.length >= 2) return `${teams.length} equipas inscritas - pronto a arrancar`;
    if (acceptsLoose && loose.length > 0) {
      if (loose.length % size !== 0) return `Avulsos: falta(m) ${size - (loose.length % size)} para fechar equipa`;
      if (loose.length < size * 2) return `Faltam ${size * 2 - loose.length} pessoa(s) avulsas`;
      return `${loose.length} pessoas avulsas formam ${Math.floor(loose.length / size)} equipas no arranque`;
    }
    return "Inscreve pelo menos 2 equipas";
  }, [individual, players.length, size, teams.length, acceptsLoose, loose.length, shape.teams]);

  async function guard(fn: () => Promise<unknown>, ok?: string) {
    setBusy(true);
    try { await fn(); if (ok) toast.success(ok); await refresh(); }
    catch (e) { toast.error(e instanceof Error ? e.message : String(e)); }
    finally { setBusy(false); }
  }

  async function addTeam(e: React.FormEvent) {
    e.preventDefault();
    const names = members.map((x) => x.trim());
    if (names.length !== size || names.some((x) => !x)) {
      toast.error(`Preenche os ${size} nomes da equipa`); return;
    }
    await guard(async () => {
      await api.addTeam(tid, names, teamName.trim() || null);
      setMembers(Array.from({ length: size }, () => ""));
      setTeamName("");
      first.current?.focus();
    }, "Equipa inscrita");
  }

  async function addSolo(e: React.FormEvent) {
    e.preventDefault();
    const n = solo.trim();
    if (!n) return;
    await guard(async () => { await api.addPlayer(tid, n); setSolo(""); first.current?.focus(); });
  }

  async function importBulk() {
    const lines = bulk.split("\n").map((l) => l.trim()).filter(Boolean);
    if (!lines.length) return;
    setBusy(true);
    let ok = 0, skipped = 0;
    try {
      for (const line of lines) {
        if (individual) { await api.addPlayer(tid, line); ok++; continue; }
        let label: string | null = null, body = line;
        if (line.includes("|")) { const [l, r] = line.split("|"); label = l.trim() || null; body = r; }
        const names = body.split(/[&,;\t]/).map((x) => x.trim()).filter(Boolean);
        if (names.length !== size) { skipped++; continue; }
        await api.addTeam(tid, names, label); ok++;
      }
      setBulk(""); setBulkOpen(false); await refresh();
      toast.success(`${ok} registo(s)${skipped ? ` · ${skipped} linha(s) ignorada(s)` : ""}`);
    } catch (e) { await refresh(); toast.error(e instanceof Error ? e.message : String(e)); }
    finally { setBusy(false); }
  }

  async function removeTeam(x: TeamWithPlayers) {
    const label = teamLabel(x), names = x.members.map((m) => m.name), saved = x.team.name;
    setTeams((l) => l.filter((y) => y.team.id !== x.team.id));
    try {
      await api.removeTeam(x.team.id);
      toast.undo(`"${label}" removida`, async () => {
        try { await api.addTeam(tid, names, saved); await refresh(); toast.success("Equipa reposta"); }
        catch (e) { toast.error(e instanceof Error ? e.message : String(e)); }
      });
      await refresh();
    } catch (e) { await refresh(); toast.error(e instanceof Error ? e.message : String(e)); }
  }

  async function removeSolo(p: Player) {
    setPlayers((l) => l.filter((y) => y.id !== p.id));
    try {
      await api.removePlayer(p.id);
      toast.undo(`"${p.name}" removido`, async () => {
        try { await api.addPlayer(tid, p.name); await refresh(); }
        catch (e) { toast.error(e instanceof Error ? e.message : String(e)); }
      });
      await refresh();
    } catch (e) { await refresh(); toast.error(e instanceof Error ? e.message : String(e)); }
  }

  async function start() {
    setBusy(true);
    try { await api.startTournament(tid); toast.success("Torneio iniciado"); navigate(`/tournament/${tid}`); }
    catch (e) { toast.error(e instanceof Error ? e.message : String(e)); }
    finally { setBusy(false); }
  }

  const list = individual ? players : teams;
  const locked = t?.status === "running" && isClosed(mode);

  return (
    <AppShell wide
      title={t?.name ?? "Inscrições"}
      subtitle={`${meta.label} · ${individual ? "pessoas" : `equipas de ${size}`} · ${teams.length} equipa(s), ${players.length} pessoa(s)`}
      showBack backTo={t?.status === "registration" ? "/" : `/tournament/${tid}`}
      actions={
        <div className="flex items-center gap-1.5">
          <button onClick={() => navigate(`/tournament/${tid}/manage`)} className="btn">
            <Settings2 size={14} /> <span className="hidden sm:inline">Gestão</span>
          </button>
          {t?.status === "registration" ? (
            <button onClick={start} disabled={!ready || busy || !isAdmin} className="btn btn-go">
              {busy ? <Loader2 size={13} className="animate-spin" /> : <Play size={13} />} Arrancar
            </button>
          ) : (
            <button onClick={() => navigate(`/tournament/${tid}`)} className="btn btn-solid"><Play size={13} /> Torneio</button>
          )}
        </div>
      }
    >
      <div className="grid grid-cols-1 xl:grid-cols-[1fr_352px] gap-5 items-start">
        <div className="space-y-4 min-w-0">
          {pb && (
            <div className="surface-card rounded-xl px-4 py-3 flex items-start gap-3">
              <span className="text-lg shrink-0">{meta.glyph}</span>
              <div className="min-w-0 text-[11px] leading-snug text-[var(--text-secondary)]">
                <b className="text-[var(--text-primary)]">{meta.label}.</b>{" "}
                {individual
                  ? `Inscreves pessoas. No arranque o sistema forma equipas de ${size} - o total tem de ser múltiplo de ${size}.`
                  : acceptsLoose
                  ? `Inscreves equipas de ${size}. Em alternativa, podes inscrever pessoas avulsas em múltiplo de ${size} e o sistema agrupa-as no arranque.`
                  : `Inscreves equipas já formadas, com exatamente ${size} pessoa(s) cada. Mínimo 2 equipas.`}
                {" "}{pb.pillars[2].detail}
              </div>
            </div>
          )}

          {locked && (
            <div className="surface-card rounded-xl px-4 py-3 flex items-start gap-3 text-[11px] leading-snug" style={{ borderColor: "var(--brass)" }}>
              <AlertTriangle size={14} className="shrink-0 mt-0.5" style={{ color: "var(--brass)" }} />
              <span className="text-[var(--text-secondary)]">
                <b>{meta.label}</b> tem quadro fechado. Para acrescentar equipas, vai à <b>Gestão</b> e reinicia os jogos ou muda o formato.
              </span>
            </div>
          )}

          <div className="surface-card rounded-xl p-4">
            <div className="flex items-center justify-between mb-3">
              <span className="text-xs font-mono uppercase tracking-wider text-[var(--text-secondary)] font-bold">
                {individual ? "Nova pessoa" : `Nova equipa de ${size}`}
              </span>
              <button type="button" onClick={() => setBulkOpen((v) => !v)}
                className="text-xs font-semibold text-[var(--text-secondary)] hover:text-[var(--text-primary)] flex items-center gap-1.5">
                <ClipboardPaste size={13} /> {bulkOpen ? "Fechar" : "Colar lista"}
              </button>
            </div>

            {individual ? (
              <form onSubmit={addSolo} className="flex gap-2">
                <input ref={first} value={solo} onChange={(e) => setSolo(e.target.value)} disabled={!isAdmin}
                  placeholder="Nome - Enter para inscrever" className="field flex-1" />
                <button type="submit" disabled={!isAdmin || busy || !solo.trim()} className="btn btn-solid h-10 px-4">
                  <Plus size={15} /> Inscrever
                </button>
              </form>
            ) : (
              <form onSubmit={addTeam} className="space-y-2">
                <input value={teamName} onChange={(e) => setTeamName(e.target.value)} disabled={!isAdmin || locked}
                  placeholder="Nome da equipa (opcional)" className="field font-semibold" />
                <div className="grid gap-2" style={{ gridTemplateColumns: "repeat(auto-fit, minmax(160px, 1fr))" }}>
                  {members.map((m, i) => (
                    <input key={i} ref={i === 0 ? first : undefined} value={m} disabled={!isAdmin || locked}
                      onChange={(e) => setMembers((p) => p.map((x, j) => (j === i ? e.target.value : x)))}
                      placeholder={`Pessoa ${i + 1}`} className="field" />
                  ))}
                </div>
                <button type="submit" disabled={!isAdmin || busy || locked} className="btn btn-solid w-full h-10">
                  <Plus size={15} /> Inscrever equipa de {size}
                </button>
              </form>
            )}

            {bulkOpen && (
              <div className="mt-4 pt-4 border-t border-[var(--border-subtle)] animate-rise">
                <p className="text-[11px] text-[var(--text-secondary)] mb-2">
                  {individual ? "Uma pessoa por linha." : `${size} nomes por linha separados por & , ; - opcional: Nome da Equipa | nomes`}
                </p>
                <textarea value={bulk} onChange={(e) => setBulk(e.target.value)} rows={5} disabled={!isAdmin}
                  placeholder={individual ? "João\nMaria\nPedro" : size === 2 ? "João & Maria\nPedro & Ana" : "Os Finos FC | Rui, Zé, Toni, Nuno, Hugo"}
                  className="field font-mono text-xs" />
                <div className="flex justify-end mt-2">
                  <button type="button" onClick={importBulk} disabled={!isAdmin || busy || !bulk.trim()} className="btn">Importar linhas</button>
                </div>
              </div>
            )}
          </div>

          <div className="flex items-center justify-between text-xs font-mono px-1 gap-3 flex-wrap">
            <span className="uppercase tracking-wider text-[var(--text-secondary)] font-bold">Inscritos ({list.length})</span>
            <span className="font-semibold" style={{ color: ready ? "var(--felt)" : "var(--brass)" }}>{readiness}</span>
          </div>

          {loading ? (
            <div className="surface-card rounded-xl py-14 text-center text-xs font-mono text-[var(--text-muted)]">A carregar…</div>
          ) : list.length === 0 ? (
            <div className="surface-card rounded-xl py-14 text-center text-[var(--text-muted)]">
              <Users size={30} className="mx-auto mb-2 opacity-35" />
              <p className="text-xs">Ninguém inscrito ainda.</p>
            </div>
          ) : individual ? (
            <div className="surface-card rounded-xl divide-y divide-[var(--border-subtle)] overflow-hidden">
              {players.map((p, i) => (
                <div key={p.id} className="flex items-center gap-3 px-4 py-2.5 text-sm">
                  <span className="w-7 text-xs font-mono text-[var(--text-muted)]">#{String(i + 1).padStart(2, "0")}</span>
                  <span className="font-semibold flex-1 truncate">{p.name}</span>
                  <button onClick={() => removeSolo(p)} disabled={!isAdmin || busy}
                    className="w-8 h-8 rounded-md grid place-items-center text-[var(--text-muted)] hover:text-[var(--clay)] hover:bg-[color-mix(in_oklab,var(--clay)_12%,transparent)] transition disabled:opacity-30" title="Remover">
                    <Trash2 size={14} />
                  </button>
                </div>
              ))}
            </div>
          ) : (
            <div className="surface-card rounded-xl divide-y divide-[var(--border-subtle)] overflow-hidden">
              {teams.map((x, i) => (
                <div key={x.team.id} className="flex items-start gap-3 px-4 py-3">
                  <span className="w-7 text-xs font-mono text-[var(--text-muted)] pt-1">#{String(i + 1).padStart(2, "0")}</span>
                  <div className="min-w-0 flex-1">
                    {x.team.name && <div className="text-sm font-bold truncate mb-1">{x.team.name}</div>}
                    <div className="flex flex-wrap gap-1">
                      {x.members.map((m) => <span key={m.player_id} className="px-2 py-0.5 rounded text-[11px] font-medium surface-subtle">{m.name}</span>)}
                    </div>
                  </div>
                  <button onClick={() => removeTeam(x)} disabled={!isAdmin || busy}
                    className="w-8 h-8 rounded-md grid place-items-center text-[var(--text-muted)] hover:text-[var(--clay)] hover:bg-[color-mix(in_oklab,var(--clay)_12%,transparent)] transition disabled:opacity-30 shrink-0" title="Remover">
                    <Trash2 size={14} />
                  </button>
                </div>
              ))}
            </div>
          )}

          {!individual && loose.length > 0 && (
            <div className="surface-card rounded-xl px-4 py-3">
              <div className="text-[10px] font-mono uppercase tracking-wider text-[var(--text-muted)] mb-2">
                {loose.length} pessoa(s) sem equipa
              </div>
              <div className="flex flex-wrap gap-1.5">
                {loose.map((p) => <span key={p.id} className="chip" style={{ color: "var(--brass)" }}>{p.name}</span>)}
              </div>
              <p className="text-[11px] text-[var(--text-secondary)] mt-2 leading-snug">
                {acceptsLoose
                  ? teams.length >= 2
                    ? "Já há equipas inscritas - estes avulsos serão ignorados no arranque."
                    : `Serão agrupados em equipas de ${size} no arranque, se o total for múltiplo de ${size}.`
                  : "Este formato não agrupa avulsos. Inscreve-os como equipa, ou muda o formato na Gestão."}
              </p>
            </div>
          )}
        </div>

        <aside className="space-y-4 xl:sticky xl:top-20">
          <FormatSimulator mode={mode} teamSize={size} targetWins={cfg.target_wins}
            participants={forecast || (individual ? size * 4 : 4)}
            onParticipants={() => {}} compact readOnly />
          <ModePlaybook mode={mode} teamSize={size} participants={forecast} scoring={cfg.scoring} compact />
        </aside>
      </div>
    </AppShell>
  );
}