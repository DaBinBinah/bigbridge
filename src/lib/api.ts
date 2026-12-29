import { invoke } from "@tauri-apps/api/core";
import type { NewPlatform, Platform, RequestRecord, Settings, Snapshot } from "./types";

type PlatformPatch = Partial<Pick<Platform, "name" | "apiUrl" | "enabled" | "model" | "models">>;

/** 调用后端。出错时抛出的就是可以直接给用户看的一句话。 */
export const api = {
  snapshot: () => invoke<Snapshot>("get_snapshot"),
  addPlatform: (input: NewPlatform) => invoke<number>("add_platform", { input }),
  updatePlatform: (id: number, patch: PlatformPatch) => invoke<void>("update_platform", { id, patch }),
  deletePlatform: (id: number) => invoke<void>("delete_platform", { id }),
  reorder: (ids: number[]) => invoke<void>("reorder_platforms", { ids }),
  fetchModels: (from: { platformId: number } | { apiUrl: string; format: string; key: string }) =>
    invoke<string[]>("fetch_models", from),
  addKeys: (platformId: number, text: string) => invoke<[number, number]>("add_keys", { platformId, text }),
  updateKey: (id: number, patch: { label?: string; enabled?: boolean }) => invoke<void>("update_key", { id, ...patch }),
  replaceKey: (id: number, key: string) => invoke<void>("replace_key", { id, key }),
  deleteKey: (id: number) => invoke<void>("delete_key", { id }),
  testKey: (id: number) => invoke<string>("test_key", { id }),
  start: () => invoke<void>("start_server"),
  stop: () => invoke<void>("stop_server"),
  saveSettings: (patch: Partial<Settings>) => invoke<void>("save_settings", { patch }),
  getAutostart: () => invoke<boolean>("get_autostart"),
  setAutostart: (on: boolean) => invoke<void>("set_autostart", { on }),
  copyAddress: () => invoke<void>("copy_address"),
  copyLocalKey: () => invoke<void>("copy_local_key"),
  newLocalKey: () => invoke<void>("regenerate_local_key"),
  records: () => invoke<RequestRecord[]>("list_records"),
  clearRecords: () => invoke<void>("clear_records"),
  windowReady: () => invoke<void>("window_ready"),
};
