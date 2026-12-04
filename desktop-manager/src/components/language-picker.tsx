import { useEffect, useRef, useState } from "react";
import { LOCALES, type Locale, translate, useI18n } from "../i18n/i18n";
import { Flag } from "./flags";

/** Each language by its own name ("Português (Brasil)", "English (US)") and flag. */
export function LanguagePicker({
	onChange,
}: {
	onChange: (locale: Locale) => void;
}) {
	const { locale } = useI18n();
	const [open, setOpen] = useState(false);
	const root = useRef<HTMLDivElement>(null);

	useEffect(() => {
		if (!open) {
			return;
		}
		const close = (event: MouseEvent | KeyboardEvent) => {
			if (
				event instanceof KeyboardEvent
					? event.key === "Escape"
					: !root.current?.contains(event.target as Node)
			) {
				setOpen(false);
			}
		};
		document.addEventListener("mousedown", close);
		document.addEventListener("keydown", close);
		return () => {
			document.removeEventListener("mousedown", close);
			document.removeEventListener("keydown", close);
		};
	}, [open]);

	const choose = (next: Locale) => {
		setOpen(false);
		onChange(next);
	};

	return (
		<div className="language" ref={root}>
			<button
				type="button"
				className="language-current"
				aria-expanded={open}
				onClick={() => setOpen(!open)}
			>
				<Flag locale={locale} />
				<span>{translate(locale, "Language.Name")}</span>
				<span className="chevron" aria-hidden="true" />
			</button>
			{open && (
				<ul className="language-menu">
					{(Object.keys(LOCALES) as Locale[]).map((option) => (
						<li key={option}>
							<button
								type="button"
								data-active={option === locale}
								lang={option}
								onClick={() => choose(option)}
							>
								<Flag locale={option} />
								<span>{translate(option, "Language.Name")}</span>
							</button>
						</li>
					))}
				</ul>
			)}
		</div>
	);
}
