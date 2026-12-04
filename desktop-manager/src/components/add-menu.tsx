import { usePopover } from "../hooks/use-popover";
import { useI18n } from "../i18n/i18n";

interface AddMenuProps {
	sources: string[];
	onAddFiles: () => void;
	onAddFolder: () => void;
	onRemove: (source: string) => void;
}

/** Files tab: add files or folders from the computer, and the ones added so far. */
/** "Game.nsz" for "C:\\Games\\Game.nsz", "D:\\" for a drive's root: the part the player recognises. */
function nameOf(path: string): string {
	const parts = path.split(/[\\/]/).filter(Boolean);
	if (parts.length <= 1) {
		return path;
	}
	return parts[parts.length - 1] ?? path;
}

/** The folder it is in ("C:\\Games"), shown dimmed under the name; empty for a drive's root. */
function parentOf(path: string): string {
	const trimmed = path.replace(/[\\/]+$/, "");
	const cut = Math.max(trimmed.lastIndexOf("\\"), trimmed.lastIndexOf("/"));
	return cut > 0 ? trimmed.slice(0, cut) : "";
}

export function AddMenu({
	sources,
	onAddFiles,
	onAddFolder,
	onRemove,
}: AddMenuProps) {
	const { t } = useI18n();
	const { open, setOpen, ref } = usePopover();
	const run = (action: () => void) => () => {
		setOpen(false);
		action();
	};
	return (
		<div className="menu" ref={ref}>
			<button
				type="button"
				className="primary"
				aria-expanded={open}
				onClick={() => setOpen(!open)}
			>
				{t("Files.Add")}
				<span className="chevron" aria-hidden="true" />
			</button>
			{open && (
				<div className="menu-panel wide">
					<button type="button" className="menu-item" onClick={run(onAddFiles)}>
						{t("Files.AddFiles")}
					</button>
					<button
						type="button"
						className="menu-item"
						onClick={run(onAddFolder)}
					>
						{t("Files.AddFolder")}
					</button>
					{sources.length > 0 && <h4>{t("Files.Sources")}</h4>}
					{sources.map((source) => (
						<div key={source} className="source">
							<span className="source-text" title={source}>
								<span className="source-name ellipsis">{nameOf(source)}</span>
								{parentOf(source) && (
									<span className="source-path ellipsis">
										{parentOf(source)}
									</span>
								)}
							</span>
							<button
								type="button"
								className="close"
								aria-label={t("Files.RemoveSource")}
								onClick={() => onRemove(source)}
							>
								×
							</button>
						</div>
					))}
				</div>
			)}
		</div>
	);
}
