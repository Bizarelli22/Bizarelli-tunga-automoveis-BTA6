import { extraLocales, zhCNExtra } from './locales/extra'
import { zhCN } from './locales/zh-CN'
import type { Language } from './types'

export type ConcreteLanguage = Exclude<Language, 'auto'>

export const LAUNCHER_LANGUAGES: readonly [Language, string][] = [
  ['auto', 'Auto (Windows)'],
  ['en', 'English'],
  ['pt-BR', 'Português (Brasil)'],
  ['es', 'Español'],
  ['fr', 'Français'],
  ['de', 'Deutsch'],
  ['it', 'Italiano'],
  ['ru', 'Русский'],
  ['pl', 'Polski'],
  ['tr', 'Türkçe'],
  ['ko', '한국어'],
  ['zh-CN', '简体中文'],
  ['zh-TW', '繁體中文'],
]

const SUPPORTED = new Set<string>(LAUNCHER_LANGUAGES.map(([code]) => code))
const ZH_CN_MERGED: Record<string, string> = { ...zhCN, ...zhCNExtra }

let systemLanguage: ConcreteLanguage = 'en'
let language: ConcreteLanguage = 'en'

export function setSystemLanguage(value: unknown): ConcreteLanguage {
  if (typeof value === 'string' && value !== 'auto' && SUPPORTED.has(value)) {
    systemLanguage = value as ConcreteLanguage
  } else {
    systemLanguage = 'en'
  }
  return systemLanguage
}

export function setLanguage(value: unknown): Language {
  const chosen: Language =
    typeof value === 'string' && SUPPORTED.has(value) ? (value as Language) : 'auto'
  language = chosen === 'auto' ? systemLanguage : chosen
  document.documentElement.lang = language
  return chosen
}

export function getLanguage(): ConcreteLanguage {
  return language
}

function lookup(source: string): string {
  if (language === 'en') return source
  if (language === 'zh-CN') {
    return Object.hasOwn(ZH_CN_MERGED, source) ? ZH_CN_MERGED[source] : source
  }
  const table = extraLocales[language]
  return table && Object.hasOwn(table, source) ? table[source] : source
}

/** Translates `source` into the active launcher language, falling back to English. */
export function t(source: string, ...args: (string | number)[]): string {
  const text = lookup(source)
  return args.length ? text.replace(/\{(\d+)\}/g, (key, index) => String(args[Number(index)] ?? key)) : text
}
