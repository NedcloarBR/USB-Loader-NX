/** Text cut short with "…" (class "ellipsis", or the lines of a game's name) shows its whole text as a tooltip, only
 * while it is cut: one listener for the whole window instead of one per place. */
const CUT = ".ellipsis, .game-text > span, .cover-name, .drive-label";

function isCut(element: HTMLElement): boolean {
	return (
		element.scrollWidth > element.clientWidth ||
		element.scrollHeight > element.clientHeight + 1
	);
}

export function installCutTooltips(): void {
	document.addEventListener("mouseover", (event) => {
		const element =
			event.target instanceof Element
				? event.target.closest<HTMLElement>(CUT)
				: null;
		if (!element) {
			return;
		}
		// A title set by the page itself (a path, a file name) is kept.
		if (element.dataset.autoTitle === undefined && element.title) {
			return;
		}
		if (isCut(element)) {
			element.title = element.textContent?.trim() ?? "";
			element.dataset.autoTitle = "";
		} else if (element.dataset.autoTitle !== undefined) {
			element.removeAttribute("title");
			delete element.dataset.autoTitle;
		}
	});
}
