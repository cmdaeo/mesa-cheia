export const REFEREE_TAKEN_MESSAGE = "Já existe uma pessoa como ref nesta mesa";
export const REFEREE_RELEASED_MESSAGE =
  "A organização libertou esta mesa. Pede um novo PIN para voltares a arbitrar.";

export type RefereeErrorKind =
  | "invalid_pin"
  | "already_ref"
  | "released"
  | "no_match"
  | "network"
  | "other";

export function refereeErrorMessage(err: unknown): string {
  if (err instanceof Error) return err.message;
  if (typeof err === "string") return err;
  return String(err);
}

export function classifyRefereeError(err: unknown): RefereeErrorKind {
  const msg = refereeErrorMessage(err);
  if (msg.includes(REFEREE_TAKEN_MESSAGE)) return "already_ref";
  if (msg.includes(REFEREE_RELEASED_MESSAGE)) return "released";
  if (/pin inv[áa]lido|pin expirado|invalidpin/i.test(msg)) return "invalid_pin";
  if (
    /n[ãa]o h[áa] nenhum jogo ativo|aguarda defini[çc][ãa]o do advers[áa]rio/i.test(msg)
  ) {
    return "no_match";
  }
  if (
    /failed to fetch|networkerror|load failed|resposta inv[áa]lida|html em vez de json/i.test(
      msg,
    )
  ) {
    return "network";
  }
  return "other";
}

export function refereeErrorTitle(kind: RefereeErrorKind): string {
  switch (kind) {
    case "invalid_pin":
      return "PIN inválido ou expirado";
    case "already_ref":
      return REFEREE_TAKEN_MESSAGE;
    case "released":
      return "Mesa libertada pela organização";
    case "no_match":
      return "Sem jogo ativo neste momento";
    case "network":
      return "Sem ligação ao servidor";
    default:
      return "Não foi possível carregar a mesa";
  }
}
