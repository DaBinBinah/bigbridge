import { useEffect, useState } from "react";
import { toast } from "sonner";
import { daysLeft, expiryView, findExpiries, isExpired, saveText, toDate, type Expiry, type Validity } from "@/lib/expiry";
import type { T } from "@/lib/i18n";
import { clean } from "@/lib/parse";
import { useNow, useT } from "@/lib/store";
import { cn, ExpiryText, Input } from "./ui";

/** 把用户随手写的日期认成标准写法：2026/12/31、12月31日、30天 都行。 */
export function readDate(text: string, now: Date): Validity | undefined {
  const s = clean(text).trim();
  if (!s) return null;
  return findExpiries(`有效期 ${s}`, now)[0]?.value;
}

/** 日期下面那句说明。 */
function explain(e: Validity, now: Date, t: T): string {
  if (!e) return t("exNone");
  if (e === "never") return t("exNever");
  if (isExpired(e, now)) return t("exGone");
  const [y, m, d] = e.date.split("-").map(Number);
  const day = t("md", { m, d });
  const next = new Date(y, m - 1, d + 1);
  const after = t("md", { m: next.getMonth() + 1, d: next.getDate() });
  const n = daysLeft(e, now);
  const text = e.time ? t("exTime", { d: day, t: e.time }) : n ? t("exLeft", { n, d: day, e: after }) : t("exToday", { e: after });
  return e.estimated ? t("exGuess", { rest: text }) : text;
}

/** 改有效期：填日期，或点“长期有效”“7 天”“30 天”。 */
export function ExpiryEditor({ value, onChange, compact }: { value: Validity; onChange: (v: Validity) => void; compact?: boolean }) {
  const t = useT();
  const now = new Date(useNow());
  const shown = value && value !== "never" ? saveText(value) : "";
  const [text, setText] = useState(shown);
  useEffect(() => setText(shown), [shown]);

  const commit = () => {
    if (text.trim() === shown) return;
    const v = readDate(text, new Date());
    if (v === undefined) {
      toast.error(t("dateBad"));
      return setText(shown);
    }
    setText(v && v !== "never" ? saveText(v) : "");
    onChange(v);
  };
  const plus = (days: number): Expiry => ({ date: toDate(new Date(now.getFullYear(), now.getMonth(), now.getDate() + days)) });
  const chip = (label: string, v: Validity) => {
    const on = saveText(v) === saveText(value);
    return (
      <button
        type="button"
        aria-pressed={on}
        onClick={() => onChange(v)}
        className={cn("h-[30px] shrink-0 rounded-btn border border-edge bg-card px-3 text-[13px] whitespace-nowrap hover:bg-hover", on && "border-main text-link")}
      >
        {label}
      </button>
    );
  };
  const tone = !value || value === "never" ? "normal" : value.estimated ? "soon" : expiryView(value, now).tone;
  return (
    <div className="min-w-0 flex-1">
      <div className={cn("flex items-center gap-2", compact && "gap-1.5")}>
        <Input
          aria-label={t("expiry")}
          placeholder={t("datePlaceholder")}
          className={cn("w-32 font-mono", value && value !== "never" && value.time && "w-40")}
          value={text}
          onChange={(e) => setText(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => e.key === "Enter" && commit()}
        />
        {chip(t("never"), "never")}
        {chip(t("days", { n: 7 }), plus(7))}
        {chip(t("days", { n: 30 }), plus(30))}
      </div>
      <ExpiryText view={{ text: explain(value, now, t), tone }} className="mt-1.5 [&>span]:whitespace-normal" />
    </div>
  );
}
