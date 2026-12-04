import type { Format } from "../api";
import { COLUMNS, type ColumnId, genreName } from "../columns";
import {
	activeFilters,
	DEFAULT_FILTERS,
	type Filters,
	type Presence,
} from "../filters";
import { usePopover } from "../hooks/use-popover";
import { useI18n } from "../i18n/i18n";

function Menu({
	label,
	badge,
	className,
	children,
}: {
	label: string;
	badge?: number;
	className?: string;
	children: React.ReactNode;
}) {
	const { open, setOpen, ref } = usePopover();
	return (
		<div className="menu" ref={ref}>
			<button
				type="button"
				className="ghost"
				aria-expanded={open}
				onClick={() => setOpen(!open)}
			>
				{label}
				{badge ? <span className="badge">{badge}</span> : null}
			</button>
			{open && (
				<div className={`menu-panel ${className ?? ""}`}>{children}</div>
			)}
		</div>
	);
}

function Check({
	label,
	checked,
	onChange,
}: {
	label: string;
	checked: boolean;
	onChange: (on: boolean) => void;
}) {
	return (
		<label className="check">
			<input
				type="checkbox"
				checked={checked}
				onChange={(e) => onChange(e.target.checked)}
			/>
			<span>{label}</span>
		</label>
	);
}

function Choice<T extends string>(props: {
	value: T;
	options: [T, string][];
	onChange: (value: T) => void;
}) {
	return (
		<fieldset className="segmented small">
			{props.options.map(([value, label]) => (
				<button
					key={value}
					type="button"
					data-active={props.value === value}
					onClick={() => props.onChange(value)}
				>
					{label}
				</button>
			))}
		</fieldset>
	);
}

export function ColumnsMenu({
	columns,
	hasStatus,
	onChange,
}: {
	columns: Record<ColumnId, boolean>;
	hasStatus: boolean;
	onChange: (columns: Record<ColumnId, boolean>) => void;
}) {
	const { t } = useI18n();
	return (
		<Menu label={t("View.Columns")}>
			{COLUMNS.filter((column) => hasStatus || column.id !== "status").map(
				(column) => (
					<Check
						key={column.id}
						label={t(column.label)}
						checked={columns[column.id]}
						onChange={(on) => onChange({ ...columns, [column.id]: on })}
					/>
				),
			)}
		</Menu>
	);
}

export function FiltersMenu({
	filters,
	genres,
	drives,
	onChange,
}: {
	filters: Filters;
	genres: string[];
	drives?: { name: string; label: string }[];
	onChange: (filters: Filters) => void;
}) {
	const { t } = useI18n();
	const presence: [Presence, string][] = [
		["any", t("Filters.Any")],
		["with", t("Filters.With")],
		["without", t("Filters.Without")],
	];
	const missingOn = filters.missingOn ?? [];
	const active = activeFilters(filters);
	return (
		<Menu label={t("View.Filters")} badge={active} className="filters-panel">
			<div className="filters-head">
				<strong>{t("View.Filters")}</strong>
				{active > 0 && (
					<button
						type="button"
						className="link"
						onClick={() => onChange(DEFAULT_FILTERS)}
					>
						{t("Filters.Clear")}
					</button>
				)}
			</div>

			<section className="filters-section">
				<h4>{t("Columns.Format")}</h4>
				<div className="toggle-chips">
					{(["nsp", "nsz", "xci", "xcz"] as Format[]).map((format) => (
						<button
							key={format}
							type="button"
							className="toggle-chip"
							aria-pressed={filters.formats[format]}
							onClick={() =>
								onChange({
									...filters,
									formats: {
										...filters.formats,
										[format]: !filters.formats[format],
									},
								})
							}
						>
							{format.toUpperCase()}
						</button>
					))}
				</div>
			</section>

			<div className="filters-pair">
				<section className="filters-section">
					<h4>{t("Columns.Update")}</h4>
					<Choice
						value={filters.update}
						options={presence}
						onChange={(update) => onChange({ ...filters, update })}
					/>
				</section>
				<section className="filters-section">
					<h4>{t("Columns.Dlc")}</h4>
					<Choice
						value={filters.dlc}
						options={presence}
						onChange={(dlc) => onChange({ ...filters, dlc })}
					/>
				</section>
			</div>

			{drives && drives.length > 0 && (
				<section className="filters-section">
					<h4>{t("Filters.MissingOn")}</h4>
					{drives.map((drive) => (
						<label key={drive.name} className="check drive-check">
							<input
								type="checkbox"
								checked={missingOn.includes(drive.name)}
								onChange={(e) =>
									onChange({
										...filters,
										missingOn: e.target.checked
											? [...missingOn, drive.name]
											: missingOn.filter((name) => name !== drive.name),
									})
								}
							/>
							<span className="tab-drive small">{drive.name}</span>
							<span className="ellipsis">
								{drive.label || t("Drives.NoLabel")}
							</span>
						</label>
					))}
					<span className="filters-hint">{t("Filters.MissingOnHint")}</span>
				</section>
			)}

			{genres.length > 0 && (
				<section className="filters-section">
					<h4>{t("Columns.Genre")}</h4>
					<select
						value={filters.genre}
						onChange={(e) => onChange({ ...filters, genre: e.target.value })}
					>
						<option value="">{t("Filters.AllGenres")}</option>
						{genres.map((genre) => (
							<option key={genre} value={genre}>
								{genreName(genre, t)}
							</option>
						))}
					</select>
				</section>
			)}

			<div className="filters-foot">
				<Check
					label={t("Filters.WarningsOnly")}
					checked={filters.warningsOnly}
					onChange={(warningsOnly) => onChange({ ...filters, warningsOnly })}
				/>
			</div>
		</Menu>
	);
}

export interface CoverPrefs {
	size: "s" | "m" | "l";
	art: "cover" | "box";
	names: boolean;
}

export const DEFAULT_COVER_PREFS: CoverPrefs = {
	size: "m",
	art: "cover",
	names: true,
};

export function CoversMenu({
	prefs,
	onChange,
}: {
	prefs: CoverPrefs;
	onChange: (prefs: CoverPrefs) => void;
}) {
	const { t } = useI18n();
	return (
		<Menu label={t("View.Display")}>
			<h4>{t("View.Size")}</h4>
			<Choice
				value={prefs.size}
				options={[
					["s", t("View.Small")],
					["m", t("View.Medium")],
					["l", t("View.Large")],
				]}
				onChange={(size) => onChange({ ...prefs, size })}
			/>
			<h4>{t("View.Art")}</h4>
			<Choice
				value={prefs.art}
				options={[
					["cover", t("Art.Cover")],
					["box", t("Art.Box")],
				]}
				onChange={(art) => onChange({ ...prefs, art })}
			/>
			<Check
				label={t("View.Names")}
				checked={prefs.names}
				onChange={(names) => onChange({ ...prefs, names })}
			/>
		</Menu>
	);
}
