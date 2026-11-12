import { useState, useEffect } from "react";
import { Link, useNavigate } from "react-router-dom";
import {
  ArrowLeft,
  Home,
  Lock,
  Unlock,
  Moon,
  Sun,
} from "lucide-react";
import { PRODUCT_NAME } from "../lib/branding";
import { api, isDesktop } from "../lib/api";
import LoginModal from "./LoginModal";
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

  return (
    <div className="min-h-screen text-slate-900 dark:text-slate-100">
      <header className="border-b border-slate-200 dark:border-slate-800 bg-white/90 dark:bg-slate-900/60 backdrop-blur sticky top-0 z-30">
        <div
          className={`mx-auto px-4 sm:px-6 py-2.5 flex items-center gap-2 ${
            wide ? "max-w-7xl" : "max-w-5xl"
          }`}
        >
          {showBack ? (
            <button
              onClick={() => navigate(backTo)}
              className="w-10 h-10 rounded-xl flex items-center justify-center hover:bg-slate-100 dark:hover:bg-slate-800 transition text-slate-600 dark:text-slate-300"
              aria-label="Voltar"
            >
              <ArrowLeft size={20} />
            </button>
          ) : (
            <Link
              to="/"
              className="w-10 h-10 rounded-xl flex items-center justify-center hover:bg-slate-100 dark:hover:bg-slate-800 transition text-slate-600 dark:text-slate-300"
              aria-label="Início"
            >
              <Home size={20} />
            </Link>
          )}

          <div className="flex-1 min-w-0">
            {title ? (
              <>
                <div className="text-sm sm:text-base font-semibold truncate">
                  {title}
                </div>
                {subtitle && (
                  <div className="text-[11px] sm:text-xs text-slate-500 dark:text-slate-400 truncate">
                    {subtitle}
                  </div>
                )}
              </>
            ) : (
              <div className="text-base font-bold text-slate-900 dark:text-white">{PRODUCT_NAME}</div>
            )}
          </div>

          <div className="flex items-center gap-1.5">
            {actions}

            {!isDesktop && hasPassword &&
              (isAdmin ? (
                <button
                  onClick={async () => {
                    await api.logout();
                    useAuth.getState().setAdmin(false);
                  }}
                  className="hidden sm:flex items-center gap-1.5 h-9 px-3 rounded-lg bg-emerald-100 dark:bg-emerald-900/40 text-emerald-800 dark:text-emerald-300 text-xs font-medium"
                  title="Sessão iniciada"
                >
                  <Unlock size={14} /> Admin
                </button>
              ) : (
                <button
                  onClick={() => setShowLogin(true)}
                  className="hidden sm:flex items-center gap-1.5 h-9 px-3 rounded-lg bg-slate-100 dark:bg-slate-800 hover:bg-slate-200 dark:hover:bg-slate-700 text-xs font-medium text-slate-700 dark:text-slate-300"
                >
                  <Lock size={14} /> Entrar
                </button>
              ))}

            {!isDesktop && hasPassword && (
              <button
                onClick={() =>
                  isAdmin ? (async () => {
                    await api.logout();
                    useAuth.getState().setAdmin(false);
                  })() : setShowLogin(true)
                }
                className={`sm:hidden w-9 h-9 rounded-lg flex items-center justify-center ${
                  isAdmin
                    ? "bg-emerald-100 dark:bg-emerald-900/40 text-emerald-800 dark:text-emerald-300"
                    : "bg-slate-100 dark:bg-slate-800 text-slate-700 dark:text-slate-300"
                }`}
                title={isAdmin ? "Sessão iniciada" : "Entrar como admin"}
              >
                {isAdmin ? <Unlock size={16} /> : <Lock size={16} />}
              </button>
            )}

            <button
              onClick={() => setTheme(toggleTheme())}
              className="w-9 h-9 rounded-lg hover:bg-slate-100 dark:hover:bg-slate-800 flex items-center justify-center text-slate-600 dark:text-slate-300"
              title={theme === "dark" ? "Mudar para claro" : "Mudar para escuro"}
            >
              {theme === "dark" ? <Sun size={16} /> : <Moon size={16} />}
            </button>
          </div>
        </div>
      </header>

      <main
        className={`mx-auto px-4 sm:px-6 py-6 sm:py-8 ${
          wide ? "max-w-7xl" : "max-w-5xl"
        }`}
      >
        {children}
      </main>

      {showLogin && (
        <LoginModal
          onClose={() => setShowLogin(false)}
          onSuccess={() => {
            setShowLogin(false);
          }}
        />
      )}
    </div>
  );
}