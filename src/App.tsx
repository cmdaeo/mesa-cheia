import { Component, useEffect, useState } from "react";
import { Routes, Route, useLocation, useNavigate, Link } from "react-router-dom";
import Home from "./routes/Home";
import Registration from "./routes/Registration";
import Tournament from "./routes/Tournament";
import Manage from "./routes/Manage";
import Session from "./routes/Session";
import BigScreen from "./routes/BigScreen";
import NewTournament from "./routes/NewTournament";
import Setup from "./routes/Setup";
import Audit from "./routes/Audit";
import Referee from "./routes/Referee";
import { Toaster } from "./lib/toast";
import { api, isDesktop } from "./lib/api";
import { clearMobileTournament, getMobileTournament, setMobileTournament } from "./lib/mobile";
import BackgroundWatermark from "./components/BackgroundWatermark";

function MobileGate({ children }: { children: React.ReactNode }) {
  const location = useLocation();
  const navigate = useNavigate();
  const [checked, setChecked] = useState<number | null>(null);

  useEffect(() => {
    if (isDesktop) return;

    const params = new URLSearchParams(location.search);
    if (params.get("host") === "1") {
      clearMobileTournament();
      setChecked(null);
      return;
    }

    const direct = location.pathname.match(/^\/tournament\/(\d+)$/);
    if (direct && (params.get("mobile") === "1" || params.get("guest") === "1")) {
      setMobileTournament(Number(direct[1]));
    }

    const tid = getMobileTournament();
    if (!tid) return;

    if (checked !== tid) {
      setChecked(tid);
      api.getTournament(tid).catch(() => {
        clearMobileTournament();
        navigate("/", { replace: true });
      });
    }

    const locked =
      location.pathname === "/" ||
      location.pathname.startsWith("/session") ||
      location.pathname.startsWith("/audit") ||
      location.pathname.startsWith("/new-tournament");
    if (locked) navigate(`/tournament/${tid}`, { replace: true });
  }, [location.pathname, location.search, navigate, checked]);

  return <>{children}</>;
}

class Boundary extends Component<{ children: React.ReactNode }, { error: Error | null }> {
  state = { error: null as Error | null };
  static getDerivedStateFromError(error: Error) { return { error }; }
  render() {
    if (!this.state.error) return this.props.children;
    return (
      <div className="min-h-screen felt-field grid place-items-center p-6">
        <div className="surface-overlay rounded-xl p-6 max-w-md w-full text-center">
          <h1 className="text-lg font-bold mb-2">Algo correu mal neste ecrã</h1>
          <p className="text-xs text-[var(--text-secondary)] mb-5 break-words">{this.state.error.message}</p>
          <button onClick={() => window.location.assign("/")} className="btn btn-solid">Voltar ao início</button>
        </div>
      </div>
    );
  }
}

function NotFound() {
  return (
    <div className="min-h-screen felt-field grid place-items-center p-6">
      <div className="surface-overlay rounded-xl p-8 max-w-sm w-full text-center">
        <div className="text-4xl mb-3">🃏</div>
        <h1 className="text-lg font-bold mb-1">Página não encontrada</h1>
        <p className="text-xs text-[var(--text-secondary)] mb-5">Este endereço não existe no Mesa Cheia.</p>
        <Link to="/" className="btn btn-solid">Ir para o início</Link>
      </div>
    </div>
  );
}

export default function App() {
  return (
    <Boundary>
      <MobileGate>
        <BackgroundWatermark />
        <Routes>
          <Route path="/" element={<Home />} />
          <Route path="/new-tournament" element={<NewTournament />} />
          <Route path="/new-tournament/:presetId" element={<Setup />} />
          <Route path="/registration/:id" element={<Registration />} />
          <Route path="/tournament/:id" element={<Tournament />} />
          <Route path="/tournament/:id/manage" element={<Manage />} />
          <Route path="/tournament/:id/bigscreen" element={<BigScreen />} />
          <Route path="/session/:id" element={<Session />} />
          <Route path="/session" element={<Session />} />
          <Route path="/audit" element={<Audit />} />
          <Route path="/referee" element={<Referee />} />
          <Route path="*" element={<NotFound />} />
        </Routes>
        <Toaster />
      </MobileGate>
    </Boundary>
  );
}
