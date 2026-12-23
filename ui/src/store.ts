// Downloaded clipart, kept on this computer so that it works without the internet. Each
// drawing is a record of its own, read only when it is shown or placed.

const HOME = "https://raw.githubusercontent.com/zitlem/crayon-box/main/";

type Index = { packs: { category: string; version: string; bytes: number }[] };

let opened: Promise<IDBDatabase> | null = null;

function open(): Promise<IDBDatabase> {
  opened ??= new Promise((resolve, reject) => {
    const request = indexedDB.open("flare-clipart", 1);
    request.onupgradeneeded = () => {
      request.result.createObjectStore("art");
      request.result.createObjectStore("versions");
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
  return opened;
}

const done = <T>(request: IDBRequest<T>) =>
  new Promise<T>((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });

const table = async (name: string, mode: IDBTransactionMode = "readonly") =>
  (await open()).transaction(name, mode).objectStore(name);

/** What has been downloaded, as "category/name" keys. */
export async function downloaded(): Promise<string[]> {
  return (await done((await table("art")).getAllKeys())) as string[];
}

export async function drawing(key: string): Promise<string> {
  return ((await done((await table("art")).get(key))) as string | undefined) ?? "";
}

async function get(path: string): Promise<unknown> {
  const answer = await fetch(HOME + path, { cache: "no-cache" });
  if (!answer.ok) throw new Error(`${path}: ${answer.status}`);
  return answer.json();
}

/** Fetches every category that is new or has changed. Returns how many were. */
export async function download(progress: (done: number, of: number) => void): Promise<number> {
  const { packs } = (await get("index.json")) as Index;
  const wanted = [];
  for (const pack of packs) {
    if (!/^[a-z]+$/.test(pack.category)) continue;
    const have = await done((await table("versions")).get(pack.category));
    if (have !== pack.version) wanted.push(pack);
  }
  for (const [at, pack] of wanted.entries()) {
    progress(at, wanted.length);
    const { files } = (await get(`packs/${pack.category}.json`)) as { files: Record<string, string> };
    const art = await table("art", "readwrite");
    // What the category had before is replaced.
    art.delete(IDBKeyRange.bound(`${pack.category}/`, `${pack.category}/\uffff`));
    for (const [name, svg] of Object.entries(files)) {
      if (/^[\w-]+$/.test(name) && typeof svg === "string") art.put(svg, `${pack.category}/${name}`);
    }
    await new Promise<void>((resolve, reject) => {
      art.transaction.oncomplete = () => resolve();
      art.transaction.onerror = () => reject(art.transaction.error);
    });
    await done((await table("versions", "readwrite")).put(pack.version, pack.category));
  }
  return wanted.length;
}
