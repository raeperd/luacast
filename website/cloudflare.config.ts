import { defineConfig } from "cf/config";

export default defineConfig({
  worker: {
    name: "luacast",
    compatibilityDate: "2026-12-16",
    // www.1search.app is attached to the Worker in Cloudflare, not listed here: with `domains` set,
    // every deploy rewrites the domain, and the workflow's token may not.
    workersDev: true,
    previewUrls: false,
  },
});
