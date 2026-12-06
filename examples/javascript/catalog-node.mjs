import { mkdir, readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { imageFile } from "rocx-docx/node";
import { catalogNames, generateCatalog, generateTextCopy, generateGuardedBold } from "./catalog.mjs";

const [imageDir, outputDir] = process.argv.slice(2);
if (imageDir === "--text-copy" && process.argv.length === 5) {
  await writeFile(process.argv[4], await generateTextCopy(await readFile(outputDir)));
} else if (imageDir === "--guarded-bold" && process.argv.length === 5) {
  const bytes = await generateGuardedBold(await readFile(outputDir));
  if (bytes !== null) await writeFile(process.argv[4], bytes);
} else {
  if (!imageDir || !outputDir || process.argv.length !== 4) {
    throw new Error("Usage: node catalog-node.mjs IMAGE_DIR OUTPUT_DIR | --text-copy INPUT.docx OUTPUT.docx | --guarded-bold INPUT.docx OUTPUT.docx");
  }
  const artifacts = await generateCatalog((filename) => readFile(join(imageDir, filename)), {
    namedPng: imageFile(join(imageDir, "sample.png")),
  });
  await mkdir(outputDir, { recursive: true });
  await Promise.all(Object.entries(catalogNames).map(([key, filename]) => writeFile(join(outputDir, filename), artifacts[key])));
}
