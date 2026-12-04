import type { Game, ScanResult } from "../api";

export type Role = "base" | "update" | "dlc";

/** Where a file sits in its game: the game itself, an update or a DLC (by the titles the file holds). */
export function roleOf(game: Game, index: number): Role {
	const kind = game.contents.find((content) =>
		content.files.includes(index),
	)?.kind;
	if (kind === "patch") {
		return "update";
	}
	return kind === "addOn" ? "dlc" : "base";
}

const ROLE_ORDER: Record<Role, number> = { base: 0, update: 1, dlc: 2 };

/** Every list shows a game's files in the same order: the game, its update, its DLC. */
export function byRole(a: { role: Role }, b: { role: Role }): number {
	return ROLE_ORDER[a.role] - ROLE_ORDER[b.role];
}

export function extensionOf(path: string): string {
	return path.split(".").pop()?.toLowerCase() ?? "";
}

/** The game a file on the computer belongs to, as the library read it. */
export function gameOfFile(
	library: ScanResult | null,
	path: string,
): { game: Game | null; role: Role } {
	const index =
		library?.library.files.findIndex((file) => file.fullPath === path) ?? -1;
	const game =
		library?.library.games.find((g) => g.files.includes(index)) ?? null;
	return { game, role: game ? roleOf(game, index) : "base" };
}

/** "NSP → NSZ" as format tags. */
export function FormatChange({ from, to }: { from: string; to: string }) {
	if (from === to) {
		return (
			<span className="format" data-format={from}>
				{from.toUpperCase()}
			</span>
		);
	}
	return (
		<span className="format-change">
			<span className="format" data-format={from}>
				{from.toUpperCase()}
			</span>
			<span className="arrow" aria-hidden="true">
				→
			</span>
			<span className="format" data-format={to}>
				{to.toUpperCase()}
			</span>
		</span>
	);
}
