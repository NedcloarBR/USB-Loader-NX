import type { KeysStatus } from "../api";
import type { ArtProgress, ScanState } from "../app";
import { useI18n } from "../i18n/i18n";

interface StatusbarProps {
	keys: KeysStatus | null;
	scan: ScanState;
	artProgress: ArtProgress | null;
	onChooseKeys: () => void;
}

export function Statusbar({
	keys,
	scan,
	artProgress,
	onChooseKeys,
}: StatusbarProps) {
	const { t } = useI18n();
	const problem =
		keys?.error === "noHeaderKey"
			? t("Keys.Invalid")
			: keys?.error && t("Keys.Error", { ERROR: keys.error });
	const progress = scan.kind === "scanning" ? scan.progress : null;
	let status = t("Status.Ready");
	if (scan.kind === "scanning") {
		status = `${t("Library.Scanning", { DONE: progress?.done ?? 0, TOTAL: progress?.total ?? 0 })} · ${progress?.current ?? ""}`;
	} else if (artProgress) {
		status = t("Art.Downloading", {
			DONE: artProgress.done,
			TOTAL: artProgress.total,
		});
	}
	return (
		<footer className="statusbar">
			<span
				className="keys"
				data-ok={keys?.loaded ?? false}
				title={keys?.path ?? undefined}
			>
				<span className="dot" />
				{t("Status.Keys")}:{" "}
				{keys?.loaded ? t("Status.KeysOk") : t("Status.KeysMissing")}
				{problem && <span className="error"> · {problem}</span>}
			</span>
			<button type="button" className="link" onClick={onChooseKeys}>
				{t("Status.Change")}
			</button>
			<span className="status-right ellipsis">{status}</span>
		</footer>
	);
}
