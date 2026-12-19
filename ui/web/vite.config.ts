import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import tailwindcss from "@tailwindcss/vite";
import vue from "@vitejs/plugin-vue";
import { defineConfig } from "vite";
import { FileTaskalisk } from "../dist/files.js";

async function capture(name: "root" | "failed" | "empty") {
  const blob = async (suffix: string) =>
    new Blob([await readFile(new URL("../test/fixtures/" + name + suffix, import.meta.url))]);
  return new FileTaskalisk({
    repository: "o/r",
    plan: await blob(".jsonl"),
    ...(name === "failed" ? { inventory: await blob(".inventory.json") } : { graph: await blob(".dag.json") }),
  }).read();
}

export default defineConfig(({ mode }) => ({
  define: { "process.env.NODE_ENV": JSON.stringify("production") },
  resolve: { alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) } },
  plugins: [
    vue(), tailwindcss(),
    {
      name: "verified-fixtures",
      async buildStart() {
        const data = { root: await capture("root"), failed: await capture("failed"), empty: await capture("empty") };
        this.emitFile({
          type: "asset",
          fileName: "fixture.js",
          source: [
            "const captures = " + JSON.stringify(data) + ";",
            "const sample = location.hash === '#failed' ? captures.failed : location.hash === '#empty' ? captures.empty : captures.root;",
            "window.fixture = TaskaliskExplorer.mount(document.querySelector('main'), sample);",
          ].join("\n"),
        });
      },
    },
  ],
  build: {
    outDir: mode === "test" ? "dist-test" : "dist",
    lib: {
      entry: mode === "test" ? "test/index.ts" : "src/index.ts",
      name: "TaskaliskExplorer",
      formats: ["iife"],
      fileName: () => "explorer.js",
      cssFileName: "explorer",
    },
  },
}));
