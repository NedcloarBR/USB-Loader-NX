import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// The Tauri window loads this server in development; the port is the devUrl of tauri.conf.json.
export default defineConfig({
	plugins: [react()],
	clearScreen: false,
	server: {
		port: 1420,
		strictPort: true,
		watch: { ignored: ["**/src-tauri/**", "**/crates/**", "**/target/**"] },
	},
	build: { target: "es2022" },
});
