import { useEffect, useState, type ReactNode } from "react";
import { toast } from "sonner";
import { Button, Confirm, Input, Segmented, Switch } from "@/components/ui";
import { api } from "@/lib/api";
import { run, useData, useT } from "@/lib/store";

export function SettingsPage() {
  const t = useT();
  const { settings: s, localKey, version } = useData();
  const save = (patch: Partial<typeof s>) => run(() => api.saveSettings(patch));
  const [auto, setAuto] = useState<boolean | null>(null);
  useEffect(() => void api.getAutostart().then(setAuto), []);

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3.5 overflow-y-auto px-5 pb-5">
      <Card>
        <Line label={t("port")} hint={t("portHint")}>
          <Port key={s.port} port={s.port} />
        </Line>
        <Line label={t("localKey")} hint={t("localKeyHint")}>
          <span className="font-mono text-xs text-sub">{localKey}</span>
          <Button onClick={() => run(api.copyLocalKey, t("copied"))}>{t("copy")}</Button>
          <Confirm title={t("regenTitle")} text={t("regenText")} action={t("regenerate")} onYes={() => run(api.newLocalKey, t("regenDone"))}>
            <Button>{t("regenerate")}</Button>
          </Confirm>
        </Line>
      </Card>
      <Card>
        <Line label={t("autostart")} hint={t("autostartHint")}>
          <Switch
            aria-label={t("autostart")}
            disabled={auto === null}
            checked={auto ?? false}
            onCheckedChange={async (on) => {
              await run(() => api.setAutostart(on));
              setAuto(await api.getAutostart());
            }}
          />
        </Line>
        <Line label={t("closeToTray")} hint={t("closeToTrayHint")}>
          <Switch aria-label={t("closeToTray")} checked={s.closeToTray} onCheckedChange={(closeToTray) => save({ closeToTray })} />
        </Line>
        <Line label={t("proxy")} hint={t("proxyHint")}>
          <Proxy key={s.proxyUrl} url={s.proxyUrl} on={s.proxyEnabled} />
        </Line>
      </Card>
      <Card>
        <Line label={t("language")}>
          <Segmented
            look="small"
            label={t("language")}
            value={s.language}
            onChange={(language) => save({ language })}
            options={[
              { value: "zh", label: "中文" },
              { value: "en", label: "English" },
            ]}
          />
        </Line>
        <Line label={t("theme")}>
          <Segmented
            look="small"
            label={t("theme")}
            value={s.theme}
            onChange={(theme) => save({ theme })}
            options={[
              { value: "system", label: t("system") },
              { value: "light", label: t("light") },
              { value: "dark", label: t("dark") },
            ]}
          />
        </Line>
        <Line label={t("version")}>
          <span className="text-sub">{version}</span>
        </Line>
      </Card>
    </div>
  );
}

const Card = ({ children }: { children: ReactNode }) => (
  <section className="shrink-0 rounded-card border border-line bg-card">{children}</section>
);

function Line({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <div className="flex min-h-[50px] items-center gap-2 border-b border-line py-1.5 pr-4 pl-[17px] last:border-0">
      <div className="min-w-0 flex-1">
        <div>{label}</div>
        {hint && <div className="truncate text-xs text-sub">{hint}</div>}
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
