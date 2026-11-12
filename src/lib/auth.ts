import { create } from "zustand";
import { api, isDesktop } from "./api";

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
    if (isDesktop) return; // desktop is always admin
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