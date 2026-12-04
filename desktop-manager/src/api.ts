import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface Drive {
	name: string;
	label: string;
	path: string;
	fileSystem: string;
	partitionStyle: "MBR" | "GPT" | null;
	total: number;
	available: number;
}

export interface KeysStatus {
	path: string | null;
	loaded: boolean;
	error: string | null;
}

export type Format = "nsp" | "nsz" | "xci" | "xcz";

export interface FileReport {
	path: string;
	fullPath: string;
	size: number;
	format: Format;
	nczMode: "block" | "solid" | null;
	errors: string[];
}

export interface Title {
	language: string;
	name: string;
	publisher: string;
}

export interface Release {
	titleId: string;
	version: number;
	displayVersion: string;
	file: number;
}

export type Warning =
	| { kind: "solidNcz"; file: number }
	| { kind: "fileErrors"; file: number }
	| { kind: "missingGame" }
	| { kind: "duplicate"; file: number };

export interface Game {
	applicationId: string;
	titles: Title[];
	base: Release | null;
	update: Release | null;
	dlc: Release[];
	files: number[];
	size: number;
	warnings: Warning[];
	contents: Content[];
}

export interface Content {
	titleId: string;
	kind: "application" | "patch" | "addOn" | "other";
	version: number;
	files: number[];
}

export interface Library {
	root: string;
	files: FileReport[];
	games: Game[];
}

export type ArtKind = "cover" | "box" | "spread" | "cart";
export type ArtFiles = Partial<Record<ArtKind, string>>;

export interface GameTdbEntry {
	id: string;
	regions: string[];
	developer: string;
	publisher: string;
	year: string;
	genres: string[];
	players: string;
	tv: boolean;
	handheld: boolean;
	tabletop: boolean;
	ratings: [string, string][];
}

export interface ScanResult {
	library: Library;
	icons: Record<string, string>;
	gametdb: Record<string, GameTdbEntry>;
	art: Record<string, ArtFiles>;
	isDriveRoot: boolean;
}

export interface ArtGame {
	applicationId: string;
	names: string[];
}

export interface ArtReady {
	applicationId: string;
	kind: ArtKind;
	path: string;
}

export interface ScanProgress {
	done: number;
	total: number;
	current: string;
}

export interface SourceFile {
	fullPath: string;
	relative: string;
	size: number;
	format: Format;
	nczMode: "block" | "solid" | null;
}

export interface PlannedFile {
	source: string;
	target: string;
	relative: string;
	size: number;
	/** The most it can take on the drive (a solid NSZ/XCZ in block mode can grow up to its NCAs' size). */
	sizeAtMost: number;
	action: "copy" | "convert" | "skip";
	mode: ConvertMode | null;
	problem: "fat32Size" | null;
}

export interface TransferPlan {
	files: PlannedFile[];
	total: number;
	totalAtMost: number;
	free: number;
	fileSystem: string;
	tempDir: string;
	tempFree: number;
	tempNeeded: number;
	problem: "fileSystem" | "space" | "tempSpace" | null;
}

export type ConvertMode = "toBlock" | "decompress" | "compress";
export type JobKind = "copy" | "toBlock" | "convert";
/** zstd effort: "fast" (level 6) or "max" (level 18, as nsz). The console reads both at the same speed. */
export type CompressLevel = "fast" | "max";

export interface Job {
	kind: JobKind;
	source: string;
	target: string;
	name: string;
	size: number;
	mode: ConvertMode | null;
	level: CompressLevel;
}

export interface ConvertItem {
	source: string;
	target: string;
	name: string;
	size: number;
	skip: "notSolid" | "notCompressed" | "alreadyCompressed" | "noKeys" | null;
}

export interface JobProgress {
	index: number;
	count: number;
	kind: JobKind;
	name: string;
	source: string;
	target: string;
	mode: ConvertMode | null;
	stage: "write" | "flush" | "verify" | "copy" | "art";
	bytes: number;
	size: number;
	done: number;
	total: number;
	speed: number;
}

export interface JobDone {
	done: number;
	/** Every file done (copies too), with its size before and after. */
	convertedFiles: {
		source: string;
		target: string;
		before: number;
		after: number;
		kind: JobKind;
		mode: ConvertMode | null;
	}[];
	failed: [string, string][];
	cancelled: boolean;
	cancelledAt: string | null;
	notStarted: number;
	toDrive: boolean;
	converted: boolean;
	/** Art images on the drive for the games sent, or why they could not be written. */
	artWritten: number;
	artError: string | null;
	/** How long the whole queue took, in seconds, and each kind of step. */
	elapsed: number;
	steps: { art: number; convert: number; verify: number; drive: number };
}

export const api = {
	listDrives: () => invoke<Drive[]>("list_drives"),
	keysStatus: () => invoke<KeysStatus>("keys_status"),
	setKeysPath: (path: string) => invoke<KeysStatus>("set_keys_path", { path }),
	getLanguage: () => invoke<string | null>("get_language"),
	setLanguage: (language: string) => invoke<void>("set_language", { language }),
	scan: (path: string, languages: string[]) =>
		invoke<ScanResult>("scan", { path, languages }),
	onScanProgress: (
		handler: (progress: ScanProgress) => void,
	): Promise<UnlistenFn> =>
		listen<ScanProgress>("scan:progress", (event) => handler(event.payload)),
	/** Downloads the art the games lack, writes it all to the drive, and says how many images were new. */
	writeArtToDrive: (
		path: string,
		games: { applicationId: string; names: string[] }[],
	) =>
		invoke<{
			art: Record<string, ArtFiles>;
			written: number;
			already: number;
		}>("write_art_to_drive", { path, games }),
	onArtReady: (handler: (ready: ArtReady) => void): Promise<UnlistenFn> =>
		listen<ArtReady>("art:ready", (event) => handler(event.payload)),
	onArtProgress: (
		handler: (progress: { done: number; total: number }) => void,
	): Promise<UnlistenFn> =>
		listen<{ done: number; total: number }>("art:progress", (event) =>
			handler(event.payload),
		),
	scanSources: (languages: string[]) =>
		invoke<ScanResult>("scan_sources", { languages }),
	onSourcesProgress: (
		handler: (progress: ScanProgress) => void,
	): Promise<UnlistenFn> =>
		listen<ScanProgress>("sources:progress", (event) => handler(event.payload)),
	getSources: () => invoke<string[]>("get_sources"),
	setSources: (add: string[], remove: string[]) =>
		invoke<string[]>("set_sources", { add, remove }),
	planTransfer: (path: string, files: SourceFile[], compress: boolean) =>
		invoke<TransferPlan>("plan_transfer", { path, files, compress }),
	planConvert: (files: SourceFile[], mode: ConvertMode) =>
		invoke<ConvertItem[]>("plan_convert", { files, mode }),
	/** `art`: for a transfer, the games whose art goes to the drive before them. */
	startJobs: (
		jobs: Job[],
		art?: {
			drive: string;
			games: { applicationId: string; names: string[] }[];
		},
	) => invoke<void>("start_jobs", { jobs, art: art ?? null }),
	cancelJobs: () => invoke<void>("cancel_jobs"),
	getOutputDir: () => invoke<string | null>("get_output_dir"),
	setOutputDir: (path: string) => invoke<string[]>("set_output_dir", { path }),
	onJobProgress: (
		handler: (progress: JobProgress) => void,
	): Promise<UnlistenFn> =>
		listen<JobProgress>("job:progress", (event) => handler(event.payload)),
	onJobFile: (
		handler: (file: { source: string; ok: boolean }) => void,
	): Promise<UnlistenFn> =>
		listen<{ source: string; ok: boolean }>("job:file", (event) =>
			handler(event.payload),
		),
	onJobDone: (handler: (done: JobDone) => void): Promise<UnlistenFn> =>
		listen<JobDone>("job:done", (event) => handler(event.payload)),
	removeGames: (path: string, files: string[], gone: string[]) =>
		invoke<string[]>("remove_games", { path, files, gone }),
	iconUrl: (path: string) => convertFileSrc(path),
};
