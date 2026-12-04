import type { FileReport, Game, GameTdbEntry } from "./api";
import { formatBytes, formats, versionText } from "./format";
import type { Translate } from "./i18n/i18n";

/** What a column needs besides the game. */
export interface ColumnContext {
	files: FileReport[];
	gametdb: GameTdbEntry | undefined;
	name: string;
	locale: string;
	t: Translate;
	/** The files the row stands for: the best copy of each title in the PC library, every file on a drive. */
	shown: number[];
	/** PC library: the drives that have the game, and whether with the same version. */
	onDrives: DrivePresence[] | undefined;
}

export interface DrivePresence {
	name: string;
	sameVersion: boolean;
	/** In the transfer running: still in the queue, or being written now. */
	state?: "queued" | "copying";
	percent?: number;
}

export type ColumnId =
	| "status"
	| "id"
	| "version"
	| "dlc"
	| "format"
	| "size"
	| "genre"
	| "year"
	| "developer";

export interface Column {
	id: ColumnId;
	label: string;
	width: string;
	numeric?: boolean;
	render: (game: Game, context: ColumnContext) => React.ReactNode;
	sortKey: (game: Game, context: ColumnContext) => string | number;
}

export function genreName(name: string, t: Translate): string {
	const text = t(`Genres.${name}`);
	return text === `Genres.${name}`
		? name.charAt(0).toUpperCase() + name.slice(1)
		: text;
}

const dash = (t: Translate) => t("Game.NoUpdate");

const sizeOf = (files: FileReport[], indices: number[]) =>
	indices.reduce((sum, index) => sum + (files[index]?.size ?? 0), 0);

/** Every column of the list but the game's name, which is always there; in the order they are shown. */
/** The game's or its update's release, whichever has the higher version. */
function latestRelease(game: Game) {
	if (!game.update) {
		return game.base;
	}
	return !game.base || game.update.version >= game.base.version
		? game.update
		: game.base;
}

export const COLUMNS: Column[] = [
	{
		id: "status",
		label: "Columns.OnDrives",
		width: "88px",
		render: (_, { onDrives }) => (
			<span className="drive-chips">
				{onDrives?.map((drive) => (
					<span
						key={drive.name}
						className="drive-chip"
						data-same={drive.sameVersion}
						data-state={drive.state}
					>
						{drive.state === "copying"
							? `${drive.name} ${drive.percent ?? 0}%`
							: drive.name}
					</span>
				))}
			</span>
		),
		sortKey: (_, { onDrives }) => onDrives?.length ?? 0,
	},
	{
		id: "id",
		label: "Columns.TitleId",
		width: "132px",
		render: (game) => <span className="mono muted">{game.applicationId}</span>,
		sortKey: (game) => game.applicationId,
	},
	{
		id: "version",
		label: "Columns.Version",
		width: "96px",
		/* One version: the highest of the game's and its update's (the one that runs). */
		render: (game, { t }) => versionText(latestRelease(game)) ?? dash(t),
		sortKey: (game) => latestRelease(game)?.version ?? -1,
	},
	{
		id: "dlc",
		label: "Columns.Dlc",
		width: "36px",
		numeric: true,
		render: (game, { t }) => game.dlc.length || dash(t),
		sortKey: (game) => game.dlc.length,
	},
	{
		id: "genre",
		label: "Columns.Genre",
		width: "110px",
		render: (_, { gametdb, t }) => (
			<span className="ellipsis">
				{gametdb?.genres.map((g) => genreName(g, t)).join(", ") || dash(t)}
			</span>
		),
		sortKey: (_, { gametdb }) => gametdb?.genres[0] ?? "~",
	},
	{
		id: "year",
		label: "Columns.Year",
		width: "54px",
		numeric: true,
		render: (_, { gametdb, t }) => gametdb?.year || dash(t),
		sortKey: (_, { gametdb }) => Number(gametdb?.year) || 0,
	},
	{
		id: "developer",
		label: "Columns.Developer",
		width: "120px",
		render: (_, { gametdb, t }) => (
			<span className="ellipsis">{gametdb?.developer || dash(t)}</span>
		),
		sortKey: (_, { gametdb }) => gametdb?.developer ?? "~",
	},
	{
		id: "format",
		label: "Columns.Format",
		width: "86px",
		render: (game, { files, shown }) => (
			<span className="formats">
				{formats(game, files, shown).map((format) => (
					<span
						key={format}
						className="format"
						data-format={format.toLowerCase()}
					>
						{format}
					</span>
				))}
			</span>
		),
		sortKey: (game, { files, shown }) => formats(game, files, shown).join(),
	},
	{
		id: "size",
		label: "Columns.Size",
		width: "76px",
		numeric: true,
		render: (_, { files, shown, locale }) =>
			formatBytes(sizeOf(files, shown), locale),
		sortKey: (_, { files, shown }) => sizeOf(files, shown),
	},
];

export const DEFAULT_COLUMNS: Record<ColumnId, boolean> = {
	status: true,
	id: true,
	version: true,
	dlc: true,
	format: true,
	size: true,
	genre: false,
	year: false,
	developer: false,
};
