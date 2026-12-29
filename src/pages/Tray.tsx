import { useEffect } from "react";
import logo from "@/assets/logo.svg";
import { Button, Card, Status, Switch, Tile } from "@/components/ui";
import { api } from "@/lib/api";
import { platformLook } from "@/lib/status";
import { run, useData, useNow, useT } from "@/lib/store";

/** 点菜单栏图标弹出的小窗，340×372。 */
export function Tray() {
  const t = useT();
  const { status, current, platforms } = useData();
  const now = useNow(true);
  useEffect(() => void document.documentElement.classList.add("tray"), []);
  const word = t(status.running ? "running" : status.error ? "notStarted" : "paused");
  return (
    <div className="flex h-full flex-col overflow-hidden rounded-xl bg-bg px-3.5 pb-3.5 shadow-[inset_0_0_0_1px_var(--edge)]">
      <div className="flex h-[50px] shrink-0 items-center gap-2 text-[15px] font-semibold">
        <img src={logo} alt="" className="size-6" />
        <h1 className="flex-1">{t("appName")}</h1>
        <span className="text-xs font-normal text-sub">{word}</span>
        <Switch aria-label={t("run")} checked={status.running} onCheckedChange={(on) => run(on ? api.start : api.stop)} />
      </div>
      <Card className="flex items-center gap-3 px-3 py-2.5">
        <div className="min-w-0 flex-1">
          <div className="text-xs text-sub">{t("using")}</div>
          <div className="mt-0.5 truncate">{status.running && current ? `${current.platform} · ${current.keyLabel}` : t("noneTitle")}</div>
        </div>
        <Button look="main" size="lg" onClick={() => api.go("connect")}>
          {t("connectShort")}
        </Button>
      </Card>
      <ul className="mt-2.5 mb-2.5 min-h-0 overflow-y-auto rounded-card border border-edge bg-card empty:hidden">
        {platforms.filter((p) => p.enabled).map((p) => (
          <li key={p.id} className="box-content flex h-[46px] items-center gap-2.5 border-t border-line px-3 text-[13px] first:border-0">
            <Tile preset={p.preset} name={p.name} size={24} />
            <span className="min-w-0 flex-1 truncate">{p.name}</span>
            <Status look={platformLook(p, now, t, true)} className="shrink-0 gap-1.5 text-xs text-sub" />
          </li>
        ))}
      </ul>
      <div className="flex-1" />
      <div className="flex shrink-0 justify-between text-[13px] text-sub">
        <button type="button" className="hover:text-text" onClick={() => api.go("home")}>
          {t("openApp")}
        </button>
        <button type="button" className="hover:text-text" onClick={() => api.quit()}>
          {t("quit")}
        </button>
      </div>
    </div>
  );
}
