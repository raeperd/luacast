import { defineConfig } from "cf/config";

export default defineConfig({
  worker: {
    name: "luacast",
    compatibilityDate: "2026-12-16",
    domains: ["www.1search.app"],
    workersDev: true,
    previewUrls: false,
  },
});
