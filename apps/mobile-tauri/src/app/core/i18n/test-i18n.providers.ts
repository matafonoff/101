import type { Translation, TranslocoLoader } from '@jsverse/transloco';
import { provideTransloco, translocoConfig } from '@jsverse/transloco';
import { of } from 'rxjs';

import de from '../../../../public/i18n/de.json';
import en from '../../../../public/i18n/en.json';
import es from '../../../../public/i18n/es.json';
import fr from '../../../../public/i18n/fr.json';
import it from '../../../../public/i18n/it.json';
import ru from '../../../../public/i18n/ru.json';
import tr from '../../../../public/i18n/tr.json';

import type { AppLangCode } from './app-lang-codes';
import { APP_LANG_CODES } from './app-lang-codes';

const TEST_TRANSLATIONS: Record<string, Translation> = {
  en: en as Translation,
  ru: ru as Translation,
  tr: tr as Translation,
  de: de as Translation,
  fr: fr as Translation,
  es: es as Translation,
  it: it as Translation,
};

class TestTranslocoLoader implements TranslocoLoader {
  getTranslation(lang: string) {
    return of(TEST_TRANSLATIONS[lang] ?? TEST_TRANSLATIONS['en']);
  }
}

export function provideTestI18n(options?: { defaultLang?: AppLangCode }) {
  return provideTransloco({
    config: translocoConfig({
      availableLangs: [...APP_LANG_CODES],
      defaultLang: options?.defaultLang ?? 'en',
      fallbackLang: 'en',
      reRenderOnLangChange: true,
    }),
    loader: TestTranslocoLoader,
  });
}
