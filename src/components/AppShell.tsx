import { useState, useEffect } from "react";
import { Link, useNavigate } from "react-router-dom";
import { ArrowLeft, Home, Lock, Unlock, Moon, Sun } from "lucide-react";
import { PRODUCT_NAME } from "../lib/branding";
import { api, isDesktop } from "../lib/api";
import LoginModal from "./LoginModal";
import ConnectionIndicator from "./ConnectionIndicator";
import RefereeRequestInbox from "./RefereeRequestInbox";
import { getTheme, toggleTheme } from "../lib/theme";
import { useAuth } from "../lib/auth";

interface Props {
  title?: string;
  subtitle?: string;
  showBack?: boolean;
  backTo?: string;
  actions?: React.ReactNode;
  children: React.ReactNode;
  wide?: boolean;
}

export default function AppShell({
  title,
  subtitle,
  showBack = false,
  backTo = "/",
  actions,
  children,
  wide = false,
}: Props) {
  const navigate = useNavigate();
  const [showLogin, setShowLogin] = useState(false);
  const [theme, setTheme] = useState<"light" | "dark">(getTheme());
  const { isAdmin, hasPassword, refresh } = useAuth();

  useEffect(() => {
    refresh();
  }, [refresh]);

  async function signOut() {
    await api.logout();
    useAuth.getState().setAdmin(false);
  }

  return (
    <div className="min-h-screen text-[var(--text-primary)]">
      <header className="sticky top-0 z-40 border-b border-[var(--border-subtle)] bg-[color-mix(in_oklab,var(--bg-surface)_88%,transparent)] backdrop-blur-xl">
        <div
          className={`mx-auto px-4 sm:px-6 py-2.5 flex items-center gap-2 ${
            wide ? "max-w-[1500px]" : "max-w-5xl"
          }`}
        >
          {showBack ? (
            <button
              type="button"
              onClick={() => navigate(backTo)}
              className="w-10 h-10 rounded-xl flex items-center justify-center hover:bg-[var(--bg-hover)] transition text-[var(--text-secondary)]"
              aria-label="Voltar"
            >
              <ArrowLeft size={20} />
            </button>
          ) : (
            <Link
              to="/"
              className="w-10 h-10 rounded-xl flex items-center justify-center hover:bg-[var(--bg-hover)] transition text-[var(--text-secondary)]"
              aria-label="Início"
            >
              <Home size={20} />
            </Link>
          )}

          <div className="flex-1 min-w-0">
            {title ? (
              <>
                <div className="text-sm sm:text-base font-bold truncate tracking-tight">
                  {title}
                </div>
                {subtitle && (
                  <div className="text-[11px] sm:text-xs text-[var(--text-secondary)] truncate font-mono">
                    {subtitle}
                  </div>
                )}
              </>
            ) : (
              <div className="text-base font-black tracking-tight">{PRODUCT_NAME}</div>
            )}
          </div>

          <div className="flex items-center gap-1.5">
            {actions}

            {!isDesktop && hasPassword && (
              <button
                type="button"
                onClick={() => (isAdmin ? signOut() : setShowLogin(true))}
                className="hidden sm:flex btn"
                style={
                  isAdmin
                    ? { color: "var(--felt)", borderColor: "var(--felt)" }
                    : undefined
                }
                title={isAdmin ? "Terminar sessão de operador" : "Entrar como operador"}
              >
                {isAdmin ? <Unlock size={14} /> : <Lock size={14} />}
                {isAdmin ? "Operador" : "Entrar"}
              </button>
            )}
            {!isDesktop && hasPassword && (
              <button
                type="button"
                onClick={() => (isAdmin ? signOut() : setShowLogin(true))}
                className="sm:hidden w-9 h-9 rounded-lg flex items-center justify-center surface-subtle"
                style={isAdmin ? { color: "var(--felt)" } : undefined}
                title={isAdmin ? "Terminar sessão de operador" : "Entrar como operador"}
                aria-label={isAdmin ? "Terminar sessão de operador" : "Entrar como operador"}
              >
                {isAdmin ? <Unlock size={16} /> : <Lock size={16} />}
              </button>
            )}

            <button
              type="button"
              onClick={() => setTheme(toggleTheme())}
              className="w-9 h-9 rounded-lg hover:bg-[var(--bg-hover)] flex items-center justify-center text-[var(--text-secondary)] transition"
              title={theme === "dark" ? "Mudar para claro" : "Mudar para escuro"}
              aria-label={theme === "dark" ? "Mudar para claro" : "Mudar para escuro"}
            >
              {theme === "dark" ? <Sun size={16} /> : <Moon size={16} />}
            </button>
          </div>
        </div>
      </header>

      <main
        className={`mx-auto px-4 sm:px-6 py-6 sm:py-8 ${
          wide ? "max-w-[1500px]" : "max-w-5xl"
        }`}
      >
        {children}
      </main>

      <ConnectionIndicator />
      <RefereeRequestInbox />

      {showLogin && (
        <LoginModal onClose={() => setShowLogin(false)} onSuccess={() => setShowLogin(false)} />
      )}
    </div>
  );
}
