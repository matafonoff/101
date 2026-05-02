# i18n — Transloco (`apps/mobile-tauri`)

## Rule

Any **new user-visible string** in the Angular app (labels, buttons, headings, placeholders, status text, errors shown in the UI) must be translated **in the same change**:

1. Add a Transloco key under the appropriate namespace (e.g. `online.lobby.join`, `app.mode.local`).
2. Add the string to **every** locale file in `apps/mobile-tauri/public/i18n/` (`en`, `ru`, `de`, `fr`, `es`, `it`, `tr` — same key path in each file).
3. Use the key in the template with the `transloco` pipe (or `TranslocoService.translate` when building strings in TypeScript).
4. Do not ship English-only literals in templates for text the user sees.

## Conventions

- Prefer nested namespaces: `online.connect.retry`, `online.lobby.createRoom`, `app.boot.checkingServer`.
- For dynamic connection status keys, use `online.status.<status>` with one translation per `ConnectionStatus` value.
- Co-located `*.spec.ts` tests may assert the default test language (often `en`) translation text when checking the DOM.

## Bootstrap

Transloco `defaultLang` is set from `readStoredAppLangOrDefault()` in `provideAppI18n()` so the active language matches `localStorage` **before** the first frame. The `<select>` for language must stay in sync with `TranslocoService.activeLang` (same key: `APP_LOCALE_STORAGE_KEY`).

Language **option labels** in the selector use endonyms from `APP_LANG_AUTONYMS` in `app-lang-codes.ts` (e.g. `Русский`, `Türkçe`), not translated `app.lang.*` keys, so each name is always shown in that language. Sort order remains `APP_LANG_CODES_ISO_SORTED`.

Use **`[selected]="code === _activeLang()"`** on each `<option>` (not only `[value]` on `<select>`): after deferred UI (e.g. boot screen), native selects may otherwise show the first option while Transloco already uses the saved language.
