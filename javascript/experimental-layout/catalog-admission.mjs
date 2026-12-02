// Cold-open the actual authored catalog variants; never reuse a layout session.
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const [glue, fontPath, ...args] = process.argv.slice(2);
const named = args[0] === "--named";
const paths = named ? args.slice(2) : args;
if (!fontPath || !paths.length) {
  throw new Error("Usage: node catalog-admission.mjs GLUE FONT [--named ALTERNATE] DOCX [DOCX ...]");
}
const glueUrl = pathToFileURL(resolve(glue));
const wasm = await import(glueUrl);
await wasm.default({ module_or_path: await readFile(new URL("./rocx_bg.wasm", glueUrl)) });
const font = await readFile(fontPath);
const alternate = named && await readFile(args[1]);
const report = [];
for (const artifact of paths) {
  const bytes = await readFile(artifact);
  const session = named
    ? wasm.ExperimentalLayoutSession.withDirectFonts("DejaVu Sans", font, "Layout Alternate", alternate, 768)
    : new wasm.ExperimentalLayoutSession(font, 768);
  try {
    let opened;
    try {
      opened = named ? session.openDirectFontSectionPages(bytes) : session.openSizedSectionPages(bytes);
    } catch (error) {
      // A Wasm trap or JavaScript type error is a probe failure, not admission.
      if (error?.constructor !== Error) throw error;
      report.push({ artifact, status: "rejected", diagnostic: error.message });
      continue;
    }
    try {
      const geometry = opened.geometry();
      try {
        report.push({ artifact, status: "supported", pages: geometry.pageCount });
      } finally {
        geometry.free();
      }
    } finally {
      opened.free();
    }
  } finally {
    session.free();
  }
}
console.log(JSON.stringify(report));
