import { APP_LANG_AUTONYMS, APP_LANG_CODES_ISO_SORTED } from './app-lang-codes';

describe('app-lang-codes', () => {
  it('lists ISO-sorted codes with de first', () => {
    expect(APP_LANG_CODES_ISO_SORTED[0]).toBe('de');
    const copy = [...APP_LANG_CODES_ISO_SORTED].sort((a, b) => a.localeCompare(b, 'en'));
    expect(APP_LANG_CODES_ISO_SORTED).toEqual(copy);
  });

  it('uses endonyms for every supported language', () => {
    expect(APP_LANG_AUTONYMS.en).toBe('English');
    expect(APP_LANG_AUTONYMS.ru).toBe('Русский');
    expect(APP_LANG_AUTONYMS.tr).toBe('Türkçe');
    for (const code of APP_LANG_CODES_ISO_SORTED) {
      expect(APP_LANG_AUTONYMS[code].length).toBeGreaterThan(0);
    }
  });
});
