import { useEffect, useRef } from "react";

interface DialogProps {
	title: string;
	/** A line under the title, outside what scrolls. */
	subtitle?: string;
	/** What stays in view above the part that scrolls (the drive, options, notices). */
	fixed?: React.ReactNode;
	children: React.ReactNode;
	actions: React.ReactNode;
	onClose: () => void;
}

/** A modal dialog (the platform's <dialog>, so focus and Escape behave). */
export function Dialog({
	title,
	subtitle,
	fixed,
	children,
	actions,
	onClose,
}: DialogProps) {
	const ref = useRef<HTMLDialogElement>(null);
	useEffect(() => {
		ref.current?.showModal();
		// The dialog's own action (Convert, Transfer, Delete) has the focus, not the first button (Cancel).
		ref.current
			?.querySelector<HTMLButtonElement>(
				".dialog-actions button:last-child:not(:disabled)",
			)
			?.focus();
	}, []);
	return (
		<dialog ref={ref} className="dialog" onClose={onClose}>
			<header className="dialog-head">
				<h2>{title}</h2>
				{subtitle && <p className="muted">{subtitle}</p>}
			</header>
			{fixed && <div className="dialog-fixed">{fixed}</div>}
			<div className="dialog-body">{children}</div>
			<div className="dialog-actions">{actions}</div>
		</dialog>
	);
}
