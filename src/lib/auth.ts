import { create } from "zustand";
import { api } from "./api";
import { isDesktop } from "./platform";

interface AuthState {
  isAdmin: boolean;
  hasPassword: boolean;
  setAdmin: (isAdmin: boolean) => void;
  setHasPassword: (has: boolean) => void;
  refresh: () => Promise<void>;
}

export const useAuth = create<AuthState>((set) => ({
  isAdmin: isDesktop,
  hasPassword: false,
  setAdmin: (isAdmin) => set({ isAdmin }),
  setHasPassword: (hasPassword) => set({ hasPassword }),
  refresh: async () => {
    if (isDesktop) return;
    try {
      const [me, info] = await Promise.all([api.me(), api.sessionInfo()]);
      set({
        isAdmin: me.role === "admin",
        hasPassword: info.has_password,
      });
    } catch {
      set({ isAdmin: false });
    }
  },
}));

const ADMIN_CLIENT_KEY = "mc.admin_client_id";

export function getAdminClientId(): string {
  if (isDesktop) return "desktop-host";
  if (typeof window === "undefined") return "web-admin";
  let existing = window.sessionStorage.getItem(ADMIN_CLIENT_KEY);
  if (!existing) {
    existing =
      typeof crypto !== "undefined" && typeof crypto.randomUUID === "function"
        ? `web-${crypto.randomUUID()}`
        : `web-${Math.random().toString(36).slice(2)}-${Date.now().toString(36)}`;
    window.sessionStorage.setItem(ADMIN_CLIENT_KEY, existing);
  }
  return existing;
}

const REFEREE_CLIENT_KEY = "mc.referee_client_id";

export function getRefereeClientId(): string {
  if (typeof window === "undefined") return "referee";
  try {
    const existing = window.localStorage.getItem(REFEREE_CLIENT_KEY);
    if (existing) return existing;
    const created =
      typeof crypto !== "undefined" && typeof crypto.randomUUID === "function"
        ? `ref-${crypto.randomUUID()}`
        : `ref-${Math.random().toString(36).slice(2)}-${Date.now().toString(36)}`;
    window.localStorage.setItem(REFEREE_CLIENT_KEY, created);
    return created;
  } catch {
    return `ref-${Math.random().toString(36).slice(2)}-${Date.now().toString(36)}`;
  }
}

export function getStoredSessionToken(): string | null {
  if (typeof window === "undefined") return null;
  return window.localStorage.getItem("mesa_session");
}
