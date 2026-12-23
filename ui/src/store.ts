// Clipart kept as ordinary files in Flare/Clipart in the home folder: a folder for each
// downloaded category, and "Mine" for the person's own pieces.

import { invoke } from "@tauri-apps/api/core";
import { type Category, KINDS } from "./clipart.ts";

const HOME = "https://raw.githubusercontent.com/zitlem/crayon-box/main/";

/** The folder of the person's own pieces. */
export const MINE = "Mine";

type Pack = Category & { version: string; bytes: number };
type Index = { packs: Pack[]; extras?: Pack[] };
/** What was downloaded: the categories, each one's version, and the files that came in it. */
type Record_ = { categories: Category[]; versions: Record<string, string>; files: Record<string, string[]> };

const PICTURE = /\.(png|jpe?g|webp)$/i;
export const usableFile = (name: string) => /\.svg$/i.test(name) || PICTURE.test(name);

/** Every clipart file, as "category/name.ext". */
export const files = async () => (await invoke<string[]>("data_list")).filter(usableFile);

const bytesOf = async (path: string) =>
  new Uint8Array(await invoke<ArrayBuffer>("data_read", { path: `Clipart/${path}` }));

const write = (path: string, data: Uint8Array) =>
  invoke("data_write", data, { headers: { path: encodeURIComponent(`Clipart/${path}`) } });

const remove = (path: string) => invoke("data_remove", { path: `Clipart/${path}` });

/** A drawing as SVG text, or a picture as a data address. */
export async function drawing(path: string): Promise<string> {
  const bytes = await bytesOf(path);
  if (!PICTURE.test(path)) return new TextDecoder().decode(bytes);
  const type = path.toLowerCase().endsWith("png") ? "png" : path.toLowerCase().endsWith("webp") ? "webp" : "jpeg";
  let binary = "";
  for (let at = 0; at < bytes.length; at += 0x8000) binary += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
  return `data:image/${type};base64,${btoa(binary)}`;
}

async function record(): Promise<Record_> {
  try {
    const saved = JSON.parse(new TextDecoder().decode(await bytesOf("catalog.json"))) as Partial<Record_>;
    return { categories: saved.categories ?? [], versions: saved.versions ?? {}, files: saved.files ?? {} };
  } catch {
    return { categories: [], versions: {}, files: {} };
  }
}

/** The categories downloaded, in the order the repository lists them. */
export const catalog = async () => (await record()).categories;

/** A file name made from a piece's name, safe on every system. */
export const fileName = (name: string) =>
  name.replace(/[\\/:*?"<>|\u0000-\u001f]/g, " ").replace(/^[.\s]+|[.\s]+$/g, "").slice(0, 80) || "Picture";

/** Saves one of the person's own pieces, never over another. */
export async function keepPiece(name: string, svg: string) {
  const taken = new Set((await files()).map((f) => f.toLowerCase()));
  const base = fileName(name);
  let path = `${MINE}/${base}.svg`;
  for (let n = 2; taken.has(path.toLowerCase()); n++) path = `${MINE}/${base} ${n}.svg`;
  await write(path, new TextEncoder().encode(svg));
}

export const removePiece = (path: string) => remove(path);

async function get(path: string): Promise<unknown> {
  const answer = await fetch(HOME + path, { cache: "no-cache" });
  if (!answer.ok) throw new Error(`${path}: ${answer.status}`);
  return answer.json();
}

/** A downloaded file's name and contents, or null if it is not something Flare keeps. */
function unpack(name: string, value: unknown): [string, Uint8Array] | null {
  if (!/^[\w-]+$/.test(name) || typeof value !== "string") return null;
  if (value.startsWith("<")) return [`${name}.svg`, new TextEncoder().encode(value)];
  const picture = /^data:image\/(png|jpeg|webp);base64,/.exec(value);
  if (!picture) return null;
  const bytes = Uint8Array.from(atob(value.slice(picture[0].length)), (c) => c.charCodeAt(0));
  return [`${name}.${picture[1] === "jpeg" ? "jpg" : picture[1]}`, bytes];
}

/** Fetches every category that is new or has changed, and removes what earlier downloads
 * brought that is gone. Files a person added are left alone. Returns how many changed. */
export async function download(progress: (done: number, of: number) => void): Promise<number> {
  const index = (await get("index.json")) as Index;
  const packs = [...index.packs, ...(index.extras ?? [])].filter(
    (p) => /^[a-z0-9_-]+$/.test(p.category) && p.category !== MINE.toLowerCase() && KINDS.includes(p.kind ?? "clipart"),
  );
  const had = await record();
  const present = new Set(await files());
  // A category is fetched again if it changed or any of its files is missing.
  const wanted = packs.filter(
    (p) => had.versions[p.category] !== p.version || (had.files[p.category] ?? []).some((f) => !present.has(f)),
  );
  const keep = () => write("catalog.json", new TextEncoder().encode(JSON.stringify(had)));
  const drop = async (paths: string[]) => {
    for (const path of paths) await remove(path);
  };
  for (const [at, pack] of wanted.entries()) {
    progress(at, wanted.length);
    const found = (await get(`packs/${pack.category}.json`)) as { files: Record<string, unknown> };
    const came: string[] = [];
    for (const [name, value] of Object.entries(found.files)) {
      const file = unpack(name, value);
      if (!file) continue;
      const path = `${pack.category}/${file[0]}`;
      await write(path, file[1]);
      came.push(path);
    }
    await drop((had.files[pack.category] ?? []).filter((path) => !came.includes(path)));
    had.files[pack.category] = came;
    had.versions[pack.category] = pack.version;
    had.categories = packs.filter((p) => had.versions[p.category]);
    await keep();
  }
  for (const gone of Object.keys(had.files).filter((c) => !packs.some((p) => p.category === c))) {
    await drop(had.files[gone]);
    delete had.files[gone];
    delete had.versions[gone];
  }
  had.categories = packs;
  await keep();
  return wanted.length;
}
