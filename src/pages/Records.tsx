import { useEffect, useState } from "react";
import { Button, Confirm, Dot } from "@/components/ui";
import { api } from "@/lib/api";
import { reasonText } from "@/lib/i18n";
import { seconds, switchText } from "@/lib/status";
import { run, useData, useT } from "@/lib/store";
import type { RequestRecord } from "@/lib/types";

const two = (n: number) => String(n).padStart(2, "0");

function when(ts: number): string {
  const d = new Date(ts);
  const time = `${two(d.getHours())}:${two(d.getMinutes())}:${two(d.getSeconds())}`;
  return d.toDateString() === new Date().toDateString() ? time : `${d.getMonth() + 1}/${d.getDate()} ${time.slice(0, 5)}`;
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
  if (!list.length) {
    return (
      <div className="flex flex-1 flex-col items-center justify-center gap-1.5 pb-14">
        <p className="text-lg">{t("noRecords")}</p>
        <p className="text-sub">{t("noRecordsSub")}</p>
      </div>
    );
  }
  return (
    <div className="flex min-h-0 flex-1 flex-col px-5 pb-5">
      <div className="mb-2 flex h-[30px] shrink-0 items-center justify-between pl-1.5">
        <span className="text-xs text-sub">{t("recordsHint")}</span>
        <Confirm title={t("clearTitle")} text={t("clearText")} action={t("clear")} onYes={() => run(api.clearRecords)}>
          <Button size="sm">{t("clear")}</Button>
        </Confirm>
      </div>
      <ul className="overflow-y-auto rounded-card border border-line bg-card">
        {list.map((r) => (
          <Row key={r.id} r={r} />
        ))}
      </ul>
    </div>
  );
}

function Row({ r }: { r: RequestRecord }) {
  const t = useT();
  const tone = r.result === "ok" ? "ok" : r.result === "cancelled" ? "off" : "bad";
  const model = r.actualModel && r.actualModel !== r.model ? `${r.model} → ${r.actualModel}` : r.model;
  return (
    <li className="border-b border-line px-4 py-2.5 last:border-0">
      <div className="flex items-center gap-3">
        <span className="w-[68px] shrink-0 text-xs text-sub tabular-nums">{when(r.ts)}</span>
        <span className="w-[190px] shrink-0 truncate">{r.platform ? `${r.platform} · ${r.keyLabel}` : "—"}</span>
        <span className="min-w-0 flex-1 truncate text-sub" title={model}>
          {model}
        </span>
        <span className="flex shrink-0 items-center gap-1.5">
          <Dot tone={tone} />
          {r.result === "ok" ? t("ok") : reasonText(t, r.result)}
        </span>
        <span className="w-[52px] shrink-0 text-right text-xs text-sub tabular-nums">{seconds(r.durationMs)}</span>
      </div>
      {r.switches.length > 0 && <p className="mt-0.5 pl-20 text-xs break-words text-sub">{switchText(r, t)}</p>}
    </li>
  );
}
