// Calls to the native side for files.

import { invoke } from "@tauri-apps/api/core";

export type Chosen = { path: string; name: string };
export type Autosaved = { key: string; name: string; path: string | null };

export const pickOpen = () => invoke<Chosen[]>("pick_open");
export const pickSave = (name: string, extension: string) =>
  invoke<Chosen | null>("pick_save", { name, extension });
export const readFile = async (path: string) => new Uint8Array(await invoke<ArrayBuffer>("read_file", { path }));
export const recentFiles = () => invoke<Chosen[]>("recent_files");
export const startupFiles = () => invoke<Chosen[]>("startup_files");

/** With `remember`, the file joins the recent list. */
export const writeFile = (path: string, data: Uint8Array, remember: boolean) =>
  invoke("write_file", data, {
    headers: { path: encodeURIComponent(path), ...(remember ? { remember: "1" } : {}) },
  });

export const autosaveWrite = (key: string, name: string, path: string | null, data: Uint8Array) =>
  invoke("autosave_write", data, {
    headers: {
      key,
      name: encodeURIComponent(name),
      ...(path ? { path: encodeURIComponent(path) } : {}),
    },
  });
export const autosaveRemove = (key: string) => invoke("autosave_remove", { key });
export const autosaveList = () => invoke<Autosaved[]>("autosave_list");
export const autosaveRead = async (key: string) =>
  new Uint8Array(await invoke<ArrayBuffer>("autosave_read", { key }));

export const copyPicture = (data: Uint8Array) => invoke("copy_picture", data);
export const pickFolder = () => invoke<Chosen | null>("pick_folder");
export const writeInFolder = (folder: string, name: string, data: Uint8Array) =>
  invoke("write_in_folder", data, { headers: { folder: encodeURIComponent(folder), name: encodeURIComponent(name) } });
export const copyText = (text: string) => invoke("copy_text", { text });
export const quit = () => invoke("quit");

/** A file name without the endings Flare and Fireworks use. */
export const baseName = (name: string) => name.replace(/\.(fl\.png|fw\.png|png|jpe?g|gif|webp|svg|psd|pdf|ai)$/i, "");
