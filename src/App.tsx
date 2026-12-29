import { listen } from "@tauri-apps/api/event";
import { ArrowDownToLine } from "lucide-react";
import { useEffect, useState } from "react";
import { Toaster } from "sonner";
import logo from "@/assets/logo.svg";
import { useModelNotes } from "@/components/Models";
import { UpdateDialog } from "@/components/UpdateDialog";
import { Button, cn, Dot, Segmented } from "@/components/ui";
import { api } from "@/lib/api";
import { run, useData, useLive, useStore, useT } from "@/lib/store";
import type { Page } from "@/lib/types";
import { About } from "@/pages/About";
import { Add } from "@/pages/Add";
import { Connect } from "@/pages/Connect";
import { Home } from "@/pages/Home";
import { Records } from "@/pages/Records";
import { SettingsPage } from "@/pages/Settings";
import { Tray } from "@/pages/Tray";

const isMac = navigator.userAgent.includes("Mac");

export default function App({ tray = false }: { tray?: boolean }) {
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
      {data ? tray ? <Tray /> : <Shell /> : error && <p className="p-10 text-err select-text">{t("loadFailed", { e: error })}</p>}
      <Toaster
        theme={dark ? "dark" : "light"}
        position="bottom-center"
        offset={14}
        duration={2600}
        // 抽屉打开时也要能点提示里的按钮
        toastOptions={{ className: "pointer-events-auto", style: { background: "var(--card)", color: "var(--text)", borderColor: "var(--edge)", width: "auto", maxWidth: 440 } }}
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

type Tab = "home" | "records" | "settings";
const tabOf: Record<Page, Tab> = { home: "home", add: "home", connect: "home", records: "records", settings: "settings", about: "settings" };

function Shell() {
  const t = useT();
  const { status, platforms, update } = useData();
  useModelNotes(platforms);
  const [page, setPage] = useState<Page>("home");
  const [advanced, setAdvanced] = useState(false);
  const [busy, setBusy] = useState(false);
  const [updating, setUpdating] = useState(false);
  // 新版本撤回了：小窗跟着关，以后再有也不会自己弹出来
  useEffect(() => {
    if (!update) setUpdating(false);
  }, [update]);
  // 托盘小窗和 Mac 菜单可以直接翻到某一页
  useEffect(() => {
    const off = listen<Page>("go", (e) => e.payload in tabOf && setPage(e.payload));
    return () => void off.then((f) => f());
  }, []);
  const toggle = async () => {
    setBusy(true);
    await run(status.running ? api.stop : api.start);
    setBusy(false);
  };
  const home = () => setPage("home");
  const first = !platforms.length;
  const adding = page === "add" || (page === "home" && first);
  return (
    <div className="flex h-full flex-col">
      {/* 顶部栏空白处可以拖动窗口 */}
      <header data-tauri-drag-region className={cn("relative flex h-[54px] shrink-0 items-center", isMac ? "pl-[86px]" : "pl-5")}>
        <img src={logo} alt="" className="pointer-events-none size-[26px]" />
        <h1 className="pointer-events-none ml-2 text-[15px] font-semibold">{t("appName")}</h1>
        <div className="absolute top-3 left-1/2 -translate-x-1/2">
          <Segmented<Tab>
            item="min-w-[82px] px-2 text-[13px]"
            label={t("appName")}
            value={tabOf[page]}
            onChange={setPage}
            options={[
              ["home", t("tabHome")],
              ["records", t("tabRecords")],
              ["settings", t("tabSettings")],
            ]}
          />
        </div>
        <div className="absolute top-3 right-5 flex h-[30px] items-center gap-3.5">
          {update && (
            <Button look="main" className="h-[26px] gap-1 px-2.5 font-semibold" onClick={() => setUpdating(true)}>
              <ArrowDownToLine size={12} strokeWidth={2} />
              {t("update")}
            </Button>
          )}
          <button
            type="button"
            disabled={busy}
            onClick={toggle}
            title={t(status.running ? "clickPause" : "clickStart")}
            className="flex h-full items-center gap-[7px] text-xs text-sub hover:text-text"
          >
            <Dot tone={status.running ? "ok" : status.error ? "bad" : "off"} />
            {t(status.running ? "running" : status.error ? "notStarted" : "paused")}
          </button>
        </div>
      </header>
      {adding && <Add first={first} onClose={home} onSaved={(isFirst) => setPage(isFirst ? "connect" : "home")} />}
      {page === "home" && !first && (
        <Home
          go={setPage}
          openPort={() => {
            setAdvanced(true);
            setPage("settings");
          }}
        />
      )}
      {page === "connect" && <Connect onClose={home} onRecords={() => setPage("records")} />}
      {page === "records" && <Records />}
      {page === "settings" && <SettingsPage advanced={advanced} setAdvanced={setAdvanced} onAbout={() => setPage("about")} onUpdate={() => setUpdating(true)} />}
      {page === "about" && <About onClose={() => setPage("settings")} />}
      {updating && update && <UpdateDialog u={update} onClose={() => setUpdating(false)} />}
    </div>
  );
}
