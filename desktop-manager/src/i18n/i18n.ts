import { createContext, useContext } from "react";
import enUS from "./en-US.json";
import ptBR from "./pt-BR.json";

export const LOCALES = { "pt-BR": ptBR, "en-US": enUS } as const;
export type Locale = keyof typeof LOCALES;

/** NACP languages to pick a game's name and icon in, for each locale; the first name the game has wins. */
export const NACP_ORDER: Record<Locale, string[]> = {
	"pt-BR": [
		"BrazilianPortuguese",
		"Portuguese",
		"AmericanEnglish",
		"BritishEnglish",
	],
	"en-US": ["AmericanEnglish", "BritishEnglish"],
};

export function isLocale(value: unknown): value is Locale {
	return typeof value === "string" && value in LOCALES;
}

export function systemLocale(): Locale {
	return navigator.language.toLowerCase().startsWith("pt") ? "pt-BR" : "en-US";
}

type Strings = Record<string, unknown>;

function lookup(strings: Strings, key: string): string | undefined {
	let node: unknown = strings;
	for (const part of key.split(".")) {
		if (typeof node !== "object" || node === null) {
			return undefined;
		}
		node = (node as Strings)[part];
	}
	return typeof node === "string" ? node : undefined;
}

/** "Section.Key" with {{NAME}} placeholders, as in the console Manager; en-US is the fallback, then the key itself. */
export function translate(
	locale: Locale,
	key: string,
	args: Record<string, string | number> = {},
): string {
	const text =
		lookup(LOCALES[locale], key) ?? lookup(LOCALES["en-US"], key) ?? key;
	return text.replace(/\{\{(\w+)\}\}/g, (match, name: string) =>
		name in args ? String(args[name]) : match,
	);
}

export type Translate = (
	key: string,
	args?: Record<string, string | number>,
) => string;

export const I18nContext = createContext<{ locale: Locale; t: Translate }>({
	locale: "en-US",
	t: (key, args) => translate("en-US", key, args),
});

export function useI18n() {
	return useContext(I18nContext);
}
