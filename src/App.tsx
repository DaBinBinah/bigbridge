import { useEffect, useState } from "react";
import { Toaster } from "sonner";
import logo from "@/assets/logo.svg";
import { cn, Dot, Segmented } from "@/components/ui";
import { api } from "@/lib/api";
import { run, useData, useLive, useStore, useT } from "@/lib/store";
import { Home } from "@/pages/Home";
import { Records } from "@/pages/Records";
import { SettingsPage } from "@/pages/Settings";

type Tab = "home" | "records" | "settings";

const isMac = navigator.userAgent.includes("Mac");

export default function App() {
  useLive();
  const t = useT();
  const { data, error } = useStore();
  const dark = useDark(data?.settings.theme ?? "system");
  const lang = data?.settings.language ?? "zh";
  const loaded = !!data || !!error;

  useEffect(() => {
    document.documentElement.lang = lang === "en" ? "en" : "zh-CN";
  }, [lang]);
  // 第一次画好后才显示窗口
  useEffect(() => {
    if (loaded) void api.windowReady().catch(() => {});
  }, [loaded]);

  return (
    <>
      {data ? <Shell /> : error && <p className="p-10 text-bad select-text">{t("loadFailed", { e: error })}</p>}
      <Toaster
        theme={dark ? "dark" : "light"}
        position="bottom-center"
        offset={14}
        duration={2600}
        toastOptions={{ style: { background: "var(--card)", color: "var(--text)", borderColor: "var(--line)", width: "auto", maxWidth: 440 } }}
      />
    </>
  );
}

function useDark(theme: string): boolean {
  const [sys, setSys] = useState(() => matchMedia("(prefers-color-scheme: dark)").matches);
  useEffect(() => {
    const m = matchMedia("(prefers-color-scheme: dark)");
    const on = () => setSys(m.matches);
    m.addEventListener("change", on);
    return () => m.removeEventListener("change", on);
  }, []);
  const dark = theme === "dark" || (theme === "system" && sys);
  useEffect(() => void document.documentElement.classList.toggle("dark", dark), [dark]);
  return dark;
}

function Shell() {
  const t = useT();
  const { status } = useData();
  const [tab, setTab] = useState<Tab>("home");
  const [busy, setBusy] = useState(false);
  const toggle = async () => {
    setBusy(true);
    await run(status.running ? api.stop : api.start);
    setBusy(false);
  };
  return (
    <div className="flex h-full flex-col">
      {/* 顶部栏空白处可以拖动窗口 */}
      <header data-tauri-drag-region className={cn("relative flex h-[58px] shrink-0 items-center pb-1", isMac ? "pl-20" : "pl-5")}>
        <img src={logo} alt="" className="pointer-events-none size-6" />
        <h1 className="pointer-events-none ml-[7px] text-[15px]">{t("appName")}</h1>
        <div className="absolute top-3 left-1/2 -translate-x-1/2">
          <Segmented
            look="tabs"
            label={t("appName")}
            value={tab}
            onChange={setTab}
            options={[
              { value: "home", label: t("tabHome") },
              { value: "records", label: t("tabRecords") },
              { value: "settings", label: t("tabSettings") },
            ]}
          />
        </div>
        <button
          type="button"
          disabled={busy}
          onClick={toggle}
          title={t(status.running ? "clickPause" : "clickStart")}
          className="absolute top-3 right-11 flex h-[30px] items-center gap-1.5 rounded-btn px-2 text-xs text-sub hover:text-text"
        >
          {t(status.running ? "running" : status.error ? "notStarted" : "paused")}
          <Dot tone={status.running ? "ok" : status.error ? "bad" : "off"} />
        </button>
      </header>
      {tab === "home" && <Home goSettings={() => setTab("settings")} />}
      {tab === "records" && <Records />}
      {tab === "settings" && <SettingsPage />}
    </div>
  );
}
