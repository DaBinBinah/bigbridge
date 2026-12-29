import { listen } from "@tauri-apps/api/event";
import { useEffect, useMemo, useState } from "react";
import { toast } from "sonner";
import { create } from "zustand";
import { api } from "./api";
import { translator, type T } from "./i18n";
import type { Snapshot } from "./types";

interface State {
  data: Snapshot | null;
  error: string;
}

export const useStore = create<State>(() => ({ data: null, error: "" }));

let running = false;
let again = false;

/** 重新读一遍数据。正在读时再叫，会在读完后补读一次，保证最后看到的是新的。 */
export async function refresh(): Promise<void> {
  if (running) {
    again = true;
    return;
  }
  running = true;
  try {
    useStore.setState({ data: await api.snapshot(), error: "" });
  } catch (e) {
    useStore.setState({ error: String(e) });
  } finally {
    running = false;
  }
  if (again) {
    again = false;
    await refresh();
  }
}

/** 做一件事，完了刷新；出错弹一句话。返回有没有成功。 */
export async function run(job: () => Promise<unknown>, done?: string): Promise<boolean> {
  try {
    await job();
    if (done) toast.success(done);
    return true;
  } catch (e) {
    toast.error(String(e));
    return false;
  } finally {
    await refresh();
  }
}

export function useLive() {
  useEffect(() => {
    void refresh();
    const off = listen("changed", () => void refresh());
    return () => void off.then((f) => f());
  }, []);
}

/** 界面都在数据读到后才画，所以这里一定有值。 */
export const useData = () => useStore((s) => s.data!);

export function useT(): T {
  const lang = useStore((s) => s.data?.settings.language ?? "zh");
  return useMemo(() => translator(lang), [lang]);
}

/** 当前时间；有倒计时才每秒走一次。 */
export function useNow(ticking: boolean): number {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    setNow(Date.now());
    if (!ticking) return;
    const id = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(id);
  }, [ticking]);
  return now;
}
