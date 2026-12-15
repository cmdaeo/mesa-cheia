import { useEffect, useState } from "react";
import { QRCodeSVG } from "qrcode.react";
import { useParams } from "react-router-dom";
import { Radio, ShieldCheck, Copy, Check } from "lucide-react";
import { api, isDesktop } from "../lib/api";
import type { RemoteInfo, Tournament } from "../lib/types";
import AppShell from "../components/AppShell";
import { toast } from "../lib/toast";
import { useAuth } from "../lib/auth";

export default function Session() {
  const { id } = useParams();
  const selectedTid = id ? Number(id) : null;
  const [info, setInfo] = useState<RemoteInfo | null>(null);
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);
  const [tournaments, setTournaments] = useState<Tournament[]>([]);

  async function refresh() {
    try {
      setInfo(await api.getRemoteInfo());
      setTournaments(await api.listTournaments().catch(() => []));
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    }
  }

  useEffect(() => {
    refresh();
  }, []);

  async function start() {
    setBusy(true);
    try {
      setInfo(await api.startRemoteServer(8080));
      toast.success("Servidor local iniciado");
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }

  async function stop() {
    setBusy(true);
    try {
      await api.stopRemoteServer();
      await refresh();
      toast.info("Servidor local desligado");
    } finally {
      setBusy(false);
    }
  }

  async function savePassword(e: React.FormEvent) {
    e.preventDefault();
    if (password.length > 0 && password.length < 4) return;
    setBusy(true);
    try {
      await api.setAdminPassword(password);
      setPassword("");
      await refresh();
      useAuth.getState().refresh();
      toast.success(
        password
          ? "Password alterada. Todas as sessões remotas foram terminadas."
          : "Password removida - acesso livre ativado."
      );
    } catch (err) {
      toast.error(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  const selected =
    selectedTid && Number.isFinite(selectedTid)
      ? tournaments.find((t) => t.id === selectedTid) ?? null
      : tournaments.find((t) => t.status === "running") ?? null;

  const base =
    info?.running && info.ip && info.port
      ? `http://${info.ip}:${info.port}`
      : !isDesktop && typeof window !== "undefined"
      ? window.location.origin
      : null;

  const url = base ? (selected ? `${base}/tournament/${selected.id}?mobile=1` : `${base}/`) : null;
  const bigUrl = base && selected ? `${base}/tournament/${selected.id}/bigscreen` : null;

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      setTimeout(() => setCopied(false), 1600);
    } catch {
      toast.error("Não foi possível copiar");
    }
  }

  return (
    <AppShell
      title={selected ? `Acesso remoto - ${selected.name}` : "Acesso remoto (Wi-Fi local)"}
      subtitle="Consulta e operação do torneio a partir de qualquer telemóvel na mesma rede"
      showBack
      backTo={selected ? `/tournament/${selected.id}` : "/"}
    >
      <div className="grid grid-cols-1 md:grid-cols-2 gap-5">
        <div className="space-y-5">
          <section className="surface-card rounded-xl p-5">
            <div className="flex items-center justify-between mb-3">
              <div className="flex items-center gap-2">
                <Radio size={16} style={{ color: "var(--wine)" }} />
                <h2 className="text-sm font-bold">Servidor na rede local</h2>
              </div>
              <span className="chip" style={{ color: info?.running || !isDesktop ? "var(--felt)" : "var(--text-muted)" }}>
                {(info?.running || !isDesktop) && <span className="w-1.5 h-1.5 rounded-full bg-current animate-live" />}
                {info?.running || !isDesktop ? "Ativo" : "Desligado"}
              </span>
            </div>
            <p className="text-xs text-[var(--text-secondary)] mb-4 leading-relaxed">
              Quando ativo, qualquer pessoa ligada ao Wi-Fi do espaço pode ver a classificação
              no telemóvel. Só quem tiver a password de operador consegue lançar resultados.
            </p>
            {isDesktop ? (
              info?.running ? (
                <button onClick={stop} disabled={busy} className="btn" style={{ color: "var(--clay)", borderColor: "var(--clay)" }}>
                  Desligar servidor
                </button>
              ) : (
                <button onClick={start} disabled={busy} className="btn btn-go">
                  Ligar servidor (porta 8080)
                </button>
              )
            ) : (
              <div className="text-xs font-mono text-[var(--text-secondary)] surface-subtle rounded-lg px-3 py-2">
                Servidor web ativo em {typeof window !== "undefined" ? window.location.host : "localhost:3000"}
                {info?.ip ? ` (LAN: ${info.ip})` : ""}
              </div>
            )}
            {isDesktop && info?.running && info.port && (
              <div className="mt-3 font-mono text-[11px] text-[var(--text-muted)]">
                {info.ip}:{info.port}
              </div>
            )}
          </section>

          <section className="surface-card rounded-xl p-5">
            <div className="flex items-center gap-2 mb-2">
              <ShieldCheck size={16} className="text-[var(--text-secondary)]" />
              <h2 className="text-sm font-bold">Password de operador</h2>
            </div>
            <p className="text-xs text-[var(--text-secondary)] mb-3">
              {info?.has_password
                ? "Password configurada. Alterá-la termina todas as sessões remotas abertas."
                : "Define uma password (mínimo 4 caracteres) para poderes lançar resultados pelo telemóvel."}
            </p>
            <form onSubmit={savePassword} className="flex gap-2">
              <input
                type="password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                placeholder={info?.has_password ? "Nova password" : "Definir password"}
                className="field flex-1"
              />
              <button type="submit" disabled={password.length < 4 || busy} className="btn btn-solid h-[2.6rem]">
                Guardar
              </button>
            </form>
            {info?.has_password && (
              <button
                type="button"
                disabled={busy}
                onClick={async () => {
                  setBusy(true);
                  try {
                    await api.setAdminPassword("");
                    await refresh();
                    useAuth.getState().refresh();
                    toast.success("Password removida");
                  } catch (err) {
                    toast.error(err instanceof Error ? err.message : String(err));
                  } finally {
                    setBusy(false);
                  }
                }}
                className="btn h-8 mt-3 text-xs"
                style={{ color: "var(--clay)" }}
              >
                Remover password
              </button>
            )}
          </section>
        </div>

        <section className="surface-card rounded-xl p-6 flex flex-col items-center justify-center text-center">
          {url ? (
            <>
              <div className="p-4 bg-white rounded-xl border border-[var(--border-subtle)] mb-4">
                <QRCodeSVG value={url} size={186} />
              </div>
              <div className="text-xs font-mono font-bold mb-2 break-all">{url}</div>
              <div className="flex gap-2 mb-4">
                <button onClick={() => copy(url)} className="btn h-8">
                  {copied ? <Check size={12} /> : <Copy size={12} />}
                  {copied ? "Copiado" : "Copiar link"}
                </button>
                {bigUrl && (
                  <button onClick={() => copy(bigUrl)} className="btn h-8">
                    <Copy size={12} /> Link do painel
                  </button>
                )}
              </div>
              <p className="text-xs text-[var(--text-secondary)] leading-relaxed">
                {selected
                  ? `Aponta a câmara do telemóvel para abrir "${selected.name}".`
                  : "Seleciona um torneio para gerar o acesso direto."}
              </p>
            </>
          ) : (
            <div className="py-14 text-xs font-mono text-[var(--text-muted)]">
              Liga o servidor local para gerar o código QR de acesso.
            </div>
          )}
        </section>
      </div>
    </AppShell>
  );
}
