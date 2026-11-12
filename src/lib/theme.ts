// src/lib/theme.ts
export type Theme = "light" | "dark";

export function getTheme(): Theme {
  const s = localStorage.getItem("theme");
  return s === "dark" ? "dark" : "light";
}

export function applyTheme(t: Theme) {
  const html = document.documentElement;
  html.classList.toggle("dark", t === "dark");
  localStorage.setItem("theme", t);
}

export function toggleTheme(): Theme {
  const next = getTheme() === "dark" ? "light" : "dark";
  applyTheme(next);
  return next;
}