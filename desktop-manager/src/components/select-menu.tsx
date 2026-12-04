import { usePopover } from "../hooks/use-popover";
import { useI18n } from "../i18n/i18n";

export interface SelectOption {
	id: string;
	label: string;
}

/** Wii Backup Manager's "Select" menu: all, none, invert, with a warning, and what the tab adds (missing on a drive). */
export function SelectMenu({
	extra,
	onSelect,
}: {
	extra: SelectOption[];
	onSelect: (id: string) => void;
}) {
	const { t } = useI18n();
	const { open, setOpen, ref } = usePopover();
	const options: SelectOption[] = [
		{ id: "all", label: t("Select.All") },
		{ id: "none", label: t("Select.None") },
		{ id: "invert", label: t("Select.Invert") },
		{ id: "warnings", label: t("Select.Warnings") },
		...extra,
	];
	return (
		<div className="menu" ref={ref}>
			<button
				type="button"
				className="ghost"
				aria-expanded={open}
				onClick={() => setOpen(!open)}
			>
				{t("Select.Title")}
				<span className="chevron" aria-hidden="true" />
			</button>
			{open && (
				<div className="menu-panel">
					{options.map((option) => (
						<button
							key={option.id}
							type="button"
							className="menu-item"
							onClick={() => {
								setOpen(false);
								onSelect(option.id);
							}}
						>
							{option.label}
						</button>
					))}
				</div>
			)}
		</div>
	);
}
