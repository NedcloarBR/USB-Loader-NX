/** The webview behaves as a desktop window: no browser menu, shortcuts, zoom, navigation or dragging. */

const editable = (target: EventTarget | null) =>
	target instanceof HTMLElement &&
	(target.isContentEditable || target.closest("input, textarea") !== null);

/** Ctrl (or Cmd) + these keys are the browser's: refresh, print, save, find, view source, history, downloads. */
const BROWSER_KEYS = new Set([
	"r",
	"p",
	"s",
	"f",
	"g",
	"u",
	"h",
	"j",
	"o",
	"n",
	"t",
	"w",
]);
const ZOOM_KEYS = new Set(["+", "-", "=", "0", "_"]);
/** On their own: refresh, find again, caret browsing, full screen, the browser's help and dev tools, and Tab (no
 * moving the focus around the page). */
const PLAIN_KEYS = new Set([
	"Tab",
	"F1",
	"F3",
	"F5",
	"F7",
	"F11",
	"F12",
	"BrowserBack",
	"BrowserForward",
	"BrowserRefresh",
]);

function blockKeys(event: KeyboardEvent) {
	const key = event.key.toLowerCase();
	const ctrl = event.ctrlKey || event.metaKey;
	const blocked =
		PLAIN_KEYS.has(event.key) ||
		(event.altKey &&
			(event.key === "ArrowLeft" || event.key === "ArrowRight")) ||
		(ctrl && (BROWSER_KEYS.has(key) || ZOOM_KEYS.has(key))) ||
		(ctrl && event.shiftKey && ["i", "c", "j", "delete"].includes(key));
	if (blocked) {
		event.preventDefault();
		event.stopPropagation();
	}
}

export function installDesktopBehavior() {
	// Text fields keep their own menu (cut, copy, paste); everything else has none.
	document.addEventListener("contextmenu", (event) => {
		if (!editable(event.target)) {
			event.preventDefault();
		}
	});
	document.addEventListener("keydown", blockKeys, { capture: true });
	// Ctrl + wheel and pinch zoom the page.
	document.addEventListener(
		"wheel",
		(event) => event.ctrlKey && event.preventDefault(),
		{ passive: false },
	);
	// The mouse's back and forward buttons.
	for (const type of ["mouseup", "mousedown", "auxclick"] as const) {
		document.addEventListener(type, (event) => {
			if (event.button === 3 || event.button === 4) {
				event.preventDefault();
			}
		});
	}
	// Images and links are not dragged out of the window, and files dropped on it do not open in it.
	document.addEventListener("dragstart", (event) => {
		if (!editable(event.target)) {
			event.preventDefault();
		}
	});
	for (const type of ["dragover", "drop"] as const) {
		document.addEventListener(type, (event) => event.preventDefault());
	}
}
