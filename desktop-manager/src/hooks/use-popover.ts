import { useEffect, useRef, useState } from "react";

/** Open state of a menu that closes on Escape or a click outside it. */
export function usePopover<T extends HTMLElement = HTMLDivElement>() {
	const [open, setOpen] = useState(false);
	const ref = useRef<T>(null);

	useEffect(() => {
		if (!open) {
			return;
		}
		const close = (event: MouseEvent | KeyboardEvent) => {
			if (
				event instanceof KeyboardEvent
					? event.key === "Escape"
					: !ref.current?.contains(event.target as Node)
			) {
				setOpen(false);
			}
		};
		document.addEventListener("mousedown", close);
		document.addEventListener("keydown", close);
		return () => {
			document.removeEventListener("mousedown", close);
			document.removeEventListener("keydown", close);
		};
	}, [open]);

	return { open, setOpen, ref };
}
