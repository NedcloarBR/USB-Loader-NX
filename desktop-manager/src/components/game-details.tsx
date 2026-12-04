import { useState } from "react";
import {
	type ArtFiles,
	type ArtKind,
	api,
	type FileReport,
	type Game,
	type GameTdbEntry,
	type Release,
} from "../api";
import { capitalize, formatBytes, pickTitle, versionText } from "../format";
import { NACP_ORDER, useI18n } from "../i18n/i18n";
import { GameIcon } from "./game-row";

interface GameDetailsProps {
	game: Game;
	files: FileReport[];
	icon: string | undefined;
	art: ArtFiles;
	gametdb: GameTdbEntry | undefined;
	onClose: () => void;
}

/** The spread is back, spine and front side by side; the front cover is 1166 x 1888 at full size, so are the back. */
const COVER_ASPECT = 1166 / 1888;

type Part = "back" | "spine" | "open";

/** A part of the spread, drawn as a background so only that part of the picture shows, at the view's height. */
function SpreadPart({ file, part }: { file: string; part: Part }) {
	const [size, setSize] = useState<{ width: number; height: number } | null>(
		null,
	);
	const url = api.iconUrl(file);
	if (!size) {
		return (
			<img
				className="measure"
				src={url}
				alt=""
				onLoad={(e) =>
					setSize({
						width: e.currentTarget.naturalWidth,
						height: e.currentTarget.naturalHeight,
					})
				}
			/>
		);
	}
	if (part === "open") {
		return <img src={url} alt="" />;
	}
	const front = size.height * COVER_ASPECT;
	const spine = Math.max(1, size.width - 2 * front);
	const [start, width] = part === "back" ? [0, front] : [front, spine];
	return (
		<span
			className="spread-part"
			style={{
				aspectRatio: `${width} / ${size.height}`,
				backgroundImage: `url("${url}")`,
				backgroundSize: `${(size.width / width) * 100}% 100%`,
				backgroundPosition: `${size.width === width ? 0 : (start / (size.width - width)) * 100}% 0`,
			}}
		/>
	);
}

type Tab = "box" | "cover" | Part | "cart";
const TABS: { tab: Tab; kind: ArtKind; label: string }[] = [
	{ tab: "box", kind: "box", label: "Art.Box" },
	{ tab: "cover", kind: "cover", label: "Art.Cover" },
	{ tab: "back", kind: "spread", label: "Art.Back" },
	{ tab: "spine", kind: "spread", label: "Art.Spine" },
	{ tab: "open", kind: "spread", label: "Art.Open" },
	{ tab: "cart", kind: "cart", label: "Art.Cart" },
];

function ArtViewer({ art, icon }: { art: ArtFiles; icon: string | undefined }) {
	const { t } = useI18n();
	const available = TABS.filter(({ kind }) => art[kind]);
	const [chosen, setChosen] = useState<Tab | null>(null);
	const current = available.find(({ tab }) => tab === chosen) ?? available[0];
	if (!current) {
		return (
			<div className="art-view">
				<GameIcon icon={icon} size={160} />
			</div>
		);
	}
	const file = art[current.kind] ?? "";
	const isPart =
		current.tab === "back" || current.tab === "spine" || current.tab === "open";
	return (
		<div className="art">
			<div className="art-view" data-tab={current.tab}>
				{isPart ? (
					<SpreadPart
						key={`${file}-${current.tab}`}
						file={file}
						part={current.tab as Part}
					/>
				) : (
					<img src={api.iconUrl(file)} alt="" />
				)}
			</div>
			{available.length > 1 && (
				<div className="tabs" role="tablist">
					{available.map(({ tab, label }) => (
						<button
							key={tab}
							type="button"
							role="tab"
							aria-selected={tab === current.tab}
							onClick={() => setChosen(tab)}
						>
							{t(label)}
						</button>
					))}
				</div>
			)}
		</div>
	);
}

function GameTdbInfo({ entry }: { entry: GameTdbEntry }) {
	const { t } = useI18n();
	const genre = (name: string) => {
		const text = t(`Genres.${name}`);
		return text === `Genres.${name}` ? capitalize(name) : text;
	};
	const modes = [
		entry.tv && t("Details.Tv"),
		entry.handheld && t("Details.Handheld"),
		entry.tabletop && t("Details.Tabletop"),
	];
	const rows: [string, string][] = [
		[t("Details.Developer"), entry.developer],
		[t("Details.Publisher"), entry.publisher],
		[t("Details.Year"), entry.year],
		[t("Details.Genres"), entry.genres.map(genre).join(", ")],
		[t("Details.Players"), entry.players],
		[t("Details.Modes"), modes.filter(Boolean).join(" · ")],
	];
	return (
		<dl className="facts">
			{rows
				.filter(([, value]) => value)
				.map(([label, value]) => (
					<div key={label}>
						<dt>{label}</dt>
						<dd>{value}</dd>
					</div>
				))}
		</dl>
	);
}

export function GameDetails({
	game,
	files,
	icon,
	art,
	gametdb,
	onClose,
}: GameDetailsProps) {
	const { t, locale } = useI18n();
	const title = pickTitle(game.titles, NACP_ORDER[locale]);
	const releases: [string, Release][] = [
		...(game.base ? [[t("Game.Base"), game.base] as [string, Release]] : []),
		...(game.update
			? [[t("Game.Update"), game.update] as [string, Release]]
			: []),
		...game.dlc.map((dlc) => [t("Game.Dlc"), dlc] as [string, Release]),
	];
	return (
		<article className="details" aria-label={title?.name}>
			<header>
				<div>
					<h2>{title?.name ?? t("Game.Unknown")}</h2>
					<p className="muted">{title?.publisher}</p>
					<p className="mono muted">{game.applicationId}</p>
				</div>
				<button
					type="button"
					className="close"
					aria-label={t("Game.Close")}
					onClick={onClose}
				>
					×
				</button>
			</header>

			<ArtViewer key={game.applicationId} art={art} icon={icon} />

			{game.warnings.length > 0 && (
				<ul className="warnings">
					{game.warnings.map((warning) => (
						<li
							key={`${warning.kind}-${"file" in warning ? warning.file : ""}`}
						>
							{t(`Warnings.${capitalize(warning.kind)}`)}
							{"file" in warning && (
								<span className="muted ellipsis">
									{files[warning.file]?.path}
								</span>
							)}
						</li>
					))}
				</ul>
			)}

			<dl className="releases">
				{releases.map(([label, release]) => (
					<div key={release.titleId}>
						<dt>{label}</dt>
						<dd>
							<span>{versionText(release)}</span>
							<span className="mono muted">{release.titleId}</span>
						</dd>
					</div>
				))}
			</dl>

			{gametdb && <GameTdbInfo entry={gametdb} />}

			<h3>{t("Game.Files")}</h3>
			<ul className="files">
				{game.files.map((index) => {
					const file = files[index];
					return (
						file && (
							<li key={file.path}>
								<span className="ellipsis">{file.path}</span>
								<span className="muted">
									{file.format.toUpperCase()}
									{file.nczMode && ` · ${file.nczMode}`} ·{" "}
									{formatBytes(file.size, locale)}
								</span>
								{file.errors.map((error) => (
									<span key={error} className="error">
										{error}
									</span>
								))}
							</li>
						)
					);
				})}
			</ul>

			{gametdb && <p className="credit muted">{t("Details.Credit")}</p>}
		</article>
	);
}
