import { readFileSync } from "node:fs";
import { FileTaskalisk } from "../dist/files.js";
import { createFrame, updateFrame } from "../dist/frame.js";
import { projectScene } from "../dist/scene.js";

const raw = name => readFileSync(new URL("./fixtures/" + name, import.meta.url));
export const file = name => new Blob([raw(name)]);
export const rows = name => raw(name + ".jsonl").toString().trim().split("\n").map(JSON.parse);
export const jsonl = records => new Blob(records.map(row => JSON.stringify(row) + "\n"));
export const guide = () => JSON.parse(raw("planning/guide.json"));
export const advice = value => new Blob([JSON.stringify(value)]);
export const capture = (name, planning, plan = file(name + ".jsonl")) => ({
  repository: "o/r", plan, graph: file(name + ".dag.json"), planning,
});
export const open = async files => createFrame(await new FileTaskalisk(files).read());
export const press = (frame, key) => updateFrame(frame, { type: "key", key }).frame;
export const sceneOf = frame => projectScene(frame).scene;
export const node = (scene, id) => scene.nodes.find(n => n.id === id);
export const text = (scene, id) => node(scene, id)?.text?.value;
