import { useEffect, useMemo, useState } from "react";
import type { ArtFiles, ScanResult } from "../api";
import {
	COLUMNS,
	type ColumnContext,
	type ColumnId,
	DEFAULT_COLUMNS,
	type DrivePresence,
} from "../columns";
import { DEFAULT_FILTERS, type Filters, passes } from "../filters";
import { bestFiles, copies, pickTitle } from "../format";
import { NACP_ORDER, useI18n } from "../i18n/i18n";
import { usePref } from "../prefs";
import { CoverGrid } from "./cover-grid";
import { GameRow } from "./game-row";
import {
	ColumnsMenu,
	type CoverPrefs,
	CoversMenu,
	DEFAULT_COVER_PREFS,
	FiltersMenu,
} from "./view-menus";

export function Empty({
	title,
	text,
	children,
}: {
	title: string;
	text?: string;
	children?: React.ReactNode;
}) {
	return (
		<div className="empty">
			<div className="empty-card">
				<h1>{title}</h1>
				{text && <p className="muted">{text}</p>}
				{children}
			</div>
		</div>
	);
}

interface GameListProps {
	result: ScanResult;
	art: Record<string, ArtFiles>;
	/** PC library: the drives each game is on; the "On drives" column shows only then. */
	presence?: Record<string, DrivePresence[]>;
	checked: Set<string>;
	onChecked: (checked: Set<string>) => void;
	selected: string | null;
	onSelect: (applicationId: string) => void;
	onOrder?: (applicationIds: string[]) => void;
	/** PC library: the drives read, for the "missing on the drive" filter. */
	drives?: { name: string; label: string }[];
}

type View = "list" | "covers";
type SortColumn = "name" | ColumnId;

/** The games of one tab, as a list or as covers; each with a checkbox, as in Wii Backup Manager. */
export function GameList({
	result,
	art,
	presence,
	checked,
	onChecked,
	selected,
	onSelect,
	onOrder,
	drives,
}: GameListProps) {
	const { t, locale } = useI18n();
	const [query, setQuery] = useState("");
	const [sort, setSort] = useState<{ column: SortColumn; descending: boolean }>(
		{ column: "name", descending: false },
	);
	const [view, setView] = usePref<{ mode: View }>("mode", { mode: "list" });
	const [shown, setShown] = usePref<Record<ColumnId, boolean>>(
		"columns",
		DEFAULT_COLUMNS,
	);
	const [filters, setFilters] = usePref<Filters>("filters", DEFAULT_FILTERS);
	const [coverPrefs, setCoverPrefs] = usePref<CoverPrefs>(
		"covers",
		DEFAULT_COVER_PREFS,
	);
	const { library, icons, gametdb } = result;
	const order = NACP_ORDER[locale];
	const columns = COLUMNS.filter(
		(column) => shown[column.id] && (column.id !== "status" || presence),
	);

	const genres = useMemo(
		() =>
			[
				...new Set(Object.values(gametdb).flatMap((entry) => entry.genres)),
			].sort(),
		[gametdb],
	);

	const rows = useMemo(() => {
		const needle = query.trim().toLocaleLowerCase(locale);
		const direction = sort.descending ? -1 : 1;
		const column = COLUMNS.find((c) => c.id === sort.column);
		return library.games
			.map((game) => {
				const title = pickTitle(game.titles, order);
				const context: ColumnContext = {
					files: library.files,
					gametdb: gametdb[game.applicationId],
					name: title?.name ?? t("Game.Unknown"),
					locale,
					t,
					onDrives: presence?.[game.applicationId] ?? [],
					shown: presence ? bestFiles(game, library.files) : game.files,
				};
				return {
					game,
					title,
					context,
					key: column ? column.sortKey(game, context) : context.name,
				};
			})
			.filter(
				({ game, context }) =>
					(!needle ||
						context.name.toLocaleLowerCase(locale).includes(needle)) &&
					passes(
						game,
						library.files,
						context.gametdb,
						filters,
						presence ? context.onDrives : undefined,
					),
			)
			.sort((a, b) =>
				typeof a.key === "number" && typeof b.key === "number"
					? direction * (a.key - b.key)
					: direction * String(a.key).localeCompare(String(b.key), locale),
			);
	}, [library, gametdb, presence, query, sort, filters, order, locale, t]);

	const visible = rows.map((row) => row.game.applicationId);
	// The order shown, for the queues: a transfer or conversion goes down the list as it is sorted.
	const shownOrder = visible.join();
	useEffect(
		() => onOrder?.(shownOrder ? shownOrder.split(",") : []),
		[shownOrder, onOrder],
	);
	const allChecked =
		visible.length > 0 && visible.every((id) => checked.has(id));
	const toggle = (id: string) => {
		const next = new Set(checked);
		if (!next.delete(id)) {
			next.add(id);
		}
		onChecked(next);
	};
	const toggleAll = () => {
		const next = new Set(checked);
		for (const id of visible) {
			if (allChecked) {
				next.delete(id);
			} else {
				next.add(id);
			}
		}
		onChecked(next);
	};
	const toggleSort = (column: SortColumn) =>
		setSort((previous) => ({
			column,
			descending:
				previous.column === column ? !previous.descending : column === "size",
		}));
	const template = [
		"28px",
		"minmax(140px, 1fr)",
		...columns.map((column) => column.width),
	].join(" ");

	return (
		<section className="games">
			<div className="games-bar">
				<input
					type="search"
					placeholder={t("Library.Search")}
					value={query}
					onChange={(e) => setQuery(e.target.value)}
				/>
				<fieldset className="segmented">
					{(["list", "covers"] as const).map((value) => (
						<button
							key={value}
							type="button"
							data-active={view.mode === value}
							onClick={() => setView({ mode: value })}
						>
							{t(value === "list" ? "View.List" : "View.Covers")}
						</button>
					))}
				</fieldset>
				<FiltersMenu
					filters={filters}
					genres={genres}
					drives={presence ? drives : undefined}
					onChange={setFilters}
				/>
				{view.mode === "list" ? (
					<ColumnsMenu
						columns={shown}
						hasStatus={Boolean(presence)}
						onChange={setShown}
					/>
				) : (
					<CoversMenu prefs={coverPrefs} onChange={setCoverPrefs} />
				)}
				<span className="count muted">
					{t("Library.Showing", {
						SHOWN: rows.length,
						TOTAL: library.games.length,
					})}
				</span>
			</div>
			{view.mode === "covers" ? (
				<CoverGrid
					games={rows.map((row) => row.game)}
					art={art}
					icons={icons}
					prefs={coverPrefs}
					checked={checked}
					onToggle={toggle}
					selected={selected}
					onSelect={onSelect}
				/>
			) : (
				<div
					className="table"
					style={{ "--columns": template } as React.CSSProperties}
				>
					<div className="row head">
						<input
							type="checkbox"
							className="row-check"
							aria-label={t("Select.All")}
							checked={allChecked}
							onChange={toggleAll}
						/>
						<button
							type="button"
							className="head-cell"
							data-sort={
								sort.column === "name"
									? sort.descending
										? "desc"
										: "asc"
									: undefined
							}
							onClick={() => toggleSort("name")}
						>
							{t("Columns.Game")}
						</button>
						{columns.map((column) => (
							<button
								key={column.id}
								type="button"
								className={column.numeric ? "head-cell numeric" : "head-cell"}
								data-sort={
									sort.column === column.id
										? sort.descending
											? "desc"
											: "asc"
										: undefined
								}
								onClick={() => toggleSort(column.id)}
							>
								{t(column.label)}
							</button>
						))}
					</div>
					{rows.map(({ game, title, context }) => (
						<GameRow
							key={game.applicationId}
							copies={presence ? copies(game) : 1}
							game={game}
							columns={columns}
							context={context}
							publisher={title?.publisher}
							icon={icons[game.applicationId]}
							checked={checked.has(game.applicationId)}
							onToggle={() => toggle(game.applicationId)}
							selected={game.applicationId === selected}
							onSelect={() => onSelect(game.applicationId)}
						/>
					))}
				</div>
			)}
		</section>
	);
}
