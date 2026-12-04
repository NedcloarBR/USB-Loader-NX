import type { ConvertMode } from "../api";
import { usePopover } from "../hooks/use-popover";
import { useI18n } from "../i18n/i18n";

const MODES: ConvertMode[] = ["toBlock", "decompress", "compress"];

interface ConvertMenuProps {
	/** How many checked files each conversion applies to. */
	counts: Record<ConvertMode, number>;
	disabled: boolean;
	onConvert: (mode: ConvertMode) => void;
}

/** Conversions on the PC, into the output folder: solid → block, decompress to NSP/XCI, compress to NSZ/XCZ. */
export function ConvertMenu({ counts, disabled, onConvert }: ConvertMenuProps) {
	const { t } = useI18n();
	const { open, setOpen, ref } = usePopover();
	return (
		<div className="menu" ref={ref}>
			<button
				type="button"
				className="ghost"
				disabled={disabled}
				aria-expanded={open}
				onClick={() => setOpen(!open)}
			>
				{t("Convert.Menu")}
				<span className="chevron" aria-hidden="true" />
			</button>
			{open && (
				<div className="menu-panel wide">
					{MODES.map((mode) => (
						<button
							key={mode}
							type="button"
							className="menu-item convert-option"
							disabled={counts[mode] === 0}
							onClick={() => {
								setOpen(false);
								onConvert(mode);
							}}
						>
							<strong>{t(`Convert.${mode}`)}</strong>
							<span className="muted">
								{t(`Convert.${mode}Text`, { COUNT: counts[mode] })}
							</span>
						</button>
					))}
				</div>
			)}
		</div>
	);
}
