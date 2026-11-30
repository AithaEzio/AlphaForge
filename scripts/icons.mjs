import sharp from 'sharp';
import { copyFile, mkdir, writeFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';

await mkdir('public', { recursive: true });
await mkdir('src-tauri/icons', { recursive: true });

// Concept C ("App Icon") is the primary Hero Logo & Windows taskbar icon.
// Crop snugly to the rounded-square tile and apply a crisp transparent rounded mask.
const heroSource = 'Ref/logo-hero-source.jpg';
const secondarySource = 'Ref/logo-secondary-source.jpg';

if (!existsSync(heroSource)) {
  if (existsSync('public/logo.png') && existsSync('src-tauri/icons/icon.ico')) {
    console.log('Pre-generated AlphaForge logos and Windows icon.ico already present; skipping regeneration.');
    process.exit(0);
  }
  throw new Error(`Missing icon source ${heroSource} and pre-generated icons were not found.`);
}

const heroMeta = await sharp(heroSource).metadata();
const inset = Math.round((heroMeta.width ?? 1024) * 0.068);
const tile = (heroMeta.width ?? 1024) - inset * 2;
const radius = Math.round(tile * 0.22);

const roundedMask = Buffer.from(
  `<svg width="${tile}" height="${tile}" xmlns="http://www.w3.org/2000/svg">` +
    `<rect x="0" y="0" width="${tile}" height="${tile}" rx="${radius}" ry="${radius}" fill="#ffffff"/>` +
  `</svg>`
);

const heroClean = await sharp(heroSource)
  .extract({ left: inset, top: inset, width: tile, height: tile })
  .ensureAlpha()
  .composite([{ input: roundedMask, blend: 'dest-in' }])
  .png({ compressionLevel: 9 })
  .toBuffer();

// Export crisp 512px hero logo for UI (Curtain, Topbar, About)
await sharp(heroClean).resize(512, 512).png({ compressionLevel: 9 }).toFile('public/logo.png');

// Export multi-size Windows icon assets and ICO from Concept C
const sizes = [16, 24, 32, 48, 64, 128, 256];
const pngs = [];
for (const size of sizes) {
  const png = await sharp(heroClean)
    .resize(size, size, { kernel: 'lanczos3' })
    .png({ compressionLevel: 9 })
    .toBuffer();
  pngs.push(png);
  await writeFile(`src-tauri/icons/${size}.png`, png);
}

const header = Buffer.alloc(6 + sizes.length * 16);
header.writeUInt16LE(0, 0);
header.writeUInt16LE(1, 2);
header.writeUInt16LE(sizes.length, 4);
let offset = header.length;
sizes.forEach((size, i) => {
  const n = 6 + i * 16;
  header[n] = size === 256 ? 0 : size;
  header[n + 1] = size === 256 ? 0 : size;
  header.writeUInt16LE(1, n + 4);
  header.writeUInt16LE(32, n + 6);
  header.writeUInt32LE(pngs[i].length, n + 8);
  header.writeUInt32LE(offset, n + 12);
  offset += pngs[i].length;
});
await writeFile('src-tauri/icons/icon.ico', Buffer.concat([header, ...pngs]));

// Concept B ("Forged Cut") is the Secondary Showcase Artwork (Empty Drop Zone / Banner).
if (existsSync(secondarySource)) {
  const secSize = 512;
  const circleMask = Buffer.from(
    `<svg width="${secSize}" height="${secSize}" xmlns="http://www.w3.org/2000/svg">` +
      `<rect x="0" y="0" width="${secSize}" height="${secSize}" rx="56" ry="56" fill="#ffffff"/>` +
    `</svg>`
  );
  await sharp(secondarySource)
    .resize(secSize, secSize, { fit: 'cover' })
    .ensureAlpha()
    .composite([{ input: circleMask, blend: 'dest-in' }])
    .png({ compressionLevel: 9 })
    .toFile('public/logo-secondary.png');
}

// Keep a copy of Aitha's creator logo if staged in Ref
if (existsSync('Ref/aitha-logo.png')) {
  await copyFile('Ref/aitha-logo.png', 'public/aitha-logo.png');
}

console.log('Generated AlphaForge logos and Windows icon.ico successfully.');
