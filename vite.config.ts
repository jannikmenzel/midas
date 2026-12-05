import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { midUi } from "@mid/ui/vite";
import { defineConfig } from "vite";

const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  plugins: [react(), tailwindcss(), midUi()],
  clearScreen: false,
  resolve: { dedupe: ["react", "react-dom", "@tauri-apps/api"] },
  server: {
    port: 1430,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1431 } : undefined,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  build: {
    target: "safari15",
    sourcemap: false,
  },
});
