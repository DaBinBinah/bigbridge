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

/** 数据有变化、回到窗口、电脑睡醒、过了 0 点，都重新读一遍。 */
export function useLive() {
  useEffect(() => {
    const again = () => void refresh();
    again();
    const off = listen("changed", again);
    addEventListener("focus", again);
    document.addEventListener("visibilitychange", again);
    let day = new Date().toDateString();
    const id = setInterval(() => {
      if (new Date().toDateString() === day) return;
      day = new Date().toDateString();
      again();
    }, 15_000);
    return () => {
      void off.then((f) => f());
      removeEventListener("focus", again);
      document.removeEventListener("visibilitychange", again);
      clearInterval(id);
    };
  }, []);
}

/** 有 Key 休息到点时重新读一遍：正在用谁会自己变，停下的会接着用。 */
export function useBackInTime() {
  const data = useStore((s) => s.data);
  useEffect(() => {
    const at = (data?.platforms ?? []).flatMap((p) => [p.restUntil, ...p.keys.map((k) => k.cooldownUntil)]).filter((x) => x !== null && x > Date.now()) as number[];
    if (!at.length) return;
    // 太久的先不管，那时数据早就重新读过了
    const id = setTimeout(() => void refresh(), Math.min(Math.min(...at) - Date.now() + 100, 3_600_000));
    return () => clearTimeout(id);
  }, [data]);
}

/** 界面都在数据读到后才画，所以这里一定有值。 */
export const useData = () => useStore((s) => s.data!);
export const useLang = () => useStore((s) => s.data?.settings.language ?? "zh");

export function useT(): T {
  const lang = useLang();
  return useMemo(() => translator(lang), [lang]);
}

/** 当前时间。有倒计时每秒走一次，平时 15 秒一次，到期和过 0 点时文字会跟着变。 */
export function useNow(ticking = false): number {
  const data = useStore((s) => s.data);
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    setNow(Date.now());
    const id = setInterval(() => setNow(Date.now()), ticking ? 1000 : 15_000);
    return () => clearInterval(id);
  }, [ticking, data]);
  return now;
}
