import { ChevronDown } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { toast } from "sonner";
import logo from "@/assets/logo.svg";
import { Button, Card, cn, Confirm, CopyButton, Input, Segmented, Select, Switch } from "@/components/ui";
import { api } from "@/lib/api";
import { run, useData, useT } from "@/lib/store";

const isMac = navigator.userAgent.includes("Mac");

export function SettingsPage({ advanced, setAdvanced, onAbout }: { advanced: boolean; setAdvanced: (on: boolean) => void; onAbout: () => void }) {
  const t = useT();
  const { settings: s, localKey, version } = useData();
  const save = (patch: Partial<typeof s>) => run(() => api.saveSettings(patch));
  const [auto, setAuto] = useState<boolean | null>(null);
  useEffect(() => void api.getAutostart().then(setAuto), []);
  // 展开后滚到看得见的地方
  const more = useRef<HTMLElement>(null);
  useEffect(() => {
    if (advanced) more.current?.scrollIntoView?.({ block: "end" });
  }, [advanced]);

  return (
    <div className="flex min-h-0 flex-1 flex-col pb-4">
      <div className="flex min-h-0 flex-1 flex-col gap-3.5 overflow-y-scroll pr-3 pl-5">
        <div className="shrink-0">
          <h2 className="mb-1.5 ml-0.5 text-xs text-sub">{t("common")}</h2>
          <Card>
            <Item label={t("howToUse")} hint={t("howToUseHint")}>
              <Segmented
                label={t("howToUse")}
                value={s.strategy}
                onChange={(strategy) => save({ strategy })}
                options={[
                  ["rotate", t("rotate")],
                  ["drain", t("drain")],
                ]}
              />
            </Item>
            <Item label={t("remind")} hint={t("remindHint")}>
              <Switch aria-label={t("remind")} checked={s.remindExpiry} onCheckedChange={(remindExpiry) => save({ remindExpiry })} />
            </Item>
            <Item label={t("autostart")}>
              <Switch
                aria-label={t("autostart")}
                disabled={auto === null}
                checked={auto ?? false}
                onCheckedChange={async (on) => {
                  await run(() => api.setAutostart(on));
                  setAuto(await api.getAutostart());
                }}
              />
            </Item>
            <Item label={t("keepRunning")} hint={t(isMac ? "keepRunningMac" : "keepRunningWin")}>
              <Switch aria-label={t("keepRunning")} checked={s.closeToTray} onCheckedChange={(closeToTray) => save({ closeToTray })} />
            </Item>
            <Item label={t("language")}>
              <Select
                label={t("language")}
                value={s.language}
                onChange={(language) => save({ language })}
                options={[
                  ["zh", "简体中文"],
                  ["en", "English"],
                ]}
              />
            </Item>
            <Item label={t("theme")}>
              <Select
                label={t("theme")}
                value={s.theme}
                onChange={(theme) => save({ theme })}
                options={[
                  ["system", t("system")],
                  ["light", t("light")],
                  ["dark", t("dark")],
                ]}
              />
            </Item>
          </Card>
        </div>
        <Card ref={more}>
          <button type="button" aria-expanded={advanced} onClick={() => setAdvanced(!advanced)} className="flex min-h-[52px] w-full items-center px-4 text-left hover:bg-hover">
            <span className="flex-1">
              {t("advanced")}
              <span className="mt-px block text-xs text-sub">{t("advancedHint")}</span>
            </span>
            <ChevronDown size={15} strokeWidth={1.8} className={cn("text-icon transition-transform", advanced && "rotate-180")} />
          </button>
          {advanced && (
            <div className="border-t border-line">
              <Item label={t("port")} hint={t("portHint")}>
                <Port key={s.port} port={s.port} />
              </Item>
              <Item label={t("localKey")} hint={t("localKeyHint")}>
                <span className="font-mono text-xs text-sub">{localKey}</span>
                <CopyButton look="field" size="sm" job={() => api.copy("key")}>
                  {t("copy")}
                </CopyButton>
                <Confirm title={t("regenTitle")} text={t("regenText")} action={t("regenerate")} onYes={() => run(api.newLocalKey, t("regenDone"))}>
                  <Button look="field" size="sm">
                    {t("regenerate")}
                  </Button>
                </Confirm>
              </Item>
              <Item label={t("proxy")} hint={t("proxyHint")}>
                <Proxy key={s.proxyUrl} url={s.proxyUrl} on={s.proxyEnabled} />
              </Item>
            </div>
          )}
        </Card>
      </div>
      <button type="button" onClick={onAbout} className="mx-5 mt-3 flex shrink-0 items-center gap-2 text-left text-xs text-sub hover:opacity-80">
        <img src={logo} alt="" className="size-[18px]" />
        <span className="flex-1">大桥 BigBridge {version}</span>
        <span className="text-link">{t("aboutApp")}</span>
      </button>
    </div>
  );
}

function Item({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <div className="box-content flex min-h-12 items-center gap-3 border-t border-line px-4 first:border-0">
      <div className="min-w-0 flex-1">
        {label}
        {hint && <div className="mt-px text-xs text-sub">{hint}</div>}
      </div>
      {children}
    </div>
  );
}

function Port({ port }: { port: number }) {
  const t = useT();
  const [v, setV] = useState(String(port));
  const save = async () => {
    const n = Number(v);
    if (n === port) return;
    if (!Number.isInteger(n) || n < 1024 || n > 65535) {
      toast.error(t("portBad"));
      setV(String(port));
    } else if (!(await run(() => api.saveSettings({ port: n }), t("saved")))) {
      setV(String(port));
    }
  };
  return (
    <Input
      aria-label={t("port")}
      inputMode="numeric"
      className="w-20 text-center tabular-nums"
      value={v}
      onChange={(e) => setV(e.target.value.replace(/\D/g, "").slice(0, 5))}
      onBlur={save}
      onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
    />
  );
}

function Proxy({ url, on }: { url: string; on: boolean }) {
  const t = useT();
  const [v, setV] = useState(url);
  const saveUrl = async () => {
    if (v.trim() !== url && !(await run(() => api.saveSettings({ proxyUrl: v }), t("saved")))) setV(url);
  };
  return (
    <>
      <Input
        aria-label={t("proxy")}
        className="w-[210px]"
        placeholder="http://127.0.0.1:7890"
        value={v}
        onChange={(e) => setV(e.target.value)}
        onBlur={saveUrl}
        onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
      />
      <Switch aria-label={t("proxy")} checked={on} onCheckedChange={(proxyEnabled) => run(() => api.saveSettings({ proxyUrl: v, proxyEnabled }))} />
    </>
  );
}
