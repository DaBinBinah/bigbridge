import { invoke } from "@tauri-apps/api/core";
import type { NewKey, Only, Outcome, Page, Platform, RequestRecord, SaveItem, Settings, Snapshot, Strategy } from "./types";

type PlatformPatch = Partial<Pick<Platform, "enabled">>;
export interface AddedModel {
  name: string;
  result: "ok" | "missing" | "unsure" | "known";
}
export type Copy = "url" | "key" | "model" | "all";

/** 调用后端。出错时抛出的就是可以直接给用户看的一句话。 */
export const api = {
  snapshot: () => invoke<Snapshot>("get_snapshot"),
  savePlatforms: (items: SaveItem[]) => invoke<{ added: number; duplicate: number }>("save_platforms", { items }),
  probe: (input: { apiUrl: string; key: string; format: string; models: string[] }) => invoke<Outcome>("probe_platform", { input }),
  findKnown: (keys: string[]) => invoke<(string | null)[]>("find_known", { keys }),
  readClipboard: () => invoke<string>("read_clipboard"),
  updatePlatform: (id: number, patch: PlatformPatch) => invoke<void>("update_platform", { id, patch }),
  deletePlatform: (id: number) => invoke<void>("delete_platform", { id }),
  reorder: (ids: number[]) => invoke<void>("reorder_platforms", { ids }),
  setStrategy: (to: Strategy) => invoke<void>("set_strategy", { to }),
  useOnly: (target: Only) => invoke<void>("use_only", { target }),
  dismissNotice: () => invoke<void>("dismiss_notice"),
  /** 返回没拿到的原因；拿到了或不用拉是 null */
  fetchModels: (platformId: number, force: boolean) => invoke<string | null>("fetch_models", { platformId, force }),
  checkModel: (platformId: number) => invoke<void>("check_model", { platformId }),
  setDefaultModel: (platformId: number, name: string) => invoke<"ok" | "missing" | "unsure">("set_default_model", { platformId, name }),
  addModels: (platformId: number, names: string[]) => invoke<AddedModel[]>("add_models", { platformId, names }),
  removeModel: (platformId: number, name: string) => invoke<void>("remove_model", { platformId, name }),
  dismissModelNote: (platformId: number) => invoke<void>("dismiss_model_note", { platformId }),
  addKeys: (platformId: number, keys: NewKey[]) => invoke<[number, number]>("add_keys", { platformId, keys }),
  updateKey: (id: number, patch: { label?: string; enabled?: boolean }) => invoke<void>("update_key", { id, ...patch }),
  replaceKey: (id: number, key: NewKey) => invoke<void>("replace_key", { id, key }),
  setExpiry: (id: number, expiry: string) => invoke<string | null>("set_key_expiry", { id, expiry }),
  deleteKey: (id: number) => invoke<void>("delete_key", { id }),
  testKey: (id: number) => invoke<string>("test_key", { id }),
  start: () => invoke<void>("start_server"),
  stop: () => invoke<void>("stop_server"),
  saveSettings: (patch: Partial<Omit<Settings, "strategy">>) => invoke<void>("save_settings", { patch }),
  getAutostart: () => invoke<boolean>("get_autostart"),
  setAutostart: (on: boolean) => invoke<void>("set_autostart", { on }),
  copy: (what: Copy) => invoke<void>("copy_connection", { what }),
  newLocalKey: () => invoke<void>("regenerate_local_key"),
  records: () => invoke<RequestRecord[]>("list_records"),
  clearRecords: () => invoke<void>("clear_records"),
  copyImage: (pixels: Uint8Array) => invoke<void>("copy_image", pixels),
  saveImage: (png: Uint8Array) => invoke<boolean>("save_image", png),
  /** 返回有没有新版本 */
  checkUpdate: () => invoke<boolean>("check_update"),
  downloadUpdate: () => invoke<void>("download_update"),
  cancelUpdate: () => invoke<void>("cancel_update"),
  installUpdate: () => invoke<void>("install_update"),
  openLink: (id: string) => invoke<void>("open_link", { id }),
  go: (page: Page) => invoke<void>("go", { page }),
  quit: () => invoke<void>("quit_app"),
  windowReady: () => invoke<void>("window_ready"),
};
