import { defineConfig } from "vite";

export default defineConfig({
  build: { target: "safari16.4" },
  worker: { format: "es" },
});
