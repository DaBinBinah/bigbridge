import path from "node:path";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: { alias: { "@": path.resolve(import.meta.dirname, "src") } },
  clearScreen: false,
  // 界面从本机读取，不用为了下载快而拆小
  build: { chunkSizeWarningLimit: 800 },
  server: { port: 1420, strictPort: true, watch: { ignored: ["**/src-tauri/**"] } },
  test: {
    environment: "jsdom",
    globals: true,
    css: false,
    setupFiles: ["./src/test/setup.ts"],
    include: ["src/**/*.test.{ts,tsx}"],
    // 这两个用 node 自带的测试跑，见 scripts/test-parse.mjs
    exclude: ["src/lib/parse.test.ts", "src/lib/expiry.test.ts"],
  },
});
