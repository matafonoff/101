/** BCP-47-style codes loaded by `HttpTranslocoLoader` from `/i18n/<code>.json`. */
export const APP_LANG_CODES = ['en', 'ru', 'tr', 'de', 'fr', 'es', 'it'] as const;

export type AppLangCode = (typeof APP_LANG_CODES)[number];

export const APP_LANG_CODE_SET = new Set<string>(APP_LANG_CODES);

/** Endonyms for the language selector (always shown in the language itself, not the UI locale). */
export const APP_LANG_AUTONYMS: Record<AppLangCode, string> = {
  de: 'Deutsch',
  en: 'English',
  es: 'Español',
  fr: 'Français',
  it: 'Italiano',
  ru: 'Русский',
  tr: 'Türkçe',
};

/** `localStorage` key for persisted UI language (must match `App` / i18n bootstrap). */
export const APP_LOCALE_STORAGE_KEY = 'game101.locale';

/** Read saved locale for Transloco `defaultLang` before the root component runs. */
export function readStoredAppLangOrDefault(): AppLangCode {
  if (typeof localStorage === 'undefined') {
    return 'en';
  }
  try {
    const saved = localStorage.getItem(APP_LOCALE_STORAGE_KEY);
    if (saved !== null && APP_LANG_CODE_SET.has(saved)) {
      return saved as AppLangCode;
    }
  } catch {
    /* private mode / denied */
  }
  return 'en';
}

/** Same languages as `APP_LANG_CODES`, ordered lexicographically by ISO 639-1 code. */
export const APP_LANG_CODES_ISO_SORTED: readonly AppLangCode[] = [...APP_LANG_CODES].sort((a, b) =>
  a.localeCompare(b, 'en'),
);
