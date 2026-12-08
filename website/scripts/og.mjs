// Generate website/public/og.png, the 1200×630 image a shared link shows: the top of the built
// page as a 1067px-wide screen draws it at 1.125×, which ends under the hero's first row. It is the
// narrowest screen with the copy and the panel side by side. Run `pnpm build` first, then
// `CHROME=<a Chrome or Chromium binary> pnpm og`.
import { execFile } from "node:child_process";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { preview } from "astro";

const root = fileURLToPath(new URL("..", import.meta.url));
const server = await preview({ root, logLevel: "silent" });
try {
  await promisify(execFile)(process.env.CHROME, [
    "--headless",
    `--screenshot=${root}public/og.png`,
    "--window-size=1067,560",
    "--force-device-scale-factor=1.125",
    "--hide-scrollbars",
    // The page's fonts load before the shot.
    "--virtual-time-budget=5000",
    `http://localhost:${server.port}/`,
  ]);
} finally {
  await server.stop();
}
