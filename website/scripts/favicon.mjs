// Generate website/public/favicon.ico (16, 32, 48 px PNG-in-ICO) from per-size
// supersampled geometry in favicon-params.json. Pass `--preview <dir>` to also
// write nearest-neighbour zoomed and light/dark tab preview sheets.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { Resvg } from "@resvg/resvg-js";

const here = dirname(fileURLToPath(import.meta.url));
const params = JSON.parse(readFileSync(join(here, "favicon-params.json"), "utf8"));
const outIco = join(here, "..", "public", "favicon.ico");
const previewIdx = process.argv.indexOf("--preview");
const previewDir = previewIdx !== -1 ? process.argv[previewIdx + 1] : null;

const hex = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
const mix = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t);
const clamp01 = (v) => Math.min(1, Math.max(0, v));
const sharpen = (a, k) => clamp01((a - 0.5) * k + 0.5);

const [TOP, BOT, WHITE, GREY, NAVY] = ["#0f172a", "#020617", "#ffffff", "#cbd5e1", "#111a36"].map(hex);
const SS = 16;

const coverage = (inside) => (x, y) => {
  let hits = 0;
  for (let i = 0; i < SS; i++)
    for (let j = 0; j < SS; j++)
      if (inside(x + (i + 0.5) / SS, y + (j + 0.5) / SS)) hits++;
  return hits / (SS * SS);
};

const inRoundedRect = (x, y, x0, y0, w, h, r) => {
  const qx = Math.max(x0 + r - x, 0, x - (x0 + w - r));
  const qy = Math.max(y0 + r - y, 0, y - (y0 + h - r));
  return x >= x0 && x <= x0 + w && y >= y0 && y <= y0 + h && qx * qx + qy * qy <= r * r;
};

// Override chars: W white, G grey, N full navy, 1..9 = 10%..90% navy on white, '-' keeps computed.
const overrideColor = (ch) =>
  ch === "W" ? WHITE : ch === "G" ? GREY : ch === "N" ? NAVY : ch >= "1" && ch <= "9" ? mix(WHITE, NAVY, Number(ch) / 10) : null;

const draw = (n) => {
  const p = params[n];
  const bg = coverage((x, y) => inRoundedRect(x, y, 0, 0, n, n, p.R));
  const bar = coverage((x, y) => inRoundedRect(x, y, p.bx, p.by, n * 3, p.bh, p.bh / 2));
  const line = coverage((x, y) =>
    p.lineRound ? inRoundedRect(x, y, p.lx, p.ly, n * 3, p.lh, p.lh / 2) : x >= p.lx && y >= p.ly && y <= p.ly + p.lh
  );
  const crescent =
    p.r > 0
      ? coverage(
          (x, y) =>
            (x - p.cx) ** 2 + (y - p.cy) ** 2 <= p.r ** 2 &&
            (x - p.cx - p.dx) ** 2 + (y - p.cy - p.dy) ** 2 > p.r2 ** 2
        )
      : () => 0;

  const pixels = [];
  for (let y = 0; y < n; y++) {
    for (let x = 0; x < n; x++) {
      let color = mix(TOP, BOT, (y + 0.5) / n);
      color = mix(color, WHITE, bar(x, y));
      color = mix(color, GREY, line(x, y));
      if (p.r > 0) color = mix(color, NAVY, sharpen(crescent(x, y), p.k ?? 1));
      const ov = p.override?.[y]?.[x];
      if (ov && ov !== "-") color = overrideColor(ov) ?? color;
      pixels.push([x, y, color.map(Math.round), bg(x, y)]);
    }
  }
  return pixels;
};

const svgRects = (pixels, scale = 1, ox = 0, oy = 0) =>
  pixels
    .filter(([, , , a]) => a > 0)
    .map(
      ([x, y, c, a]) =>
        `<rect x="${ox + x * scale}" y="${oy + y * scale}" width="${scale}" height="${scale}" fill="rgb(${c})" fill-opacity="${a.toFixed(3)}"/>`
    )
    .join("");

const renderPng = (w, h, body) =>
  new Resvg(`<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" shape-rendering="crispEdges">${body}</svg>`)
    .render()
    .asPng();

const encodeIco = (images) => {
  const header = Buffer.alloc(6 + 16 * images.length);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(images.length, 4);
  let offset = header.length;
  images.forEach(([n, png], i) => {
    const e = 6 + 16 * i;
    header.writeUInt8(n, e);
    header.writeUInt8(n, e + 1);
    header.writeUInt16LE(1, e + 4);
    header.writeUInt16LE(32, e + 6);
    header.writeUInt32LE(png.length, e + 8);
    header.writeUInt32LE(offset, e + 12);
    offset += png.length;
  });
  return Buffer.concat([header, ...images.map(([, png]) => png)]);
};

const sizes = [16, 32, 48];
const drawn = Object.fromEntries(sizes.map((n) => [n, draw(n)]));
writeFileSync(outIco, encodeIco(sizes.map((n) => [n, renderPng(n, n, svgRects(drawn[n]))])));

if (previewDir) {
  mkdirSync(previewDir, { recursive: true });
  for (const n of sizes) {
    writeFileSync(
      join(previewDir, `final-${n}.png`),
      renderPng(192, 192, `<rect width="192" height="192" fill="#f1f5f9"/>${svgRects(drawn[n], 192 / n)}`)
    );
  }
  const bgs = ["#ffffff", "#dee1e6", "#2b2c30", "#17181c"];
  let strip = "";
  bgs.forEach((bgc, row) => {
    const ry = row * 112;
    strip += `<rect y="${ry}" width="420" height="112" fill="${bgc}"/>`;
    strip += svgRects(drawn[16], 1, 20, ry + 48) + svgRects(drawn[32], 1, 56, ry + 40) + svgRects(drawn[48], 1, 108, ry + 32);
    strip += svgRects(drawn[16], 2, 184, ry + 40) + svgRects(drawn[32], 2, 232, ry + 24) + svgRects(drawn[48], 2, 312, ry + 8);
  });
  writeFileSync(join(previewDir, "final-tabs.png"), renderPng(420, 112 * bgs.length, strip));
}
