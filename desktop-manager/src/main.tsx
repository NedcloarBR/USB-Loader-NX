import "@fontsource-variable/figtree";
import "./styles/app.css";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./app";
import { installDesktopBehavior } from "./desktop";
import { installCutTooltips } from "./tooltips";

installDesktopBehavior();
installCutTooltips();

const root = document.getElementById("root");
if (root) {
	createRoot(root).render(
		<StrictMode>
			<App />
		</StrictMode>,
	);
}
