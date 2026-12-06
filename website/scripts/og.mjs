// Generate website/public/og.png, the 1200×630 image a shared link shows: the top of the built
// page in the dark theme, as a 600px-wide screen draws it at 2×, which ends under the hero's first
// row. Run `pnpm build` first, then `CHROME=<a Chrome or Chromium binary> pnpm og`.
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
    "--window-size=600,315",
    "--force-device-scale-factor=2",
    "--hide-scrollbars",
    // 0 is dark.
    "--blink-settings=preferredColorScheme=0",
    // The caret blinks for 4.4s and then rests in view.
    "--virtual-time-budget=5000",
    `http://localhost:${server.port}/`,
  ]);
} finally {
  await server.stop();
}
