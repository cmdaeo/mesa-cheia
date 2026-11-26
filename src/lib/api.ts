import { isTauri } from "@tauri-apps/api/core";
import type { MesaApi } from "./types";
import { tauriApi } from "./api-tauri";
import { httpApi } from "./api-http";

const inTauri = typeof window !== "undefined" && isTauri();

export const api: MesaApi = inTauri ? tauriApi : httpApi;
export const isDesktop = inTauri;