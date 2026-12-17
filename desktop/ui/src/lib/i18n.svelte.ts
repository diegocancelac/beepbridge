// One JSON dictionary per language (SPEC §13). The Rust side reads the same files for the
// tray menu, so keys are shared.
import en from "../locales/en.json";
import es from "../locales/es.json";

type Dict = Record<string, string>;
const dicts: Record<string, Dict> = { en, es };

let lang = $state<"en" | "es">("en");

export function setLanguage(pref: string): void {
  if (pref === "en" || pref === "es") {
    lang = pref;
  } else {
    lang = navigator.language.toLowerCase().startsWith("es") ? "es" : "en";
  }
  document.documentElement.lang = lang;
}

export function language(): "en" | "es" {
  return lang;
}

export function t(key: string, params: Record<string, string | number> = {}): string {
  const s = dicts[lang]?.[key] ?? dicts.en?.[key] ?? key;
  return s.replace(/\{(\w+)\}/g, (_, k: string) => String(params[k] ?? `{${k}}`));
}

export function reason(r: string | null | undefined): string {
  return r ? t(`reason.${r}`) : "";
}

export function relativeTime(ms: number): string {
  const rtf = new Intl.RelativeTimeFormat(lang, { numeric: "auto" });
  const diff = (ms - Date.now()) / 1000;
  const abs = Math.abs(diff);
  if (abs < 60) return rtf.format(Math.round(diff), "second");
  if (abs < 3600) return rtf.format(Math.round(diff / 60), "minute");
  if (abs < 86400) return rtf.format(Math.round(diff / 3600), "hour");
  return rtf.format(Math.round(diff / 86400), "day");
}

export function clock(ms: number): string {
  return new Intl.DateTimeFormat(lang, { timeStyle: "medium" }).format(new Date(ms));
}
