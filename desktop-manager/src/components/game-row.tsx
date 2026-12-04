import { useRef, useState } from "react";
import { api, type Game } from "../api";
import type { Column, ColumnContext } from "../columns";
import { capitalize } from "../format";
import { useI18n } from "../i18n/i18n";

interface GameRowProps {
	game: Game;
	columns: Column[];
	context: ColumnContext;
	publisher: string | undefined;
	icon: string | undefined;
	checked: boolean;
	onToggle: () => void;
	/** How many copies of the game the row stands for (PC library). */
	copies: number;
	selected: boolean;
	onSelect: () => void;
}

export function GameIcon({
	icon,
	size,
}: {
	icon: string | undefined;
	size: number;
}) {
	return icon ? (
		<img
			className="icon"
			src={api.iconUrl(icon)}
			alt=""
			width={size}
			height={size}
			loading="lazy"
		/>
	) : (
		<span className="icon placeholder" style={{ width: size, height: size }} />
	);
}

/** A row: the whole row picks the game for the side panel; its checkbox marks it for an action. */
export function GameRow({
	game,
	columns,
	context,
	publisher,
	icon,
	checked,
	copies,
	onToggle,
	selected,
	onSelect,
}: GameRowProps) {
	const { t } = useI18n();
	const text = useRef<HTMLSpanElement>(null);
	const [tooltip, setTooltip] = useState<string | undefined>(undefined);
	// In the PC library two copies of a game are expected (an original and its conversion): the copies tag says it.
	const warning = game.warnings.find(
		(w) => !(copies > 1 && w.kind === "duplicate"),
	);
	// The name and publisher as a tooltip, only when the column is too narrow for them.
	const measure = () => {
		const cut = [...(text.current?.children ?? [])].some(
			(line) => line.scrollWidth > line.clientWidth,
		);
		setTooltip(
			cut ? [context.name, publisher].filter(Boolean).join("\n") : undefined,
		);
	};
	return (
		<div className="row" data-selected={selected} data-checked={checked}>
			<button
				type="button"
				className="row-hit"
				aria-label={context.name}
				title={tooltip}
				onMouseEnter={measure}
				onClick={onSelect}
			/>
			<input
				type="checkbox"
				className="row-check"
				aria-label={context.name}
				checked={checked}
				onChange={onToggle}
			/>
			<span className="game">
				<span className="icon-wrap">
					<GameIcon icon={icon} size={40} />
					{warning && (
						<span
							className="warn-badge"
							title={t(`Warnings.${capitalize(warning.kind)}`)}
						/>
					)}
				</span>
				<span className="game-text" ref={text}>
					<span className="game-name">{context.name}</span>
					<span className="muted">{publisher}</span>
				</span>
				{copies > 1 && (
					<span className="copies">
						{t("Library.Copies", { COUNT: copies })}
					</span>
				)}
			</span>
			{columns.map((column) => (
				<span
					key={column.id}
					className={column.numeric ? "cell numeric" : "cell"}
				>
					{column.render(game, context)}
				</span>
			))}
		</div>
	);
}
