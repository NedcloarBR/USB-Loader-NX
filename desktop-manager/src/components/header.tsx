import { useState } from "react";
import { type Locale, useI18n } from "../i18n/i18n";
import { AboutDialog } from "./about";
import { LanguagePicker } from "./language-picker";

export function Header({ onLocale }: { onLocale: (locale: Locale) => void }) {
	const { t } = useI18n();
	const [about, setAbout] = useState(false);
	return (
		<header className="header">
			<div className="brand">
				<img src="/icon.svg" alt="" width={28} height={28} />
				<span>{t("App.Title")}</span>
			</div>
			<div className="header-end">
				<button type="button" className="ghost" onClick={() => setAbout(true)}>
					{t("About.Title")}
				</button>
				<LanguagePicker onChange={onLocale} />
			</div>
			{about && <AboutDialog onClose={() => setAbout(false)} />}
		</header>
	);
}
