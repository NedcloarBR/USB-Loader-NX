import type { FileReport, Format, Game, GameTdbEntry } from "./api";
import type { DrivePresence } from "./columns";

export type Presence = "any" | "with" | "without";

export interface Filters {
	formats: Record<Format, boolean>;
	update: Presence;
	dlc: Presence;
	warningsOnly: boolean;
	genre: string;
	/** PC library: only the games missing on these drives (not there, or with an older version). */
	missingOn: string[];
}

export const DEFAULT_FILTERS: Filters = {
	formats: { xci: true, xcz: true, nsp: true, nsz: true },
	update: "any",
	dlc: "any",
	warningsOnly: false,
	genre: "",
	missingOn: [],
};

/** How many filters differ from showing everything, for the button's badge. */
export function activeFilters(filters: Filters): number {
	return (
		Number(Object.values(filters.formats).some((on) => !on)) +
		Number(filters.update !== "any") +
		Number(filters.dlc !== "any") +
		Number(filters.warningsOnly) +
		Number(filters.genre !== "") +
		Number((filters.missingOn ?? []).length > 0)
	);
}

function matches(presence: Presence, has: boolean): boolean {
	return presence === "any" || (presence === "with") === has;
}

export function passes(
	game: Game,
	files: FileReport[],
	gametdb: GameTdbEntry | undefined,
	filters: Filters,
	onDrives?: DrivePresence[],
): boolean {
	const formats = game.files
		.map((index) => files[index]?.format)
		.filter((format) => format !== undefined);
	return (
		formats.some((format) => filters.formats[format]) &&
		matches(filters.update, game.update !== null) &&
		matches(filters.dlc, game.dlc.length > 0) &&
		(!filters.warningsOnly || game.warnings.length > 0) &&
		(filters.genre === "" ||
			(gametdb?.genres.includes(filters.genre) ?? false)) &&
		(!onDrives ||
			(filters.missingOn ?? []).every(
				(name) =>
					!onDrives.some((drive) => drive.name === name && drive.sameVersion),
			))
	);
}
