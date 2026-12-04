import type { Drive } from "../api";
import { formatBytes } from "../format";
import { usePopover } from "../hooks/use-popover";
import { useI18n } from "../i18n/i18n";

interface TransferMenuProps {
	drives: Drive[];
	/** Bytes of the checked games, to say whether they fit on each drive. */
	size: number;
	disabled: boolean;
	onTransfer: (drive: Drive) => void;
}

/** The checked games to one of the drives plugged in; each drive with its free space and whether they fit. */
export function TransferMenu({
	drives,
	size,
	disabled,
	onTransfer,
}: TransferMenuProps) {
	const { t, locale } = useI18n();
	const { open, setOpen, ref } = usePopover();
	return (
		<div className="menu" ref={ref}>
			<button
				type="button"
				className="primary"
				disabled={disabled}
				aria-expanded={open}
				onClick={() => setOpen(!open)}
			>
				{t("Transfer.Menu")}
				<span className="chevron" aria-hidden="true" />
			</button>
			{open && (
				<div className="menu-panel wide">
					{drives.length === 0 && <p className="muted">{t("Drives.None")}</p>}
					{drives.map((drive) => {
						const fits = drive.available >= size;
						return (
							<button
								key={drive.path}
								type="button"
								className="menu-item drive-option"
								onClick={() => {
									setOpen(false);
									onTransfer(drive);
								}}
							>
								<strong>{drive.name}</strong>
								<span>{drive.label || t("Drives.NoLabel")}</span>
								<span className={fits ? "muted" : "error"}>
									{t(fits ? "Transfer.Fits" : "Transfer.DoesNotFit", {
										FREE: formatBytes(drive.available, locale),
									})}
								</span>
							</button>
						);
					})}
				</div>
			)}
		</div>
	);
}
