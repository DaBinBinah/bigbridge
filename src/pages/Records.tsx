import { useEffect, useState } from "react";
import { ShareIcon, SwitchIcon } from "@/components/icons";
import { ShareDialog } from "@/components/ShareDialog";
import { Button, Card, cn, Confirm, Dot } from "@/components/ui";
import { api } from "@/lib/api";
import { reasonText } from "@/lib/i18n";
import { seconds, switchText } from "@/lib/status";
import { run, useData, useLang, useT } from "@/lib/store";
import { tokenText } from "@/lib/tokens";
import type { RequestRecord } from "@/lib/types";

const two = (n: number) => String(n).padStart(2, "0");
const grid = "grid grid-cols-[44px_minmax(0,1fr)_116px_60px_76px_46px] items-center gap-3.5 px-4";

function when(ts: number): string {
  const d = new Date(ts);
  return d.toDateString() === new Date().toDateString() ? `${two(d.getHours())}:${two(d.getMinutes())}` : `${d.getMonth() + 1}/${d.getDate()}`;
}

export function Records() {
  const t = useT();
  const data = useData();
  const [list, setList] = useState<RequestRecord[] | null>(null);
  // 主数据每次刷新，这里也跟着刷新
  useEffect(() => {
    let live = true;
    api.records().then(
      (r) => live && setList(r),
      () => live && setList([]),
    );
    return () => {
      live = false;
    };
  }, [data]);

  if (!list) return null;
  return (
    <div className="flex min-h-0 flex-1 flex-col px-5 pb-4">
      <Totals />
      <div className="flex h-12 shrink-0 items-center justify-between">
        <span className="text-[13px] text-sub tabular-nums">{t("today", { a: data.today.requests, b: data.today.switches })}</span>
        {list.length > 0 && (
          <Confirm title={t("clearTitle")} text={t("clearText")} action={t("clearYes")} onYes={() => run(api.clearRecords)}>
            <Button>{t("clear")}</Button>
          </Confirm>
        )}
      </div>
      {list.length ? (
        <Card className="flex min-h-0 shrink flex-col">
          {/* 表头跟着一起滚，列才对得齐 */}
          <div className="min-h-0 overflow-y-auto">
            <div className={cn(grid, "sticky top-0 box-content h-9 border-b border-line bg-card text-xs text-sub")}>
              <span>{t("cTime")}</span>
              <span>{t("cWho")}</span>
              <span>{t("model")}</span>
              <span className="text-right">Token</span>
              <span>{t("cResult")}</span>
              <span className="text-right">{t("cTook")}</span>
            </div>
            <ul>
              {list.map((r) => (
                <Row key={r.id} r={r} />
              ))}
            </ul>
          </div>
        </Card>
      ) : (
        <div className="flex flex-1 flex-col items-center justify-center gap-1.5 pb-10">
          <p className="text-base">{t("noRecords")}</p>
          <p className="text-[13px] text-sub">{t("noRecordsSub")}</p>
        </div>
      )}
      <div className="flex-1" />
      <p className="shrink-0 pt-3 text-xs text-sub">{t("recordsFoot")}</p>
    </div>
  );
}

function Totals() {
  const t = useT();
  const lang = useLang();
  const { tokens: n } = useData();
  const [sharing, setSharing] = useState(false);
  const parts: [string, number][] = [
    [t("tToday"), n.today],
    [t("tWeek"), n.week],
    [t("tMonth"), n.month],
    [t("tQuarter"), n.quarter],
    [t("tYear"), n.year],
  ];
  return (
    <Card className="box-content flex min-h-[46px] items-center justify-between gap-3 px-4 text-[13px] text-sub">
      <span>Token</span>
      {parts.map(([name, v]) => (
        <span key={name} className="whitespace-nowrap">
          {name} <b className="font-semibold text-text tabular-nums">{tokenText(v, lang)}</b>
        </span>
      ))}
      <span title={n.all ? undefined : t("shareLater")}>
        <Button look="main" disabled={!n.all} onClick={() => setSharing(true)}>
          <ShareIcon size={15} />
          {t("share")}
        </Button>
      </span>
      {sharing && <ShareDialog onClose={() => setSharing(false)} />}
    </Card>
  );
}

function Row({ r }: { r: RequestRecord }) {
  const t = useT();
  const lang = useLang();
  const tone = r.result === "ok" ? "ok" : r.result === "cancelled" ? "off" : "bad";
  const model = r.actualModel || r.model;
  const n = tokenText(r.tokens, lang);
  return (
    <li className={cn(grid, "box-content border-t border-line text-[13px] first:border-0", r.switches.length ? "min-h-12 py-1" : "min-h-11")}>
      <span className="text-sub tabular-nums" title={new Date(r.ts).toLocaleString()}>
        {when(r.ts)}
      </span>
      <div className="min-w-0">
        <div className="truncate">{r.platform ? `${r.platform} · ${r.keyLabel}` : "—"}</div>
        {r.switches.length > 0 && (
          <div className="mt-[3px] flex gap-[5px] text-xs text-sub">
            <SwitchIcon size={13} className="mt-0.5 shrink-0 text-link" />
            <span className="min-w-0 break-words">{switchText(r, t)}</span>
          </div>
        )}
      </div>
      <span className="truncate font-mono text-xs text-sub" title={model}>
        {model}
      </span>
      <span className="text-right whitespace-nowrap tabular-nums">{r.tokens ? (r.tokensEstimated ? t("about", { n }) : n) : "—"}</span>
      <span className="flex items-center gap-[7px]">
        <Dot tone={tone} />
        <span className="leading-tight">{r.result === "ok" ? t("ok") : reasonText(t, r.result)}</span>
      </span>
      <span className="text-right whitespace-nowrap text-sub tabular-nums">{t("secs", { s: seconds(r.durationMs) })}</span>
    </li>
  );
}
