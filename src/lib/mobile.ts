const KEY = "mobile_tournament";

export function getMobileTournament(): number | null {
  const v = localStorage.getItem(KEY);
  return v ? Number(v) : null;
}

export function setMobileTournament(tid: number) {
  localStorage.setItem(KEY, String(tid));
}

export function clearMobileTournament() {
  localStorage.removeItem(KEY);
}
