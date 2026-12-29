import { Button, Card, CopyButton, Dot, Line, SubPage } from "@/components/ui";
import { api, type Copy } from "@/lib/api";
import { useData, useT } from "@/lib/store";

export function Connect({ onClose, onRecords }: { onClose: () => void; onRecords: () => void }) {
  const t = useT();
  const { address, localKey, connected, today } = useData();
  const things: [Copy, string, string][] = [
    ["url", t("url"), address],
    ["key", "Key", localKey],
    ["model", t("model"), "auto"],
  ];
  const halfway = !connected && today.requests > 0;
  return (
    <SubPage title={t("connectApps")} onClose={onClose}>
      <ol className="mt-1 mb-4 flex shrink-0 flex-col gap-2.5 text-[13px]">
        {[t("step1"), t("step2"), t("step3")].map((s, i) => (
          <li key={s} className="flex items-center gap-2.5">
            <span className="flex size-[22px] shrink-0 items-center justify-center rounded-full bg-main-soft text-xs text-link">{i + 1}</span>
            {s}
          </li>
        ))}
      </ol>
      <Card>
        {things.map(([what, label, value]) => (
          <Line key={what} label={label}>
            <span className="min-w-0 flex-1 truncate font-mono text-[13px]">{value}</span>
            <CopyButton look="field" size="sm" aria-label={t("copyThing", { what: label })} job={() => api.copy(what)}>
              {t("copy")}
            </CopyButton>
          </Line>
        ))}
      </Card>
      <div className="mt-3.5 flex shrink-0 items-center gap-3">
        <span className="flex-1 text-xs text-sub">{t("connectOnce")}</span>
        <CopyButton look="main" size="lg" className="min-w-[104px]" job={() => api.copy("all")}>
          {t("copyAll")}
        </CopyButton>
      </div>
      <Card className="mt-[18px] flex items-center gap-2.5 px-4 py-3 text-[13px]" role="status">
        <Dot tone={connected ? "ok" : "rest"} />
        <span className="flex-1">{t(connected ? "connected" : halfway ? "halfway" : "waiting")}</span>
        {halfway && (
          <Button look="text" className="h-auto px-0" onClick={onRecords}>
            {t("tabRecords")}
          </Button>
        )}
      </Card>
    </SubPage>
  );
}
