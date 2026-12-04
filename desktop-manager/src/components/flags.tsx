import type { Locale } from "../i18n/i18n";

/** Flags drawn here: Windows shows flag emoji as two letters. Simplified for 20 px. */
function Brazil() {
	return (
		<>
			<rect width="30" height="20" fill="#009c3b" />
			<path d="M15 2.5 27.5 10 15 17.5 2.5 10z" fill="#ffdf00" />
			<circle cx="15" cy="10" r="4.6" fill="#002776" />
			<path
				d="M10.6 9.1a10 10 0 0 1 8.8 2.4"
				stroke="#fff"
				strokeWidth="0.9"
				fill="none"
			/>
		</>
	);
}

function UnitedStates() {
	return (
		<>
			<rect width="30" height="20" fill="#fff" />
			{[0, 2, 4, 6, 8, 10, 12].map((stripe) => (
				<rect
					key={stripe}
					y={(stripe * 20) / 13}
					width="30"
					height={20 / 13}
					fill="#b22234"
				/>
			))}
			<rect width="13" height={(20 / 13) * 7} fill="#3c3b6e" />
		</>
	);
}

const FLAGS: Record<Locale, () => React.JSX.Element> = {
	"pt-BR": Brazil,
	"en-US": UnitedStates,
};

export function Flag({ locale }: { locale: Locale }) {
	const Drawing = FLAGS[locale];
	return (
		<svg
			className="flag"
			viewBox="0 0 30 20"
			width="21"
			height="14"
			aria-hidden="true"
		>
			<Drawing />
		</svg>
	);
}
