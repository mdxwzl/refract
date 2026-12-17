/**
 * Look up a dynamic translation key (built at runtime, e.g. `opt.${key}.label`) for text that the Rust side
 * provides in English. In English the Rust text is used as is (it can be more specific than the shared key);
 * in other locales the dictionary entry is used when it exists, else the Rust text.
 */
import { locale } from "./i18n.svelte";
import { de } from "./locales/de";

const dicts: Record<string, Record<string, string>> = { de };

/** The first existing translation of `keys` for the current locale, or `fallback`. Reactive via `locale.value`. */
export function tOr(keys: string | string[], fallback: string): string {
  const d = dicts[locale.value];
  if (!d) return fallback;
  for (const k of Array.isArray(keys) ? keys : [keys]) if (d[k] !== undefined) return d[k];
  return fallback;
}

const slug = (s: string) => s.toLowerCase().replace(/[^a-z0-9]+/g, "_").replace(/^_|_$/g, "").slice(0, 30);

/** Option spec texts (`OptionSpec` from Rust): label, help (with a text-specific variant), choice labels. */
export const optLabel = (key: string, label: string) => tOr(`opt.${key}.label`, label);
export const optHelp = (key: string, help: string) => tOr([`opt.${key}.help.${slug(help)}`, `opt.${key}.help`], help);
export const optChoice = (key: string, value: string, label: string) => tOr(`opt.${key}.choice.${value}`, label);
