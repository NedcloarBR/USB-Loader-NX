import { open } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
	type ArtFiles,
	api,
	type CompressLevel,
	type ConvertItem,
	type ConvertMode,
	type Drive,
	type FileReport,
	type Game,
	type JobDone,
	type JobProgress,
	type KeysStatus,
	type ScanProgress,
	type ScanResult,
	type SourceFile,
	type TransferPlan,
} from "./api";
import type { DrivePresence } from "./columns";
import { AddMenu } from "./components/add-menu";
import { ConvertMenu } from "./components/convert-menu";
import { Dialog } from "./components/dialog";
import { DriveBar } from "./components/drive-bar";
import {
	byRole,
	extensionOf,
	FormatChange,
	gameOfFile,
	type Role,
	roleOf,
} from "./components/game-bits";
import { GameDetails } from "./components/game-details";
import { GameIcon } from "./components/game-row";
import { Header } from "./components/header";
import { Empty, GameList } from "./components/library";
import { SelectMenu } from "./components/select-menu";
import { Statusbar } from "./components/statusbar";
import { JobBar } from "./components/transfer-bar";
import { TransferMenu } from "./components/transfer-menu";
import { bestFiles, clock, formatBytes, pickTitle } from "./format";
import {
	I18nContext,
	isLocale,
	type Locale,
	NACP_ORDER,
	systemLocale,
	translate,
	useI18n,
} from "./i18n/i18n";
import { usePref } from "./prefs";

export type ScanState =
	| { kind: "idle" }
	| {
			kind: "scanning";
			progress: ScanProgress | null;
			/** The last read, still used for the "On drives" column and its filter while this one runs. */
			last?: ScanResult;
	  }
	| { kind: "done"; result: ScanResult }
	| { kind: "error"; message: string };

export interface ArtProgress {
	done: number;
	total: number;
}

/** "library", or a drive's mount path. */
type Tab = string;

/** A transfer to a drive: application id → its files in the queue, and the files already written. */
interface Transfer {
	drive: string;
	games: Record<string, string[]>;
	done: Set<string>;
}
const LIBRARY = "library";
/** The same empty set every time, so a tab with nothing checked does not look changed on each render. */
const NOTHING_CHECKED = new Set<string>();

/** The newest version of a game in a list: its update's, else its own. */
function newest(game: Game | undefined): number {
	return game?.update?.version ?? game?.base?.version ?? -1;
}

/** The drive's games as last read, also while it is read again. */
function lastResultOf(scan: ScanState | undefined): ScanResult | undefined {
	if (scan?.kind === "done") {
		return scan.result;
	}
	return scan?.kind === "scanning" ? scan.last : undefined;
}

function resultOf(scan: ScanState | undefined): ScanResult | null {
	return scan?.kind === "done" ? scan.result : null;
}

/** The files of these games: every one of them, or (`best`) one copy of each title, the best, as a transfer sends. */
/** `order`: the games as the list shows them; the files follow it (a game not shown goes last). */
function filesOf(
	result: ScanResult,
	ids: Set<string>,
	best = false,
	order: string[] = [],
): FileReport[] {
	const position = new Map(order.map((id, index) => [id, index]));
	const at = (game: Game) => position.get(game.applicationId) ?? order.length;
	const games = result.library.games
		.filter((game) => ids.has(game.applicationId))
		.sort((a, b) => at(a) - at(b));
	const indices = [
		...new Set(
			games.flatMap((game) =>
				best ? bestFiles(game, result.library.files) : game.files,
			),
		),
	];
	return indices.flatMap((index) => result.library.files[index] ?? []);
}

/** A game's folder on the drive: its name, without what Windows, exFAT and FAT32 refuse in a name ("A: B" → "A - B"). */
function folderName(name: string): string {
	const refused = '<>"/\\|?*';
	const clean = [...name]
		.map((char) => {
			if (char === ":") {
				return " - ";
			}
			return char.charCodeAt(0) < 32 || refused.includes(char) ? " " : char;
		})
		.join("")
		.replace(/\s+/g, " ")
		.trim()
		.replace(/[. ]+$/, "")
		.slice(0, 120)
		.trim();
	return clean || "Game";
}

function sourceFile(file: FileReport): SourceFile {
	return {
		fullPath: file.fullPath,
		relative: file.path,
		size: file.size,
		format: file.format,
		nczMode: file.nczMode,
	};
}

/** Which checked files each conversion applies to (the same rules as the backend's). */
function convertCounts(files: FileReport[]): Record<ConvertMode, number> {
	const compressed = (file: FileReport) =>
		file.format === "nsz" || file.format === "xcz";
	return {
		toBlock: files.filter((file) => file.nczMode === "solid").length,
		decompress: files.filter(compressed).length,
		compress: files.filter((file) => !compressed(file)).length,
	};
}

type Confirm =
	| {
			kind: "transfer";
			drive: Drive;
			/** Both plans, asked for together: the compress option only switches between them. */
			plans: { plain: TransferPlan; compressed: TransferPlan };
			ids: string[];
	  }
	| { kind: "convert"; mode: ConvertMode; items: ConvertItem[] }
	| {
			kind: "remove";
			drive: Drive;
			files: string[];
			size: number;
			ids: string[];
	  }
	| { kind: "done"; done: JobDone };

export function App() {
	const [locale, setLocale] = useState<Locale>(systemLocale);
	const [keys, setKeys] = useState<KeysStatus | null>(null);
	const [tab, setTab] = useState<Tab>(LIBRARY);
	const [drives, setDrives] = useState<Drive[]>([]);
	const [driveScans, setDriveScans] = useState<Record<string, ScanState>>({});
	const [sources, setSources] = useState<string[]>([]);
	const [outputDir, setOutputDir] = useState<string | null>(null);
	const [libraryScan, setLibraryScan] = useState<ScanState>({ kind: "idle" });
	const [art, setArt] = useState<Record<string, ArtFiles>>({});
	const [artProgress, setArtProgress] = useState<ArtProgress | null>(null);
	const [checked, setChecked] = useState<Record<Tab, Set<string>>>({});
	const [selected, setSelected] = useState<Record<Tab, string | null>>({});
	const [job, setJob] = useState<JobProgress | null>(null);
	// The transfer running: each game's files in the queue and the ones already on the drive.
	const [transfer, setTransfer] = useState<Transfer | null>(null);
	const transferRef = useRef<Transfer | null>(null);
	// Each tab's games in the order the list shows them.
	const listOrder = useRef<Record<Tab, string[]>>({});
	const [confirm, setConfirm] = useState<Confirm | null>(null);
	// "Write art to the drive": busy while it downloads and writes, then what it did until the next click.
	const [artWrite, setArtWrite] = useState<
		| { state: "idle" }
		| { state: "busy" }
		| { state: "done"; written: number; already: number }
		| { state: "error"; message: string }
	>({ state: "idle" });
	// What the art button said belongs to the drive it was clicked on.
	useEffect(() => setArtWrite({ state: "idle" }), [tab]);
	const [compressOnTransfer, setCompressOnTransfer] = usePref<{ on: boolean }>(
		"transferCompress",
		{ on: false },
	);
	const [level, setLevel] = usePref<{ level: CompressLevel }>("compressLevel", {
		level: "fast",
	});

	const i18n = useMemo(
		() => ({
			locale,
			t: (key: string, args?: Record<string, string | number>) =>
				translate(locale, key, args),
		}),
		[locale],
	);
	const { t } = i18n;
	const library = resultOf(libraryScan);
	const currentDrive = drives.find((drive) => drive.path === tab) ?? null;
	const checkedOf = (key: Tab) => checked[key] ?? NOTHING_CHECKED;

	/** For each game of the library, the drives that have it (green when the same version). */
	const copyingSource = job?.source ?? null;
	const copyingPercent =
		job && job.size > 0 ? Math.floor((job.bytes * 100) / job.size) : 0;
	const presence = useMemo(() => {
		if (!library) {
			return undefined;
		}
		const transferDrive = transfer
			? drives.find((drive) => drive.path === transfer.drive)
			: undefined;
		/** A game in the queue: queued, copying, or all its files already on the drive. */
		const queued = (id: string): DrivePresence | null => {
			const files = transfer?.games[id];
			if (!transferDrive || !files) {
				return null;
			}
			const name = transferDrive.name;
			if (files.every((file) => transfer?.done.has(file))) {
				return { name, sameVersion: true };
			}
			if (copyingSource && files.includes(copyingSource)) {
				return {
					name,
					sameVersion: false,
					state: "copying",
					percent: copyingPercent,
				};
			}
			return { name, sameVersion: false, state: "queued" };
		};
		const onDrives = drives.flatMap((drive) => {
			const result = lastResultOf(driveScans[drive.path]);
			return result
				? [
						{
							drive,
							games: new Map(
								result.library.games.map((game) => [game.applicationId, game]),
							),
						},
					]
				: [];
		});
		return Object.fromEntries(
			library.library.games.map((game) => [
				game.applicationId,
				(() => {
					const inQueue = queued(game.applicationId);
					const found = onDrives.flatMap(
						({ drive, games }): DrivePresence[] => {
							const there = games.get(game.applicationId);
							return there && drive.name !== inQueue?.name
								? [
										{
											name: drive.name,
											sameVersion: newest(there) === newest(game),
										},
									]
								: [];
						},
					);
					return inQueue ? [...found, inQueue] : found;
				})(),
			]),
		);
	}, [library, drives, driveScans, transfer, copyingSource, copyingPercent]);

	// The newest read of each drive: an older one that ends later does not overwrite it.
	const driveReads = useRef<Record<string, number>>({});
	/** `quiet`: the list stays as it is while the drive is read (during a transfer). */
	const readDrive = useCallback(
		async (path: string, quiet = false) => {
			const read = (driveReads.current[path] ?? 0) + 1;
			driveReads.current[path] = read;
			const current = () => driveReads.current[path] === read;
			// The free space too, which the bar at the bottom shows.
			api
				.listDrives()
				.then((found) =>
					setDrives((previous) =>
						previous.map(
							(drive) => found.find((f) => f.path === drive.path) ?? drive,
						),
					),
				)
				.catch(() => undefined);
			if (!quiet) {
				setDriveScans((previous) => ({
					...previous,
					[path]: {
						kind: "scanning",
						progress: null,
						last: lastResultOf(previous[path]),
					},
				}));
			}
			const unlisten = quiet
				? () => undefined
				: await api.onScanProgress(
						(progress) =>
							current() &&
							setDriveScans((previous) => ({
								...previous,
								[path]: {
									kind: "scanning",
									progress,
									last: lastResultOf(previous[path]),
								},
							})),
					);
			try {
				const scanned = await api.scan(path, NACP_ORDER[locale]);
				if (!current()) {
					return;
				}
				setArt((previous) => ({ ...previous, ...scanned.art }));
				setDriveScans((previous) => ({
					...previous,
					[path]: { kind: "done", result: scanned },
				}));
			} catch (error) {
				if (current() && !quiet) {
					setDriveScans((previous) => ({
						...previous,
						[path]: { kind: "error", message: String(error) },
					}));
				}
			} finally {
				unlisten();
			}
		},
		[locale],
	);

	// During a transfer the drive is read again as each game ends, one read at a time.
	const quietRead = useRef<{ busy: boolean; again: string | null }>({
		busy: false,
		again: null,
	});
	const readDriveQuietly = useCallback(
		async (path: string) => {
			const state = quietRead.current;
			if (state.busy) {
				state.again = path;
				return;
			}
			state.busy = true;
			let next: string | null = path;
			while (next) {
				state.again = null;
				await readDrive(next, true);
				next = state.again;
			}
			state.busy = false;
		},
		[readDrive],
	);

	const readLibrary = useCallback(async () => {
		setLibraryScan({ kind: "scanning", progress: null });
		const unlisten = await api.onSourcesProgress((progress) =>
			setLibraryScan({ kind: "scanning", progress }),
		);
		try {
			const scanned = await api.scanSources(NACP_ORDER[locale]);
			setArt((previous) => ({ ...scanned.art, ...previous }));
			setLibraryScan({ kind: "done", result: scanned });
		} catch (error) {
			setLibraryScan({ kind: "error", message: String(error) });
		} finally {
			unlisten();
		}
	}, [locale]);

	/** Drives plugged in get a tab (and are read); a drive that left loses its tab. */
	const refreshDrives = useCallback(async () => {
		const found = await api.listDrives().catch(() => [] as Drive[]);
		setDrives(found);
		setTab((current) =>
			current === LIBRARY || found.some((drive) => drive.path === current)
				? current
				: LIBRARY,
		);
		setDriveScans((previous) =>
			Object.fromEntries(
				Object.entries(previous).filter(([path]) =>
					found.some((drive) => drive.path === path),
				),
			),
		);
		return found;
	}, []);

	/** "Refresh": the drives plugged in, then each drive and the PC library read again, one after the other. */
	const refreshAll = async () => {
		const found = await refreshDrives();
		for (const drive of found) {
			await readDrive(drive.path);
		}
		if (sources.length > 0) {
			await readLibrary();
		}
	};

	useEffect(() => {
		api.getLanguage().then((saved) => isLocale(saved) && setLocale(saved));
		api.keysStatus().then(setKeys);
		api.getSources().then(setSources);
		api.getOutputDir().then(setOutputDir);
		refreshDrives();
	}, [refreshDrives]);

	// Every drive is read once it has a tab, with the keys loaded.
	useEffect(() => {
		if (!keys?.loaded) {
			return;
		}
		for (const drive of drives) {
			if (!driveScans[drive.path]) {
				readDrive(drive.path);
			}
		}
	}, [keys?.loaded, drives, driveScans, readDrive]);

	useEffect(() => {
		document.documentElement.lang = locale;
	}, [locale]);

	useEffect(() => {
		if (keys?.loaded && sources.length > 0) {
			readLibrary();
		} else if (sources.length === 0) {
			setLibraryScan({ kind: "idle" });
		}
	}, [keys?.loaded, sources, readLibrary]);

	useEffect(() => {
		const ready = api.onArtReady(({ applicationId, kind, path }) =>
			setArt((previous) => ({
				...previous,
				[applicationId]: { ...previous[applicationId], [kind]: path },
			})),
		);
		const progress = api.onArtProgress((value) =>
			setArtProgress(value.done >= value.total ? null : value),
		);
		const moving = api.onJobProgress(setJob);
		return () => {
			for (const listener of [ready, progress, moving]) {
				listener.then((unlisten) => unlisten());
			}
		};
	}, []);

	useEffect(() => {
		const file = api.onJobFile(({ source, ok }) => {
			const current = transferRef.current;
			if (!ok || !current) {
				return;
			}
			const done = new Set(current.done).add(source);
			transferRef.current = { ...current, done };
			setTransfer(transferRef.current);
			const game = Object.values(current.games).find((files) =>
				files.includes(source),
			);
			if (game?.every((path) => done.has(path))) {
				readDriveQuietly(current.drive);
			}
		});
		const done = api.onJobDone(async (result) => {
			setJob(null);
			setConfirm({ kind: "done", done: result });
			if (result.converted) {
				await readLibrary();
			}
			const finished = transferRef.current;
			if (result.toDrive && finished) {
				const found = await refreshDrives();
				if (found.some((drive) => drive.path === finished.drive)) {
					await readDrive(finished.drive);
				}
			}
			transferRef.current = null;
			setTransfer(null);
		});
		return () => {
			for (const listener of [file, done]) {
				listener.then((unlisten) => unlisten());
			}
		};
	}, [readLibrary, readDrive, readDriveQuietly, refreshDrives]);

	const chooseKeys = async () => {
		const file = await open({
			filters: [{ name: "prod.keys", extensions: ["keys", "txt"] }],
		});
		if (typeof file === "string") {
			setKeys(await api.setKeysPath(file));
		}
	};

	const addSources = async (directory: boolean) => {
		const picked = await open(
			directory
				? { directory: true, multiple: true }
				: {
						multiple: true,
						filters: [
							{
								name: "NSP, NSZ, XCI, XCZ",
								extensions: ["nsp", "nsz", "xci", "xcz"],
							},
						],
					},
		);
		const paths = Array.isArray(picked)
			? picked
			: typeof picked === "string"
				? [picked]
				: [];
		if (paths.length > 0) {
			setSources(await api.setSources(paths, []));
			setTab(LIBRARY);
		}
	};

	const chooseOutput = async () => {
		const folder = await open({ directory: true });
		if (typeof folder !== "string") {
			return null;
		}
		setSources(await api.setOutputDir(folder));
		setOutputDir(folder);
		return folder;
	};

	const changeLocale = (next: Locale) => {
		setLocale(next);
		api.setLanguage(next);
	};

	const setTabChecked = (key: Tab, next: Set<string>) =>
		setChecked((previous) => ({ ...previous, [key]: next }));

	const selectIn = (key: Tab, games: Game[], id: string) => {
		const ids = games.map((game) => game.applicationId);
		const current = checkedOf(key);
		if (id === "all") {
			setTabChecked(key, new Set(ids));
		} else if (id === "none") {
			setTabChecked(key, new Set());
		} else if (id === "invert") {
			setTabChecked(key, new Set(ids.filter((game) => !current.has(game))));
		} else if (id === "warnings") {
			setTabChecked(
				key,
				new Set(
					games
						.filter((game) => game.warnings.length > 0)
						.map((game) => game.applicationId),
				),
			);
		} else if (id.startsWith("missing:")) {
			const name = id.slice("missing:".length);
			setTabChecked(
				key,
				new Set(
					ids.filter(
						(game) =>
							!(presence?.[game] ?? []).some(
								(drive) => drive.name === name && drive.sameVersion,
							),
					),
				),
			);
		}
	};

	const keepOrder = useCallback(
		(ids: string[]) => {
			listOrder.current[tab] = ids;
		},
		[tab],
	);
	const libraryChecked = checkedOf(LIBRARY);
	const checkedFiles = library
		? filesOf(library, libraryChecked, false, listOrder.current[LIBRARY])
		: [];
	// What a transfer would send: the best copy of each title.
	const checkedSize = (
		library ? filesOf(library, libraryChecked, true) : []
	).reduce((sum, file) => sum + file.size, 0);

	const planTransfer = async (drive: Drive) => {
		// On the drive each game goes in a folder with its name, its files right in it: games/<name>/<file>.
		const best = (
			library
				? filesOf(library, libraryChecked, true, listOrder.current[LIBRARY])
				: []
		).map((file) => {
			const game = gameOfFile(library, file.fullPath).game;
			const fileName = file.path.split(/[\\/]/).pop() ?? file.path;
			const name = game
				? (pickTitle(game.titles, NACP_ORDER[locale])?.name ??
					game.applicationId)
				: fileName.replace(/\.[^.]+$/, "");
			return {
				...sourceFile(file),
				relative: `${folderName(name)}/${fileName}`,
			};
		});
		const [plain, compressed] = await Promise.all([
			api.planTransfer(drive.path, best, false),
			api.planTransfer(drive.path, best, true),
		]);
		setConfirm({
			kind: "transfer",
			drive,
			plans: { plain, compressed },
			ids: [...libraryChecked],
		});
	};

	const startTransfer = async (
		drive: Drive,
		plan: TransferPlan,
		ids: string[],
	) => {
		setConfirm(null);
		const sent = plan.files.filter(
			(file) => file.action !== "skip" && !file.problem,
		);
		const games: Record<string, string[]> = {};
		for (const file of sent) {
			const id = gameOfFile(library, file.source).game?.applicationId;
			if (id) {
				games[id] = [...(games[id] ?? []), file.source];
			}
		}
		transferRef.current = { drive: drive.path, games, done: new Set() };
		setTransfer(transferRef.current);
		await api.startJobs(
			sent.map((file) => ({
				kind: file.action === "convert" ? "toBlock" : "copy",
				source: file.source,
				target: file.target,
				name: `${drive.name} · ${file.relative}`,
				size: file.size,
				mode: file.action === "convert" ? (file.mode ?? "toBlock") : null,
				level: level.level,
			})),
			// The games' art goes first, so the console shows it without internet.
			{
				drive: drive.path,
				games: (library?.library.games ?? [])
					.filter((game) => ids.includes(game.applicationId))
					.map((game) => ({
						applicationId: game.applicationId,
						names: game.titles.map((title) => title.name),
					})),
			},
		);
	};

	const planConvert = async (mode: ConvertMode) => {
		if (!outputDir && !(await chooseOutput())) {
			return;
		}
		setConfirm({
			kind: "convert",
			mode,
			items: await api.planConvert(checkedFiles.map(sourceFile), mode),
		});
	};

	const startConvert = async (mode: ConvertMode, items: ConvertItem[]) => {
		setConfirm(null);
		await api.startJobs(
			items
				.filter((item) => !item.skip)
				.map((item) => ({
					kind: "convert",
					source: item.source,
					target: item.target,
					name: item.name,
					size: item.size,
					mode,
					level: level.level,
				})),
		);
	};

	const planRemove = (drive: Drive) => {
		const result = resultOf(driveScans[drive.path]);
		if (!result) {
			return;
		}
		const ids = checkedOf(drive.path);
		const files = filesOf(result, ids);
		setConfirm({
			kind: "remove",
			drive,
			files: files.map((file) => file.path),
			size: files.reduce((sum, file) => sum + file.size, 0),
			ids: [...ids],
		});
	};

	const remove = async (drive: Drive, files: string[], ids: string[]) => {
		setConfirm(null);
		await api.removeGames(drive.path, files, ids);
		setTabChecked(drive.path, new Set());
		await refreshDrives();
		await readDrive(drive.path);
	};

	const writeArt = async (drive: Drive) => {
		const result = resultOf(driveScans[drive.path]);
		if (!result) {
			return;
		}
		setArtWrite({ state: "busy" });
		try {
			const written = await api.writeArtToDrive(
				drive.path,
				result.library.games.map((game) => ({
					applicationId: game.applicationId,
					names: game.titles.map((title) => title.name),
				})),
			);
			setArt((previous) => ({ ...previous, ...written.art }));
			setArtWrite({
				state: "done",
				written: written.written,
				already: written.already,
			});
		} catch (error) {
			setArtWrite({ state: "error", message: String(error) });
		}
	};

	const state: ScanState =
		tab === LIBRARY ? libraryScan : (driveScans[tab] ?? { kind: "idle" });
	const result = resultOf(state);
	const current =
		result?.library.games.find(
			(game) => game.applicationId === selected[tab],
		) ?? null;
	const busy = job !== null;

	const body = () => {
		if (!keys?.loaded) {
			return (
				<Empty title={t("Keys.Missing")} text={t("Keys.MissingText")}>
					<button type="button" className="primary" onClick={chooseKeys}>
						{t("Keys.Choose")}
					</button>
				</Empty>
			);
		}
		if (state.kind === "scanning") {
			const progress = state.progress;
			const ratio =
				progress && progress.total > 0 ? progress.done / progress.total : 0;
			return (
				<Empty
					title={t("Library.Scanning", {
						DONE: progress?.done ?? 0,
						TOTAL: progress?.total ?? 0,
					})}
				>
					<span className="meter wide" aria-hidden="true">
						<span style={{ width: `${Math.round(ratio * 100)}%` }} />
					</span>
					<p className="muted ellipsis">{progress?.current}</p>
				</Empty>
			);
		}
		if (state.kind === "error") {
			return (
				<Empty
					title={state.message === "noKeys" ? t("Keys.Missing") : state.message}
				/>
			);
		}
		if (!result || result.library.files.length === 0) {
			return tab === LIBRARY ? (
				<Empty title={t("Files.Empty")} text={t("Files.EmptyText")} />
			) : (
				<Empty title={t("Library.Empty")} />
			);
		}
		return (
			<GameList
				result={result}
				art={art}
				presence={tab === LIBRARY ? presence : undefined}
				checked={checkedOf(tab)}
				onChecked={(next) => setTabChecked(tab, next)}
				selected={selected[tab] ?? null}
				onSelect={(id) =>
					setSelected((previous) => ({ ...previous, [tab]: id }))
				}
				onOrder={keepOrder}
				drives={tab === LIBRARY ? drives : undefined}
			/>
		);
	};

	const libraryActions = (
		<>
			<AddMenu
				sources={sources}
				onAddFiles={() => addSources(false)}
				onAddFolder={() => addSources(true)}
				onRemove={async (source) =>
					setSources(await api.setSources([], [source]))
				}
			/>
			<SelectMenu
				extra={drives.map((drive) => ({
					id: `missing:${drive.name}`,
					label: t("Select.MissingOn", { DRIVE: drive.name }),
				}))}
				onSelect={(id) => selectIn(LIBRARY, library?.library.games ?? [], id)}
			/>
			<TransferMenu
				drives={drives}
				size={checkedSize}
				disabled={libraryChecked.size === 0 || busy}
				onTransfer={planTransfer}
			/>
			<ConvertMenu
				counts={convertCounts(checkedFiles)}
				disabled={libraryChecked.size === 0 || busy}
				onConvert={planConvert}
			/>
			<span className="output-folder">
				<span className="muted">{t("Convert.Output")}</span>
				<span className="ellipsis" title={outputDir ?? undefined}>
					{outputDir ?? t("Convert.NoOutput")}
				</span>
				<button type="button" className="link" onClick={chooseOutput}>
					{t("Convert.Change")}
				</button>
			</span>
		</>
	);

	const driveActions = currentDrive && (
		<>
			<SelectMenu
				extra={[]}
				onSelect={(id) => selectIn(tab, result?.library.games ?? [], id)}
			/>
			<button
				type="button"
				className="danger"
				disabled={checkedOf(tab).size === 0 || busy}
				onClick={() => planRemove(currentDrive)}
			>
				{t("Remove.Action", { COUNT: checkedOf(tab).size })}
			</button>
			<button
				type="button"
				className="ghost"
				disabled={!result?.isDriveRoot || artWrite.state === "busy"}
				onClick={() => writeArt(currentDrive)}
			>
				{t(artWrite.state === "busy" ? "Art.Writing" : "Art.Write")}
			</button>
			{artWrite.state === "done" && (
				<span className="muted">
					{artWrite.written > 0
						? t("Art.Written", { COUNT: artWrite.written })
						: t("Art.AllThere", { COUNT: artWrite.already })}
				</span>
			)}
			{artWrite.state === "error" && (
				<span className="error">
					{t(artWrite.message === "noSpace" ? "Art.NoSpace" : "Art.Failed", {
						ERROR: artWrite.message,
					})}
				</span>
			)}
			<button
				type="button"
				className="ghost"
				onClick={() => readDrive(currentDrive.path)}
			>
				{t("Library.Rescan")}
			</button>
		</>
	);

	return (
		<I18nContext.Provider value={i18n}>
			<div className="shell">
				<Header onLocale={changeLocale} />

				<nav className="tabs-row">
					<button
						type="button"
						className="tab"
						data-active={tab === LIBRARY}
						onClick={() => setTab(LIBRARY)}
					>
						{t("Files.Tab")}
						<span className="tab-count">
							{library?.library.games.length ?? 0}
						</span>
					</button>
					{drives.map((drive) => (
						<button
							key={drive.path}
							type="button"
							className="tab"
							data-active={tab === drive.path}
							title={drive.path}
							onClick={() => setTab(drive.path)}
						>
							<span className="tab-drive">{drive.name}</span>
							<span className="ellipsis">
								{drive.label || t("Drives.NoLabel")}
							</span>
							<span className="tab-count">
								{resultOf(driveScans[drive.path])?.library.games.length ?? "…"}
							</span>
						</button>
					))}
					<button
						type="button"
						className="ghost"
						disabled={busy}
						onClick={refreshAll}
					>
						{t("Drives.Refresh")}
					</button>
				</nav>

				<div className="action-bar">
					{tab === LIBRARY ? libraryActions : driveActions}
				</div>

				<main className="library">
					{body()}
					<aside className="side">
						{current && result ? (
							<GameDetails
								game={current}
								files={result.library.files}
								icon={result.icons[current.applicationId]}
								art={art[current.applicationId] ?? {}}
								gametdb={result.gametdb[current.applicationId]}
								onClose={() =>
									setSelected((previous) => ({ ...previous, [tab]: null }))
								}
							/>
						) : (
							<p className="side-hint muted">{t("Library.SelectHint")}</p>
						)}
					</aside>
				</main>

				{job && (
					<JobBar
						progress={job}
						library={library}
						drives={drives}
						onCancel={() => api.cancelJobs()}
					/>
				)}
				<DriveBar drives={drives} current={currentDrive} />
				<Statusbar
					keys={keys}
					scan={state}
					artProgress={artProgress}
					onChooseKeys={chooseKeys}
				/>

				{confirm?.kind === "transfer" && (
					<TransferDialog
						drive={confirm.drive}
						plans={confirm.plans}
						library={library}
						compress={compressOnTransfer.on}
						onCompress={(on) => setCompressOnTransfer({ on })}
						level={level.level}
						onLevel={(value) => setLevel({ level: value })}
						onCancel={() => setConfirm(null)}
						onStart={() =>
							startTransfer(
								confirm.drive,
								compressOnTransfer.on
									? confirm.plans.compressed
									: confirm.plans.plain,
								confirm.ids,
							)
						}
					/>
				)}
				{confirm?.kind === "convert" && (
					<ConvertDialog
						mode={confirm.mode}
						items={confirm.items}
						output={outputDir ?? ""}
						library={library}
						level={level.level}
						onLevel={(value) => setLevel({ level: value })}
						onCancel={() => setConfirm(null)}
						onStart={() => startConvert(confirm.mode, confirm.items)}
					/>
				)}
				{confirm?.kind === "remove" && (
					<RemoveDialog
						drive={confirm.drive}
						result={resultOf(driveScans[confirm.drive.path])}
						files={confirm.files}
						size={confirm.size}
						ids={confirm.ids}
						onCancel={() => setConfirm(null)}
						onConfirm={() => remove(confirm.drive, confirm.files, confirm.ids)}
					/>
				)}
				{confirm?.kind === "done" && (
					<DoneDialog
						done={confirm.done}
						library={library}
						drives={drives}
						onClose={() => setConfirm(null)}
					/>
				)}
			</div>
		</I18nContext.Provider>
	);
}

interface TransferDialogProps {
	drive: Drive;
	plans: { plain: TransferPlan; compressed: TransferPlan };
	library: ScanResult | null;
	compress: boolean;
	onCompress: (on: boolean) => void;
	level: CompressLevel;
	onLevel: (level: CompressLevel) => void;
	onCancel: () => void;
	onStart: () => void;
}

/** The drive's space as a bar: what is used, what comes in (striped when compressing: at most that much), what is left. */
function SpaceBar({
	drive,
	incoming,
	estimate,
}: {
	drive: Drive;
	incoming: number;
	estimate: boolean;
}) {
	const { t, locale } = useI18n();
	const used = drive.total - drive.available;
	const coming = Math.min(incoming, drive.available);
	const free = Math.max(0, drive.available - incoming);
	const pct = (value: number) =>
		`${drive.total > 0 ? (value / drive.total) * 100 : 0}%`;
	return (
		<div className="space">
			<span className="space-bar" aria-hidden="true">
				<span className="used" style={{ width: pct(used) }} />
				<span
					className="incoming"
					data-estimate={estimate}
					style={{ width: pct(coming) }}
				/>
			</span>
			<span className="space-legend">
				<span>
					<i className="used" />
					{t("Space.Used", { SIZE: formatBytes(used, locale) })}
				</span>
				<span>
					<i className="incoming" data-estimate={estimate} />
					{t(estimate ? "Space.IncomingAtMost" : "Space.Incoming", {
						SIZE: formatBytes(incoming, locale),
					})}
				</span>
				<span>
					<i className="free" />
					{t(estimate ? "Space.FreeAtLeast" : "Space.Free", {
						SIZE: formatBytes(free, locale),
					})}
				</span>
			</span>
		</div>
	);
}

function TransferDialog({
	drive,
	plans,
	library,
	compress,
	onCompress,
	level,
	onLevel,
	onCancel,
	onStart,
}: TransferDialogProps) {
	const { t, locale } = useI18n();
	const plan = compress ? plans.compressed : plans.plain;
	const sending = plan.files.filter(
		(file) => file.action !== "skip" && !file.problem,
	);
	const skipped = plan.files.filter((file) => file.action === "skip");
	const blocked = plan.files.filter((file) => file.problem);
	const stop = plan.problem ?? (sending.length === 0 ? "nothing" : null);
	const extension = (path: string) =>
		path.split(".").pop()?.toLowerCase() ?? "";
	const compressing = sending.some((file) => file.mode === "compress");
	const solidFiles = sending.filter((file) => file.mode === "toBlock");
	const solid = solidFiles.length;
	const solidGrowth = solidFiles.reduce(
		(sum, file) => sum + Math.max(0, file.sizeAtMost - file.size),
		0,
	);
	const converting = sending.some((file) => file.action === "convert");
	// Compressing only applies to NSP and XCI going to the drive; with NSZ/XCZ only there is nothing to offer.
	const canCompress = plans.plain.files.some(
		(file) => file.action !== "skip" && /\.(nsp|xci)$/i.test(file.source),
	);

	const groups = new Map<
		string,
		{
			game: Game | null;
			size: number;
			rows: { file: TransferPlan["files"][number]; role: Role }[];
		}
	>();
	for (const file of sending) {
		const index =
			library?.library.files.findIndex((f) => f.fullPath === file.source) ?? -1;
		const game =
			library?.library.games.find((g) => g.files.includes(index)) ?? null;
		const key = game?.applicationId ?? file.source;
		const group = groups.get(key) ?? { game, size: 0, rows: [] };
		group.rows.push({ file, role: game ? roleOf(game, index) : "base" });
		group.size += file.size;
		groups.set(key, group);
	}

	return (
		<Dialog
			title={t("Transfer.Title", { DRIVE: drive.name })}
			subtitle={t("Transfer.Summary", {
				GAMES: groups.size,
				FILES: sending.length,
				SIZE: formatBytes(plan.total, locale),
			})}
			fixed={
				<>
					<div className="drive-card">
						<span className="tab-drive">{drive.name}</span>
						<span className="drive-card-text">
							<span className="drive-card-title">
								<strong>{drive.label || t("Drives.NoLabel")}</strong>
								<span className="tag">{drive.fileSystem.toUpperCase()}</span>
								{drive.partitionStyle && (
									<span className="tag">{drive.partitionStyle}</span>
								)}
							</span>
							<SpaceBar
								drive={drive}
								incoming={
									compressing || solid > 0 ? plan.totalAtMost : plan.total
								}
								estimate={compressing || solid > 0}
							/>
						</span>
					</div>
					{canCompress && (
						<label className="switch-option">
							<span>
								<strong>{t("Transfer.Compress")}</strong>
								<span className="muted">{t("Transfer.CompressText")}</span>
							</span>
							<input
								type="checkbox"
								role="switch"
								aria-checked={compress}
								checked={compress}
								onChange={(e) => onCompress(e.target.checked)}
							/>
						</label>
					)}
					{compressing && <LevelOption level={level} onLevel={onLevel} />}
					{stop && (
						<p className="error">
							{t(`Transfer.Problem.${stop}`, { FS: plan.fileSystem })}
						</p>
					)}
					{solid > 0 && (
						<p
							className="notice-line"
							data-kind="warn"
							title={t("Solid.Transfer")}
						>
							<span className="notice-icon" aria-hidden="true">
								⚠
							</span>
							{t(solidGrowth > 0 ? "Solid.LineGrowth" : "Solid.Line", {
								COUNT: solid,
								SIZE: formatBytes(solidGrowth, locale),
							})}
						</p>
					)}
					{converting && (
						<p
							className="notice-line"
							data-kind="info"
							title={t("Transfer.TempText")}
						>
							<span className="notice-icon" aria-hidden="true">
								⇣
							</span>
							{t("Transfer.TempLine", {
								NEEDED: formatBytes(plan.tempNeeded, locale),
								FREE: formatBytes(plan.tempFree, locale),
							})}
						</p>
					)}
				</>
			}
			onClose={onCancel}
			actions={
				<>
					<button type="button" className="ghost" onClick={onCancel}>
						{t("Dialog.Cancel")}
					</button>
					<button
						type="button"
						className="primary"
						disabled={stop !== null}
						onClick={onStart}
					>
						{t("Transfer.Start")}
					</button>
				</>
			}
		>
			<ul className="convert-groups">
				{[...groups.entries()].map(([key, { game, size, rows }]) => (
					<li key={key}>
						<div className="convert-game">
							{game && library && (
								<GameIcon icon={library.icons[game.applicationId]} size={32} />
							)}
							<strong className="ellipsis">
								{(game && pickTitle(game.titles, NACP_ORDER[locale])?.name) ??
									key.split(/[\\/]/).pop()}
							</strong>
							<span className="muted group-size">
								{formatBytes(size, locale)}
							</span>
						</div>
						{[...rows].sort(byRole).map(({ file, role }) => (
							<div
								key={file.source}
								className="convert-file"
								title={file.relative}
							>
								<span className="muted">{t(`Convert.Role.${role}`)}</span>
								{file.mode === "toBlock" && <SolidTag />}
								{file.action === "convert" ? (
									<FormatChange
										from={extension(file.source)}
										to={extension(file.target)}
									/>
								) : (
									<span className="format" data-format={extension(file.source)}>
										{extension(file.source).toUpperCase()}
									</span>
								)}
							</div>
						))}
					</li>
				))}
			</ul>

			{skipped.length > 0 && (
				<p className="muted">
					{t("Transfer.WillSkip", { COUNT: skipped.length })}
				</p>
			)}
			{blocked.length > 0 && (
				<ul className="file-list errors">
					{blocked.map((file) => (
						<li key={file.relative}>
							<strong>{file.relative.split("/").pop()}</strong>
							<span>{t(`Transfer.Problem.${file.problem}`)}</span>
						</li>
					))}
				</ul>
			)}
		</Dialog>
	);
}

interface ConvertDialogProps {
	mode: ConvertMode;
	items: ConvertItem[];
	output: string;
	library: ScanResult | null;
	level: CompressLevel;
	onLevel: (level: CompressLevel) => void;
	onCancel: () => void;
	onStart: () => void;
}

/** How hard to compress: what it costs in time and space, and that the console does not care. */
function LevelOption({
	level,
	onLevel,
}: {
	level: CompressLevel;
	onLevel: (level: CompressLevel) => void;
}) {
	const { t } = useI18n();
	return (
		<div className="switch-option">
			<span>
				<strong>{t("Level.Title")}</strong>
				<span className="muted">{t(`Level.${level}Text`)}</span>
			</span>
			<fieldset className="segmented" aria-label={t("Level.Title")}>
				{(["fast", "max"] as const).map((value) => (
					<button
						key={value}
						type="button"
						data-active={level === value}
						onClick={() => onLevel(value)}
					>
						{t(`Level.${value}`)}
					</button>
				))}
			</fieldset>
		</div>
	);
}

function ConvertDialog({
	mode,
	items,
	output,
	library,
	level,
	onLevel,
	onCancel,
	onStart,
}: ConvertDialogProps) {
	const { t, locale } = useI18n();
	const doing = items.filter((item) => !item.skip);
	const skipped = items.filter((item) => item.skip);
	const extension = (path: string) =>
		path.split(".").pop()?.toLowerCase() ?? "";
	const isSolid = (path: string) =>
		library?.library.files.find((file) => file.fullPath === path)?.nczMode ===
		"solid";
	const solidDoing = doing.filter((item) => isSolid(item.source)).length;
	// A solid file left out of "compress" is not just "already compressed": the console needs it in block mode.
	const skipReason = (item: ConvertItem) =>
		item.skip === "alreadyCompressed" && isSolid(item.source)
			? "solidUseToBlock"
			: item.skip;
	const folder = output.split(/[\\/]/).filter(Boolean).pop() ?? output;

	// The files grouped by game, each with its role, as the library knows them.
	const groups = new Map<
		string,
		{ game: Game | null; rows: { item: ConvertItem; role: Role }[] }
	>();
	for (const item of doing) {
		const index =
			library?.library.files.findIndex(
				(file) => file.fullPath === item.source,
			) ?? -1;
		const game =
			library?.library.games.find((g) => g.files.includes(index)) ?? null;
		const key = game?.applicationId ?? item.source;
		const group = groups.get(key) ?? { game, rows: [] };
		group.rows.push({ item, role: game ? roleOf(game, index) : "base" });
		groups.set(key, group);
	}

	return (
		<Dialog
			title={t("Convert.Title", {
				MODE: t(`Convert.${mode}`),
				COUNT: doing.length,
			})}
			onClose={onCancel}
			actions={
				<>
					<button type="button" className="ghost" onClick={onCancel}>
						{t("Dialog.Cancel")}
					</button>
					<button
						type="button"
						className="primary"
						disabled={doing.length === 0}
						onClick={onStart}
					>
						{t("Convert.Start")}
					</button>
				</>
			}
		>
			<div className="output-card">
				<svg viewBox="0 0 24 24" width="20" height="20" aria-hidden="true">
					<path
						d="M3 6.5A1.5 1.5 0 0 1 4.5 5h5l2 2h8A1.5 1.5 0 0 1 21 8.5v9a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z"
						fill="currentColor"
					/>
				</svg>
				<span className="output-text">
					<span>{t("Convert.IntoFolder", { FOLDER: folder })}</span>
					<span className="muted ellipsis" title={output}>
						{output}
					</span>
				</span>
			</div>
			<p className="muted">{t("Convert.Originals")}</p>
			{mode !== "decompress" && doing.length > 0 && (
				<LevelOption level={level} onLevel={onLevel} />
			)}
			<SolidNotice
				count={solidDoing}
				text={mode === "toBlock" ? "Solid.ToBlock" : "Solid.Decompress"}
			/>
			<SolidNotice
				count={
					skipped.filter((item) => skipReason(item) === "solidUseToBlock")
						.length
				}
				text="Solid.UseToBlock"
			/>
			<ul className="convert-groups">
				{[...groups.entries()].map(([key, { game, rows }]) => (
					<li key={key}>
						<div className="convert-game">
							{game && library && (
								<GameIcon icon={library.icons[game.applicationId]} size={32} />
							)}
							<strong className="ellipsis">
								{(game && pickTitle(game.titles, NACP_ORDER[locale])?.name) ??
									rows[0]?.item.name}
							</strong>
						</div>
						{[...rows].sort(byRole).map(({ item, role }) => (
							<div key={item.source} className="convert-file" title={item.name}>
								<span className="muted">{t(`Convert.Role.${role}`)}</span>
								{isSolid(item.source) && (
									<SolidTag toBlock={mode === "toBlock"} />
								)}
								<FormatChange
									from={extension(item.source)}
									to={extension(item.target)}
								/>
							</div>
						))}
					</li>
				))}
			</ul>
			{skipped.length > 0 && (
				<details className="convert-skipped">
					<summary className="muted">
						{t("Convert.Skipped", { COUNT: skipped.length })}
					</summary>
					<ul className="file-list">
						{skipped.map((item) => (
							<li key={item.source}>
								<span className="ellipsis">{item.name}</span>
								<span className="muted">
									{t(`Convert.Skip.${skipReason(item)}`)}
								</span>
							</li>
						))}
					</ul>
				</details>
			)}
		</Dialog>
	);
}

interface DoneDialogProps {
	done: JobDone;
	library: ScanResult | null;
	drives: Drive[];
	onClose: () => void;
}

/** The end of a queue: where it went, the space saved when something was converted, every file by game, the errors. */
interface RemoveDialogProps {
	drive: Drive;
	result: ScanResult | null;
	/** Paths under usbloadernx/games. */
	files: string[];
	size: number;
	ids: string[];
	onCancel: () => void;
	onConfirm: () => void;
}

/** What leaves the drive, game by game as the transfer shows it, and the space it frees. */
function RemoveDialog({
	drive,
	result,
	files,
	size,
	ids,
	onCancel,
	onConfirm,
}: RemoveDialogProps) {
	const { t, locale } = useI18n();
	const chosen = new Set(files);
	const groups = (result?.library.games ?? [])
		.filter((game) => ids.includes(game.applicationId))
		.map((game) => ({
			game,
			rows: game.files
				.map((index) => ({
					index,
					role: roleOf(game, index),
					file: result?.library.files[index],
				}))
				.filter(
					(row): row is { index: number; role: Role; file: FileReport } =>
						row.file !== undefined && chosen.has(row.file.path),
				)
				.sort(byRole),
		}));

	return (
		<Dialog
			title={t("Remove.Title", { DRIVE: drive.name })}
			subtitle={t("Transfer.Summary", {
				GAMES: ids.length,
				FILES: files.length,
				SIZE: formatBytes(size, locale),
			})}
			fixed={
				<>
					<div className="drive-card">
						<span className="tab-drive">{drive.name}</span>
						<span className="drive-card-text">
							<span className="drive-card-title">
								<strong>{drive.label || t("Drives.NoLabel")}</strong>
								<span className="tag">{drive.fileSystem.toUpperCase()}</span>
								{drive.partitionStyle && (
									<span className="tag">{drive.partitionStyle}</span>
								)}
							</span>
							<span className="muted">
								{t("Remove.FreeAfter", {
									NOW: formatBytes(drive.available, locale),
									AFTER: formatBytes(drive.available + size, locale),
								})}
							</span>
						</span>
					</div>
					<p className="notice-line" data-kind="warn">
						<span className="notice-icon" aria-hidden="true">
							⚠
						</span>
						{t("Remove.Text")}
					</p>
				</>
			}
			onClose={onCancel}
			actions={
				<>
					<button type="button" className="ghost" onClick={onCancel}>
						{t("Dialog.Cancel")}
					</button>
					<button type="button" className="danger" onClick={onConfirm}>
						{t("Remove.Confirm", { SIZE: formatBytes(size, locale) })}
					</button>
				</>
			}
		>
			<ul className="convert-groups">
				{groups.map(({ game, rows }) => (
					<li key={game.applicationId}>
						<div className="convert-game">
							{result && (
								<GameIcon icon={result.icons[game.applicationId]} size={32} />
							)}
							<strong className="ellipsis">
								{pickTitle(game.titles, NACP_ORDER[locale])?.name ??
									t("Game.Unknown")}
							</strong>
							<span className="muted group-size">
								{formatBytes(
									rows.reduce((sum, row) => sum + row.file.size, 0),
									locale,
								)}
							</span>
						</div>
						{rows.map(({ role, file }) => (
							<div key={file.path} className="convert-file" title={file.path}>
								<span className="muted">{t(`Convert.Role.${role}`)}</span>
								<span className="format" data-format={extensionOf(file.path)}>
									{extensionOf(file.path).toUpperCase()}
								</span>
								<span className="sizes muted">
									{formatBytes(file.size, locale)}
								</span>
							</div>
						))}
					</li>
				))}
			</ul>
		</Dialog>
	);
}

function DoneDialog({ done, library, drives, onClose }: DoneDialogProps) {
	const { t, locale } = useI18n();
	const files = done.convertedFiles;
	const changed = files.filter((file) => file.kind !== "copy");
	const before = changed.reduce((sum, file) => sum + file.before, 0);
	const after = changed.reduce((sum, file) => sum + file.after, 0);
	// The bars side by side: the bigger of the two is the full width.
	const barWidth = (size: number) =>
		`${Math.max(before, after) > 0 ? (size / Math.max(before, after)) * 100 : 0}%`;
	const grewToBlock = changed.some(
		(file) => file.mode === "toBlock" && file.after > file.before,
	);
	const saved = (from: number, to: number) =>
		from > 0 ? (from - to) / from : 0;
	const drive =
		drives.find((d) => files.some((file) => file.target.startsWith(d.path))) ??
		null;

	const groups = new Map<
		string,
		{
			game: Game | null;
			rows: { file: (typeof files)[number]; role: Role }[];
		}
	>();
	for (const file of files) {
		const { game, role } = gameOfFile(library, file.source);
		const key = game?.applicationId ?? file.source;
		const group = groups.get(key) ?? { game, rows: [] };
		group.rows.push({ file, role });
		groups.set(key, group);
	}

	if (done.cancelled) {
		return <CancelledDialog done={done} library={library} onClose={onClose} />;
	}

	let title = "Jobs.Finished";
	if (done.cancelled) {
		title = "Jobs.Cancelled";
	} else if (done.toDrive && drive) {
		title = "Jobs.Transferred";
	} else if (changed.length > 0) {
		title = "Jobs.Converted";
	}

	return (
		<Dialog
			title={t(title, { DRIVE: drive?.name ?? "" })}
			subtitle={`${t("Jobs.Summary", { DONE: done.done, GAMES: groups.size })}${done.failed.length > 0 ? ` · ${t("Jobs.Failed", { COUNT: done.failed.length })}` : ""} · ${t("Jobs.Took", { TIME: clock(done.elapsed) })}`}
			onClose={onClose}
			actions={
				<button type="button" className="primary" onClick={onClose}>
					{t("Dialog.Ok")}
				</button>
			}
		>
			{drive && done.toDrive && (
				<div className="drive-card">
					<span className="tab-drive">{drive.name}</span>
					<span className="drive-card-text">
						<span className="drive-card-title">
							<strong>{drive.label || t("Drives.NoLabel")}</strong>
							<span className="tag">{drive.fileSystem.toUpperCase()}</span>
						</span>
						<span className="muted">
							{t("Space.FreeNowOnDrive", {
								FREE: formatBytes(drive.available, locale),
							})}
						</span>
					</span>
				</div>
			)}
			{done.toDrive &&
				(done.artError ? (
					<p className="error">
						{t("Jobs.ArtFailed", { ERROR: done.artError })}
					</p>
				) : (
					done.artWritten > 0 && (
						<p className="muted">
							{t("Jobs.ArtWritten", { COUNT: done.artWritten })}
						</p>
					)
				))}

			<StepTimes steps={done.steps} />

			{changed.length > 0 && (
				<div className="savings-hero" data-grew={after > before}>
					<strong>
						{before >= after
							? formatBytes(before - after, locale)
							: `+${formatBytes(after - before, locale)}`}
					</strong>
					<span>
						{t(before >= after ? "Jobs.SavedTotal" : "Jobs.GrewTotal", {
							PERCENT: Math.abs(Math.round(saved(before, after) * 100)),
						})}
					</span>
					<span className="savings-bars" aria-hidden="true">
						<span className="savings-bar">
							<span style={{ width: barWidth(before) }} />
						</span>
						<span className="savings-bar after">
							<span style={{ width: barWidth(after) }} />
						</span>
					</span>
					<span className="muted">
						{formatBytes(before, locale)} → {formatBytes(after, locale)}
					</span>
					{after > before && grewToBlock && (
						<span className="savings-why">{t("Jobs.GrewWhy")}</span>
					)}
				</div>
			)}

			{files.length > 0 && (
				<ul className="convert-groups">
					{[...groups.entries()].map(([key, { game, rows }]) => (
						<li key={key}>
							<div className="convert-game">
								{game && library && (
									<GameIcon
										icon={library.icons[game.applicationId]}
										size={32}
									/>
								)}
								<strong className="ellipsis">
									{(game && pickTitle(game.titles, NACP_ORDER[locale])?.name) ??
										key.split(/[\\/]/).pop()}
								</strong>
							</div>
							{[...rows].sort(byRole).map(({ file, role }) => {
								const ratio = saved(file.before, file.after);
								const grew = ratio <= -0.01;
								const converted = file.kind !== "copy";
								return (
									<div
										key={file.source}
										className="convert-file done"
										title={file.target}
									>
										<span className="muted">{t(`Convert.Role.${role}`)}</span>
										{file.mode === "toBlock" && <SolidTag fixed={true} />}
										<FormatChange
											from={extensionOf(file.source)}
											to={extensionOf(file.target)}
										/>
										<span className="sizes muted">
											{converted
												? `${formatBytes(file.before, locale)} → ${formatBytes(file.after, locale)}`
												: formatBytes(file.after, locale)}
										</span>
										{converted ? (
											<span
												className="saving"
												data-gain={ratio >= 0.01}
												data-grew={grew}
											>
												{ratio >= 0.01
													? t("Jobs.Less", { PERCENT: Math.round(ratio * 100) })
													: grew
														? t("Jobs.More", {
																PERCENT: Math.round(-ratio * 100),
															})
														: t("Jobs.NoGain")}
											</span>
										) : (
											<span className="saving">{t("Jobs.Copied")}</span>
										)}
									</div>
								);
							})}
						</li>
					))}
				</ul>
			)}

			{done.failed.length > 0 && (
				<ul className="file-list errors">
					{done.failed.map(([file, error]) => (
						<li key={file}>
							<strong>{file}</strong>
							<span>{error}</span>
						</li>
					))}
				</ul>
			)}
		</Dialog>
	);
}

/**
 * The tag of a file in solid mode, which the console does not open: as it is, about to be fixed, or `fixed` (done: the
 * same extension, so the tag is what tells the file changed).
 */
function SolidTag({
	toBlock = true,
	fixed = false,
}: {
	toBlock?: boolean;
	fixed?: boolean;
}) {
	const { t } = useI18n();
	return (
		<span className="solid-tag" data-fixed={fixed}>
			{t(fixed ? "Solid.TagFixed" : toBlock ? "Solid.TagToBlock" : "Solid.Tag")}
		</span>
	);
}

/** A warning box about the files in solid mode, said before anything is written. */
function SolidNotice({ count, text }: { count: number; text: string }) {
	const { t } = useI18n();
	if (count === 0) {
		return null;
	}
	return (
		<div className="notice-box">
			<svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">
				<path
					d="M12 3 2 20h20L12 3zm0 6v5m0 3v.5"
					fill="none"
					stroke="currentColor"
					strokeWidth="2"
					strokeLinecap="round"
					strokeLinejoin="round"
				/>
			</svg>
			<span className="notice-body">
				<strong>{t("Solid.Title", { COUNT: count })}</strong>
				<span className="notice-text">{t(text)}</span>
			</span>
		</div>
	);
}

/** Where the time went: each kind of step that took a second or more, in the order the queue goes through them. */
function StepTimes({ steps }: { steps: JobDone["steps"] }) {
	const { t } = useI18n();
	const shown = (["art", "convert", "verify", "drive"] as const).filter(
		(step) => steps[step] >= 1,
	);
	if (shown.length === 0) {
		return null;
	}
	return (
		<ul className="step-times">
			{shown.map((step) => (
				<li key={step} className="step-time">
					<span className="muted">{t(`Jobs.Steps.${step}`)}</span>
					<strong className="step-time-value">{clock(steps[step])}</strong>
				</li>
			))}
		</ul>
	);
}

/** A queue stopped halfway: what was being done (its partial file is gone), what was done before, what never started. */
function CancelledDialog({
	done,
	library,
	onClose,
}: {
	done: JobDone;
	library: ScanResult | null;
	onClose: () => void;
}) {
	const { t, locale } = useI18n();
	const at = done.cancelledAt ? gameOfFile(library, done.cancelledAt) : null;
	const name =
		(at?.game && pickTitle(at.game.titles, NACP_ORDER[locale])?.name) ??
		done.cancelledAt?.split(/[\\/]/).pop();
	return (
		<Dialog
			title={t(done.toDrive ? "Cancel.TransferTitle" : "Cancel.ConvertTitle")}
			subtitle={t("Jobs.StoppedAfter", { TIME: clock(done.elapsed) })}
			onClose={onClose}
			actions={
				<button type="button" className="primary" onClick={onClose}>
					{t("Dialog.Ok")}
				</button>
			}
		>
			{done.cancelledAt && (
				<div className="cancel-card">
					{at?.game && library && (
						<GameIcon icon={library.icons[at.game.applicationId]} size={40} />
					)}
					<span className="notice-body">
						<strong className="ellipsis">{name}</strong>
						<span className="muted">
							{at ? t(`Convert.Role.${at.role}`) : ""} ·{" "}
							{extensionOf(done.cancelledAt).toUpperCase()}
						</span>
						<span className="notice-text">{t("Cancel.Partial")}</span>
					</span>
				</div>
			)}
			<ul className="cancel-facts">
				<li className="cancel-fact" data-kind="done">
					<strong>{done.done}</strong>
					<span>{t("Cancel.Done", { COUNT: done.done })}</span>
				</li>
				<li className="cancel-fact" data-kind="skipped">
					<strong>{done.notStarted}</strong>
					<span>{t("Cancel.NotStarted", { COUNT: done.notStarted })}</span>
				</li>
			</ul>
			{done.done > 0 && <p className="muted">{t("Cancel.Kept")}</p>}
		</Dialog>
	);
}
