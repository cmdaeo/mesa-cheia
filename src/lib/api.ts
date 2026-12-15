import type { MesaApi } from "./types";
import { tauriApi } from "./api-tauri";
import { httpApi } from "./api-http";
import { isDesktop } from "./platform";

export const api: MesaApi = isDesktop ? tauriApi : httpApi;
export { isDesktop }; // keeps existing imports working