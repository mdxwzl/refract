// Page thumbnails rendered in the webview with pdf.js, so no native PDF library is needed.
import { convertFileSrc } from "@tauri-apps/api/core";
import workerUrl from "pdfjs-dist/build/pdf.worker.min.mjs?url";
import { api } from "./api";

/** Loaded with the first PDF: it is almost half of the app's JavaScript. */
async function loadPdfjs() {
  const pdfjs = await import("pdfjs-dist");
  pdfjs.GlobalWorkerOptions.workerSrc = workerUrl;
  return pdfjs;
}

/** PNG data URLs of the first `max` pages, `height` px high. */
export async function pdfThumbs(path: string, max: number, height: number): Promise<string[]> {
  await api.audioAllow(path).catch(() => {});
  const data = new Uint8Array(await (await fetch(convertFileSrc(path))).arrayBuffer());
  const pdfjs = await loadPdfjs();
  const task = pdfjs.getDocument({ data });
  const doc = await task.promise;
  const out: string[] = [];
  try {
    for (let n = 1; n <= Math.min(doc.numPages, max); n++) {
      const page = await doc.getPage(n);
      const base = page.getViewport({ scale: 1 });
      const vp = page.getViewport({ scale: height / base.height });
      const canvas = document.createElement("canvas");
      canvas.width = Math.ceil(vp.width);
      canvas.height = Math.ceil(vp.height);
      await page.render({ canvas, viewport: vp }).promise;
      out.push(canvas.toDataURL("image/png"));
    }
  } finally {
    void task.destroy();
  }
  return out;
}
