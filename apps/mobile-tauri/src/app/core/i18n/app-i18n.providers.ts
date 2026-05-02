import { isDevMode } from '@angular/core';
import { provideHttpClient } from '@angular/common/http';
import { provideTransloco, translocoConfig } from '@jsverse/transloco';

import { APP_LANG_CODES, readStoredAppLangOrDefault } from './app-lang-codes';
import { HttpTranslocoLoader } from './http-transloco.loader';

export function provideAppI18n() {
  const initialLang = readStoredAppLangOrDefault();
  return [
    provideHttpClient(),
    ...provideTransloco({
      config: translocoConfig({
        availableLangs: [...APP_LANG_CODES],
        defaultLang: initialLang,
        fallbackLang: 'en',
        reRenderOnLangChange: true,
        prodMode: !isDevMode(),
      }),
      loader: HttpTranslocoLoader,
    }),
  ];
}
