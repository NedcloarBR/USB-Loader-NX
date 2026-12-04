import { type ArtFiles, api, type Game } from "../api";
import { pickTitle } from "../format";
import { NACP_ORDER, useI18n } from "../i18n/i18n";
import type { CoverPrefs } from "./view-menus";

interface CoverGridProps {
	games: Game[];
	art: Record<string, ArtFiles>;
	icons: Record<string, string>;
	prefs: CoverPrefs;
	checked: Set<string>;
	onToggle: (applicationId: string) => void;
	selected: string | null;
	onSelect: (applicationId: string) => void;
}

/** The covers side by side, as WBFS Manager's cover view; a game without the art shows its icon on an empty case. */
export function CoverGrid({
	games,
	art,
	icons,
	prefs,
	checked,
	onToggle,
	selected,
	onSelect,
}: CoverGridProps) {
	const { t, locale } = useI18n();
	return (
		<div className="cover-grid" data-size={prefs.size} data-art={prefs.art}>
			{games.map((game) => {
				const files = art[game.applicationId];
				const picture =
					prefs.art === "box" ? (files?.box ?? files?.cover) : files?.cover;
				const icon = icons[game.applicationId];
				const name =
					pickTitle(game.titles, NACP_ORDER[locale])?.name ?? t("Game.Unknown");
				return (
					<div
						key={game.applicationId}
						className="cover-card"
						title={name}
						data-selected={game.applicationId === selected}
						data-checked={checked.has(game.applicationId)}
					>
						<button
							type="button"
							className="row-hit"
							aria-label={name}
							onClick={() => onSelect(game.applicationId)}
						/>
						<input
							type="checkbox"
							className="row-check"
							aria-label={name}
							checked={checked.has(game.applicationId)}
							onChange={() => onToggle(game.applicationId)}
						/>
						<span
							className="cover-case"
							data-box={prefs.art === "box" && Boolean(files?.box)}
						>
							{picture ? (
								<img src={api.iconUrl(picture)} alt="" loading="lazy" />
							) : (
								icon && (
									<img
										className="cover-icon"
										src={api.iconUrl(icon)}
										alt=""
										loading="lazy"
									/>
								)
							)}
							{game.warnings.length > 0 && <span className="warn-dot" />}
						</span>
						{prefs.names && <span className="cover-name">{name}</span>}
					</div>
				);
			})}
		</div>
	);
}
