// Light and dark themes following the system, with manual override (SPEC §11.3).
export function applyTheme(pref: string): void {
  const root = document.documentElement;
  if (pref === "light" || pref === "dark") {
    root.dataset.theme = pref;
  } else {
    delete root.dataset.theme;
  }
}
