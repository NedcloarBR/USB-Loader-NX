import type { FileReport, Game, Release, Title } from "./api";

export function formatBytes(bytes: number, locale: string): string {
	const units = ["B", "KB", "MB", "GB", "TB"];
	let value = bytes;
	let unit = 0;
	while (value >= 1024 && unit < units.length - 1) {
		value /= 1024;
		unit += 1;
	}
	const digits = unit >= 3 ? 1 : 0;
	return `${value.toLocaleString(locale, { maximumFractionDigits: digits, minimumFractionDigits: digits })} ${units[unit]}`;
}

export function pickTitle(titles: Title[], order: string[]): Title | undefined {
	for (const language of order) {
		const title = titles.find((t) => t.language === language);
		if (title) {
			return title;
		}
	}
	return titles[0];
}

/** "1.1.0" from the NACP, or the raw version when the dump has no control data ("v65536"). */
export function versionText(release: Release | null): string | null {
	if (!release) {
		return null;
	}
	return release.displayVersion || `v${release.version}`;
}

export function gameName(game: Game, order: string[]): string | undefined {
	return pickTitle(game.titles, order)?.name;
}

/** The formats of these files of the game (all of them by default), the game's own first: "XCI", "NSP + NSZ". */
export function formats(
	game: Game,
	files: FileReport[],
	indices: number[] = game.files,
): string[] {
	const first = game.base?.file ?? indices[0];
	const ordered = [...indices].sort(
		(a, b) => Number(b === first) - Number(a === first),
	);
	return [
		...new Set(
			ordered.map((index) => files[index]?.format.toUpperCase() ?? ""),
		),
	].filter(Boolean);
}

/** The newest version of each title the game has (its own, its update, each DLC), with the files that hold it. */
function newestContents(game: Game): Game["contents"] {
	const newest = new Map<string, Game["contents"][number]>();
	for (const content of game.contents) {
		const known = newest.get(content.titleId);
		if (!known || content.version > known.version) {
			newest.set(content.titleId, content);
		}
	}
	return [...newest.values()];
}

/** How many copies of the game there are: the most files holding the same title. */
export function copies(game: Game): number {
	return Math.max(
		1,
		...newestContents(game).map((content) => content.files.length),
	);
}

/** Lower is better: block NSZ/XCZ (smaller, read by the console), then NSP/XCI, then solid (to convert), then broken. */
function rank(file: FileReport | undefined): number {
	if (!file || file.errors.length > 0) {
		return 9;
	}
	if (file.nczMode === "solid") {
		return 2;
	}
	return file.format === "nsz" || file.format === "xcz" ? 0 : 1;
}

/** One file for each title of the game, the best copy of it; what a transfer sends and what the size counts. */
export function bestFiles(game: Game, files: FileReport[]): number[] {
	const chosen = new Set<number>();
	for (const content of newestContents(game)) {
		const [best] = [...content.files].sort(
			(a, b) => rank(files[a]) - rank(files[b]) || a - b,
		);
		if (best !== undefined) {
			chosen.add(best);
		}
	}
	return chosen.size > 0 ? [...chosen] : game.files;
}

/** A stopwatch: "0:42", "12:05", "1:02:09". */
export function clock(seconds: number): string {
	const whole = Math.max(0, Math.floor(seconds));
	const hours = Math.floor(whole / 3600);
	const minutes = Math.floor((whole % 3600) / 60);
	const secs = String(whole % 60).padStart(2, "0");
	return hours > 0
		? `${hours}:${String(minutes).padStart(2, "0")}:${secs}`
		: `${minutes}:${secs}`;
}

export function capitalize(text: string): string {
	return text.charAt(0).toUpperCase() + text.slice(1);
}
