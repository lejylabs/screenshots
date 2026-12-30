import { de } from "./de";
import { en } from "./en";

export type Lang = "en" | "de";
export type Texts = typeof en;

export const texts: Record<Lang, Texts> = { en, de };
export const home: Record<Lang, string> = { en: "/", de: "/de" };
