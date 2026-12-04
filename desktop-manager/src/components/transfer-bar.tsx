import { useEffect, useRef, useState } from "react";
import type { Drive, JobProgress, ScanResult } from "../api";
import { clock, formatBytes, pickTitle } from "../format";
import { NACP_ORDER, useI18n } from "../i18n/i18n";
import { extensionOf, FormatChange, gameOfFile } from "./game-bits";
import { GameIcon } from "./game-row";

function duration(seconds: number, locale: string): string {
	if (!Number.isFinite(seconds) || seconds < 0) {
		return "—";
	}
	const minutes = Math.round(seconds / 60);
	return minutes < 1
		? `${Math.max(1, Math.round(seconds))} s`
		: new Intl.NumberFormat(locale, { style: "unit", unit: "minute" }).format(
				minutes,
			);
}

/** Seconds with no progress after which the bar says it is waiting, instead of a speed and time that no longer hold. */
const STALL_SECONDS = 6;

/** Whether `done` has not moved for a while: a USB drive can stop taking data for minutes while it writes its cache. */
function useStalled(done: number): boolean {
	const changed = useRef({ done, at: Date.now() });
	const [, tick] = useState(0);
	if (changed.current.done !== done) {
		changed.current = { done, at: Date.now() };
	}
	useEffect(() => {
		const timer = setInterval(() => tick((n) => n + 1), 1000);
		return () => clearInterval(timer);
	}, []);
	return Date.now() - changed.current.at > STALL_SECONDS * 1000;
}

/**
 * A job in steps, each with its own bar: a copy is one (write), a conversion on the PC two (write, check), one for a
 * drive three (convert, check, copy). The job's progress counts each step as the file's size, in that order; the system
 * finishing a write ("flush") belongs to the step it ends.
 */
function stepOf(progress: JobProgress): {
	step: number;
	steps: number;
	fraction: number;
	left: number;
} {
	const steps =
		progress.kind === "copy" ? 1 : progress.kind === "convert" ? 2 : 3;
	const unit = progress.size / steps;
	const step =
		progress.stage === "copy"
			? 2
			: progress.stage === "verify"
				? 1
				: progress.stage === "flush"
					? Math.min(
							steps - 1,
							Math.max(0, Math.ceil(progress.bytes / unit) - 1),
						)
					: 0;
	const start = step * unit;
	const fraction =
		unit > 0 ? Math.min(1, Math.max(0, (progress.bytes - start) / unit)) : 0;
	const left =
		progress.speed > 0
			? (start + unit - progress.bytes) / progress.speed
			: Number.NaN;
	return { step, steps, fraction, left };
}

interface JobBarProps {
	progress: JobProgress;
	library: ScanResult | null;
	drives: Drive[];
	onCancel: () => void;
}

/** The job queue: the game and file being done (and where to), its own progress, the whole queue's, speed and time left. */
export function JobBar({ progress, library, drives, onCancel }: JobBarProps) {
	const { t, locale } = useI18n();
	// Cancel answers at once; the job stops at its next check (a second at most, or after the drive takes the data).
	const [cancelling, setCancelling] = useState(false);
	const stalled = useStalled(progress.done);
	// The bar exists while the queue runs, so it times it from when it shows.
	const [started] = useState(Date.now);
	const { game, role } = gameOfFile(library, progress.source);
	const name =
		(game && pickTitle(game.titles, NACP_ORDER[locale])?.name) ??
		progress.source.split(/[\\/]/).pop();
	const drive = drives.find((d) => progress.target.startsWith(d.path));
	const { step, steps, fraction, left } = stepOf(progress);
	const queue = progress.total > 0 ? progress.done / progress.total : 0;
	// While the system puts the file on the drive nothing moves, so the bar runs and the time left says why.
	const flushing = progress.stage === "flush";
	// The covers go first and have no file of their own: the bar runs until the first game starts.
	const art = progress.stage === "art";
	const action =
		progress.stage === "art"
			? "Art"
			: progress.stage === "flush"
				? "Flush"
				: progress.stage === "copy"
					? "CopyToDrive"
					: progress.stage === "verify"
						? "Verify"
						: progress.kind === "copy"
							? "Copy"
							: progress.mode === "compress"
								? "Compress"
								: progress.mode === "decompress"
									? "Decompress"
									: "ToBlock";

	return (
		<div className="job-bar">
			{game && library ? (
				<GameIcon icon={library.icons[game.applicationId]} size={40} />
			) : (
				<span className="icon placeholder" />
			)}
			<div className="job-what">
				<span className="job-title">
					<strong className="ellipsis">{art ? t("Jobs.ArtName") : name}</strong>
					{!art && (
						<>
							<span className="muted">{t(`Convert.Role.${role}`)}</span>
							<FormatChange
								from={extensionOf(progress.source)}
								to={extensionOf(progress.target)}
							/>
						</>
					)}
					{drive && <span className="tab-drive">{drive.name}</span>}
				</span>
				<span className="job-file">
					<span className="muted">
						{steps > 1 && !art
							? t("Jobs.Step", {
									STEP: step + 1,
									STEPS: steps,
									ACTION: t(`Jobs.Action.${action}`),
								})
							: t(`Jobs.Action.${action}`)}
					</span>
					<span
						className="meter"
						data-busy={flushing || art}
						aria-hidden="true"
					>
						<span
							style={{
								width:
									flushing || art ? "100%" : `${Math.round(fraction * 100)}%`,
							}}
						/>
					</span>
					{!art && <span className="muted">{Math.round(fraction * 100)}%</span>}
				</span>
			</div>
			<div className="job-queue">
				<span className="job-queue-head">
					<span>
						{t("Jobs.Queue", {
							INDEX: progress.index + 1,
							COUNT: progress.count,
							PERCENT: Math.round(queue * 100),
						})}
					</span>
					<span className="job-clock" title={t("Jobs.Elapsed")}>
						{clock((Date.now() - started) / 1000)}
					</span>
				</span>
				<span className="meter thin" aria-hidden="true">
					<span style={{ width: `${Math.round(queue * 100)}%` }} />
				</span>
				<span className="muted">
					{flushing
						? t("Jobs.Finishing")
						: art
							? t("Jobs.Measuring")
							: stalled
								? t("Jobs.Waiting")
								: progress.speed > 0
									? `${formatBytes(progress.speed, locale)}/s · ${t(steps > 1 ? "Jobs.StepLeft" : "Transfer.Left", { TIME: duration(left, locale) })}`
									: t("Jobs.Measuring")}
				</span>
			</div>
			<button
				type="button"
				className="ghost"
				disabled={cancelling}
				onClick={() => {
					setCancelling(true);
					onCancel();
				}}
			>
				{t(cancelling ? "Jobs.Cancelling" : "Transfer.Cancel")}
			</button>
		</div>
	);
}
