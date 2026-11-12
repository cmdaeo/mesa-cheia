import { useEffect, useState } from "react";
import { QRCodeSVG } from "qrcode.react";
import { api, isDesktop } from "../lib/api";
import type { RemoteInfo } from "../lib/api-tauri";
import { wsUrlDesktop, SyncSocket } from "../lib/ws";
import type { Tournament } from "../lib/types";
import AppShell from "../components/AppShell";
import { toast } from "../lib/toast";
import { Radio, ShieldCheck } from "lucide-react";
import { useAuth } from "../lib/auth";
import { useParams } from "react-router-dom";

export default function Session() {
  const { id } = useParams();
  const selectedTid = id ? Number(id) : null;
  const [info, setInfo] = useState<RemoteInfo | null>(null);
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [, setError] = useState<string | null>(null); // <--- ADICIONADO
  const [, setEditingPassword] = useState(false); // <--- ADICIONADO
  const [socketRef, setSocketRef] = useState<SyncSocket | null>(null);
  const [tournaments, setTournaments] = useState<Tournament[]>([]);

  async function refresh() {
    try {
      const i = await api.getRemoteInfo();
      setInfo(i);
      const ts = await api.listTournaments().catch(() => []);
      setTournaments(ts);
    } catch (e) {
      toast.error(String(e));
    }
  }

  useEffect(() => {
    if (!isDesktop) return;
    refresh();
  }, []);

  async function start() {
    setBusy(true);
    try {
      const i = await api.startRemoteServer(8080);
      setInfo(i);
      if (i.running && i.port) {
        const sock = new SyncSocket(wsUrlDesktop(i.port), () => { });
        sock.connect();
        setSocketRef(sock);
      }
      toast.success("Servidor local iniciado");
    } catch (e) {
      toast.error(String(e));
    } finally {
      setBusy(false);
    }
  }

  async function stop() {
    setBusy(true);
    try {
      socketRef?.close();
      setSocketRef(null);
      await api.stopRemoteServer();
      await refresh();
      toast.info("Servidor local desligado");
    } finally {
      setBusy(false);
    }
  }

  async function savePassword() {
    setBusy(true);
    setError(null);
    try {
      await api.setAdminPassword(password);
      setPassword("");
      setEditingPassword(false);
      await refresh();
      useAuth.getState().refresh();
      toast.success("Password alterada. Todos os dispositivos foram desconectados.");
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  if (!isDesktop) {
    return (
      <AppShell title="Acesso Remoto" showBack>
        <div className="surface-card rounded-lg p-6 text-xs text-[var(--text-secondary)]">
          A configuração do servidor remoto só está disponível no computador principal.
        </div>
      </AppShell>
    );
  }

  const selectedTournament =
    selectedTid && Number.isFinite(selectedTid)
      ? tournaments.find((t) => t.id === selectedTid) ?? null
      : tournaments.find((t) => t.status === "running") ?? null;

  const base =
    info?.running && info.ip && info.port
      ? `http://${info.ip}:${info.port}`
      : null;

  const url = base
    ? selectedTournament
      ? `${base}/tournament/${selectedTournament.id}`
      : `${base}/`
    : null;

  return (
    <AppShell
      title={
        selectedTournament
          ? `Acesso Remoto - ${selectedTournament.name}`
          : "Acesso Remoto (Wi-Fi Local)"
      }
      subtitle="Permite consultar ou gerir este torneio em telemóveis na mesma rede"
      showBack
      backTo={selectedTournament ? `/tournament/${selectedTournament.id}` : "/"}
    >
      <div className="grid grid-cols-1 md:grid-cols-2 gap-6">
        {/* Coluna 1: Estado do Servidor & Password */}
        <div className="space-y-6">
          <section className="surface-card rounded-lg p-5">
            <div className="flex items-center justify-between mb-3">
              <div className="flex items-center gap-2">
                <Radio size={16} className="text-[var(--brand-wine)]" />
                <h2 className="text-sm font-bold">Servidor na Rede Local</h2>
              </div>
              <span
                className={`text-[10px] font-mono uppercase px-2 py-0.5 rounded border ${info?.running
                    ? "border-[#1b6e44]/40 bg-[#1b6e44]/10 text-[#1b6e44] dark:text-[#4ade80]"
                    : "surface-subtle text-[var(--text-muted)]"
                  }`}
              >
                {info?.running ? "Ativo" : "Desligado"}
              </span>
            </div>

            <p className="text-xs text-[var(--text-secondary)] mb-4 leading-relaxed">
              Quando ativo, qualquer pessoa ligada ao Wi-Fi do espaço pode ver a classificação no telemóvel.
            </p>

            {info?.running ? (
              <button
                onClick={stop}
                disabled={busy}
                className="h-9 px-4 rounded-md border border-red-600/40 text-red-600 hover:bg-red-500/10 text-xs font-semibold transition"
              >
                Desligar Servidor
              </button>
            ) : (
              <button
                onClick={start}
                disabled={busy}
                className="h-9 px-4 rounded-md bg-[#1b6e44] hover:bg-[#155836] text-white text-xs font-semibold transition"
              >
                Ligar Servidor (Porta 8080)
              </button>
            )}
          </section>

          <section className="surface-card rounded-lg p-5">
            <div className="flex items-center gap-2 mb-2">
              <ShieldCheck size={16} className="text-[var(--text-secondary)]" />
              <h2 className="text-sm font-bold">Password de Operador</h2>
            </div>
            <p className="text-xs text-[var(--text-secondary)] mb-3">
              {info?.has_password
                ? "Password configurada. Podes alterá-la abaixo se necessário."
                : "Define uma password (mín. 4 caracteres) para poderes lançar resultados pelo telemóvel."}
            </p>

            <form onSubmit={savePassword} className="flex gap-2">
              <input
                type="password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                placeholder={info?.has_password ? "Nova password" : "Definir password"}
                className="flex-1 h-9 px-3 rounded-md border border-[var(--border-strong)] bg-[var(--bg-canvas)] text-xs focus:outline-none"
              />
              <button
                type="submit"
                disabled={password.length < 4 || busy}
                className="h-9 px-4 rounded-md bg-[var(--text-primary)] text-[var(--bg-surface)] text-xs font-semibold disabled:opacity-40"
              >
                Guardar
              </button>
            </form>
          </section>
        </div>

        {/* Coluna 2: QR Code */}
        <section className="surface-card rounded-lg p-6 flex flex-col items-center justify-center text-center">
          {url ? (
            <>
              <div className="p-4 bg-white rounded-lg border border-stone-200 mb-4">
                <QRCodeSVG value={url} size={180} />
              </div>
              <div className="text-xs font-mono font-bold mb-1 break-all">
                {url}
              </div>
              <p className="text-xs text-[var(--text-secondary)]">
                {selectedTournament
                  ? `Aponta a câmara do telemóvel para abrir "${selectedTournament.name}".`
                  : "Seleciona um torneio primeiro para gerar o acesso."}
              </p>
            </>
          ) : (
            <div className="py-12 text-xs font-mono text-[var(--text-muted)]">
              Liga o servidor local para gerar o código QR de acesso.
            </div>
          )}
        </section>
      </div>
    </AppShell>
  );
}