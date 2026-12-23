/**
 * Translations for the UI.
 *
 * In a component:
 *   <script lang="ts">
 *     import { t } from "./i18n.svelte";
 *   </script>
 *   <h1>{t("files.drop_title")}</h1>
 *   <p>{t("toast.preset_saved", { name })}</p>              // {name} is interpolated
 *   <p>{t("toast.converted", { count: n })}</p>             // plural: keys "toast.converted_one" / "_other"
 *
 * `t()` reads reactive state, so text updates when the language changes (inside $derived / markup / $effect).
 * Outside components, call it at the moment you need the text (not at module load).
 *
 * Language: the setting is "auto" | "en" | "de". Call `setLanguage(app.settings.language)` when settings load or
 * change; "auto" follows navigator.language (de* -> German, else English). `locale.value` is the resolved locale.
 * Also tell the backend (tray + Explorer entry): `api.setLocaleBackend(locale.value)`.
 *
 * Adding a string: add the key to locales/en.ts, then to locales/de.ts (the compiler fails if they differ).
 * Wording that differs on macOS (Ctrl / ⌘, PC / Mac) goes into locales/mac.ts under the same key.
 * Tool, engine and format names are not translated.
 */
import { de } from "./locales/de";
import { en, type Dict } from "./locales/en";
import { mac } from "./locales/mac";
import { isMac } from "./platform";

export type Locale = "en" | "de";
export type LanguageSetting = "auto" | Locale;

type Raw = keyof Dict;
/** Keys usable with t(): plural variants (`x_one` / `x_other`) are addressed by their base key `x`. */
export type TKey = Raw extends infer K ? (K extends `${infer B}_${"one" | "other"}` ? B : K) : never;

const dictionaries: Record<Locale, Record<string, string>> = isMac ? { en: { ...en, ...mac.en }, de: { ...de, ...mac.de } } : { en, de };

export function detectLocale(lang: string | undefined = typeof navigator !== "undefined" ? navigator.language : "en"): Locale {
  return (lang ?? "").toLowerCase().startsWith("de") ? "de" : "en";
}

export function resolveLocale(setting: LanguageSetting | undefined | null): Locale {
  return setting === "de" || setting === "en" ? setting : detectLocale();
}

/** Reactive current locale: `locale.value`. */
export const locale = $state<{ value: Locale }>({ value: detectLocale() });

export function setLocale(l: Locale) {
  locale.value = l;
  if (typeof document !== "undefined") document.documentElement.lang = l;
}

/** Apply the language setting ("auto" | "en" | "de"). */
export function setLanguage(setting: LanguageSetting | undefined | null) {
  setLocale(resolveLocale(setting));
}

const missing = new Set<string>();
function warnMissing(key: string, where: string) {
  if (!import.meta.env?.DEV || missing.has(where + key)) return;
  missing.add(where + key);
  console.warn(`[i18n] missing key "${key}" (${where})`);
}

const pluralRules: Record<Locale, Intl.PluralRules> = { en: new Intl.PluralRules("en"), de: new Intl.PluralRules("de") };

function lookup(l: Locale, key: string): string | undefined {
  return dictionaries[l][key];
}

/** Translate `key`, replacing `{param}` placeholders. With a numeric `count`, picks `key_one` / `key_other`. */
export function t(key: TKey, params?: Record<string, string | number>): string {
  const l = locale.value;
  let k: string = key;
  if (params && typeof params.count === "number") {
    const cat = pluralRules[l].select(params.count) === "one" ? "one" : "other";
    if (lookup(l, `${key}_${cat}`) !== undefined || lookup("en", `${key}_${cat}`) !== undefined) k = `${key}_${cat}`;
  }
  let s = lookup(l, k);
  if (s === undefined) {
    warnMissing(k, l);
    s = lookup("en", k);
    if (s === undefined) {
      warnMissing(k, "en");
      return k;
    }
  }
  return params ? s.replace(/\{(\w+)\}/g, (m, name) => (name in params ? String(params[name]) : m)) : s;
}
