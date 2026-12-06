import React, { createContext, useContext, useState, useMemo } from 'react';
import { Language, Translations } from './types';
import { dictionaries, en } from './translations';
import { PREFERENCE_KEYS, readString, writeString } from '../services/preferences';

export const LANGUAGE_STORAGE_KEY = PREFERENCE_KEYS.language;

interface I18nContextType {
  language: Language;
  setLanguage: (lang: Language) => void;
  t: Translations;
  interpolate: (template: string, params: Record<string, string | number>) => string;
}

const I18nContext = createContext<I18nContextType>({
  language: 'en',
  setLanguage: () => {},
  t: en,
  interpolate: (tpl) => tpl,
});

export const I18nProvider: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const [language, setLanguageState] = useState<Language>(() => {
    const saved = readString(LANGUAGE_STORAGE_KEY, 'en');
    return saved === 'ru' || saved === 'en' ? saved : 'en';
  });

  const setLanguage = (lang: Language) => {
    setLanguageState(lang);
    writeString(LANGUAGE_STORAGE_KEY, lang);
  };

  const t = useMemo(() => dictionaries[language] || en, [language]);

  const interpolate = (template: string, params: Record<string, string | number>): string => {
    return Object.entries(params).reduce((acc, [key, val]) => {
      return acc.replace(new RegExp(`\\{${key}\\}`, 'g'), String(val));
    }, template);
  };

  return (
    <I18nContext.Provider value={{ language, setLanguage, t, interpolate }}>
      {children}
    </I18nContext.Provider>
  );
};

export const useI18n = () => useContext(I18nContext);
