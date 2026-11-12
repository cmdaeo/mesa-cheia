import { useEffect } from "react";
import { Routes, Route, useLocation, useNavigate } from "react-router-dom";
import Home from "./routes/Home";
import Registration from "./routes/Registration";
import Tournament from "./routes/Tournament";
import Session from "./routes/Session";
import BigScreen from "./routes/BigScreen";
import NewTournament from "./routes/NewTournament";
import Setup from "./routes/Setup";
import { Toaster } from "./lib/toast";
import { isDesktop } from "./lib/api";
import { getMobileTournament } from "./lib/mobile";
import BackgroundWatermark from "./components/BackgroundWatermark";

function MobileGate({ children }: { children: React.ReactNode }) {
  const location = useLocation();
  const navigate = useNavigate();

  useEffect(() => {
    if (isDesktop) return;
    const tid = getMobileTournament();
    if (!tid) return;
    const locked =
      location.pathname === "/" ||
      location.pathname.startsWith("/session") ||
      location.pathname.startsWith("/registration/") ||
      location.pathname.startsWith("/new-tournament");
    if (locked) {
      navigate(`/tournament/${tid}`, { replace: true });
    }
  }, [location.pathname, navigate]);

  return <>{children}</>;
}

export default function App() {
  return (
    <MobileGate>
      <BackgroundWatermark />
      <Routes>
        <Route path="/" element={<Home />} />
        <Route path="/new-tournament" element={<NewTournament />} />
        <Route path="/new-tournament/:presetId" element={<Setup />} />
        <Route path="/registration/:id" element={<Registration />} />
        <Route path="/tournament/:id" element={<Tournament />} />
        <Route path="/tournament/:id/bigscreen" element={<BigScreen />} />
        <Route path="/session/:id" element={<Session />} />
      </Routes>
      <Toaster />
    </MobileGate>
  );
}