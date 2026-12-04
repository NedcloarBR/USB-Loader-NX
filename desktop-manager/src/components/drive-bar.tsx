import type { Drive } from "../api";
import { formatBytes } from "../format";
import { useI18n } from "../i18n/i18n";

function DriveSpace({ drive, compact }: { drive: Drive; compact: boolean }) {
	const { t, locale } = useI18n();
	const used = drive.total - drive.available;
	return (
		<span className="drive-space-item">
			<span className="drive-bar-name">
				<strong>{drive.name}</strong>
				{!compact && drive.label && <span>{drive.label}</span>}
				<span className="tag">{drive.fileSystem.toUpperCase()}</span>
				{!compact && drive.partitionStyle && (
					<span className="tag">{drive.partitionStyle}</span>
				)}
			</span>
			<span className="meter" aria-hidden="true">
				<span
					style={{
						width: `${drive.total > 0 ? (used / drive.total) * 100 : 0}%`,
					}}
				/>
			</span>
			<span className="drive-bar-numbers muted">
				{compact
					? t("Drives.Free", { FREE: formatBytes(drive.available, locale) })
					: `${t("Drives.Used", { USED: formatBytes(used, locale), TOTAL: formatBytes(drive.total, locale) })} · ${t("Drives.Free", { FREE: formatBytes(drive.available, locale) })}`}
			</span>
		</span>
	);
}

/** The drives' space at the bottom, as in Wii Backup Manager: the tab's drive, or every drive in the PC library. */
export function DriveBar({
	drives,
	current,
}: {
	drives: Drive[];
	current: Drive | null;
}) {
	const { t } = useI18n();
	const shown = current ? [current] : drives;
	return (
		<div className="drive-bar">
			{shown.length === 0 && <span className="muted">{t("Drives.None")}</span>}
			{shown.map((drive) => (
				<DriveSpace key={drive.path} drive={drive} compact={!current} />
			))}
		</div>
	);
}
