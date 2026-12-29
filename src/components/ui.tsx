import { cva, type VariantProps } from "class-variance-authority";
import { clsx, type ClassValue } from "clsx";
import { Check, ChevronDown, Clock } from "lucide-react";
import { AlertDialog, Switch as RSwitch } from "radix-ui";
import { useEffect, useState, type ComponentProps, type ReactNode } from "react";
import { twMerge } from "tailwind-merge";
import presets from "@/config/platforms.json";
import type { ExpiryTone } from "@/lib/expiry";
import type { Look, Tone } from "@/lib/status";
import { run, useT } from "@/lib/store";

export const cn = (...c: ClassValue[]) => twMerge(clsx(c));

const button = cva(
  "inline-flex shrink-0 items-center justify-center gap-1.5 rounded-btn text-[13px] whitespace-nowrap transition-colors disabled:opacity-45",
  {
    variants: {
      look: {
        main: "border border-main bg-main text-white hover:not-disabled:opacity-90",
        plain: "border border-edge bg-card hover:not-disabled:bg-hover",
        field: "border border-edge bg-field hover:not-disabled:bg-hover",
        text: "text-link hover:not-disabled:opacity-75",
        quiet: "text-sub hover:not-disabled:text-text",
        bad: "bg-bad text-white hover:not-disabled:opacity-90",
      },
      size: { lg: "h-[34px] px-3.5", md: "h-8 px-3", sm: "h-[30px] px-3", tiny: "px-1 py-2 text-xs", icon: "size-7" },
    },
    defaultVariants: { look: "plain", size: "md" },
  },
);

export function Button({ look, size, className, ...p }: ComponentProps<"button"> & VariantProps<typeof button>) {
  return <button type="button" className={cn(button({ look, size }), className)} {...p} />;
}

/** 点了以后变成“已复制”，过一会儿变回来。 */
export function CopyButton({ job, children, ...p }: { job: () => Promise<unknown> } & ComponentProps<typeof Button>) {
  const t = useT();
  const [done, setDone] = useState(false);
  useEffect(() => {
    if (!done) return;
    const id = setTimeout(() => setDone(false), 1800);
    return () => clearTimeout(id);
  }, [done]);
  return (
    <Button {...p} onClick={async () => setDone(await run(job))}>
      {done ? t("copied") : children}
    </Button>
  );
}

export function Switch({ className, ...p }: ComponentProps<typeof RSwitch.Root>) {
  return (
    <RSwitch.Root
      className={cn(
        "h-[22px] w-[38px] shrink-0 rounded-full bg-(--knob-off) p-0.5 transition-colors data-[state=checked]:bg-(--knob-on) disabled:opacity-45",
        className,
      )}
      {...p}
    >
      <RSwitch.Thumb className="block size-[18px] rounded-full bg-(--knob) transition-transform data-[state=checked]:translate-x-4 data-[state=unchecked]:bg-white" />
    </RSwitch.Root>
  );
}

const plainText = { spellCheck: false, autoComplete: "off", autoCapitalize: "off", autoCorrect: "off" } as const;
const field = "w-full min-w-0 rounded-btn border border-edge bg-field px-2.5 text-[13px] outline-none transition-colors focus:border-main";

export function Input({ className, ...p }: ComponentProps<"input">) {
  return <input {...plainText} className={cn(field, "h-[30px]", className)} {...p} />;
}

export function Textarea({ className, ...p }: ComponentProps<"textarea">) {
  return <textarea {...plainText} className={cn(field, "block resize-none rounded-[10px] px-3 pt-2.5 pb-1 leading-normal", className)} {...p} />;
}

/** 系统自带的下拉选择，外面套上我们的样子。 */
export function Select<V extends string>(p: { label: string; value: V; options: [V, string][]; onChange: (v: V) => void }) {
  return (
    <span className="relative flex shrink-0 items-center">
      <select
        aria-label={p.label}
        value={p.value}
        onChange={(e) => p.onChange(e.target.value as V)}
        className="h-8 appearance-none rounded-btn border border-edge bg-field pr-[31px] pl-2.5 text-[13px] outline-none"
      >
        {p.options.map(([v, text]) => (
          <option key={v} value={v}>
            {text}
          </option>
        ))}
      </select>
      <ChevronDown size={13} className="pointer-events-none absolute right-2.5 text-icon" />
    </span>
  );
}

/** 两三个选项里选一个。 */
export function Segmented<V extends string>(p: {
  value: V;
  options: [V, string][];
  onChange: (v: V) => void;
  label: string;
  /** 每一项的大小 */
  item?: string;
}) {
  return (
    <div role="radiogroup" aria-label={p.label} className="flex shrink-0 gap-0.5 rounded-[9px] bg-track p-0.5">
      {p.options.map(([v, text]) => (
        <button
          key={v}
          type="button"
          role="radio"
          aria-checked={p.value === v}
          onClick={() => p.onChange(v)}
          className={cn(
            "h-[26px] rounded-[7px] px-3.5 text-xs whitespace-nowrap",
            p.value === v ? "bg-seg text-text shadow-[0_1px_2px_rgba(0,0,0,.12)]" : "text-sub hover:text-text",
            p.item,
          )}
        >
          {text}
        </button>
      ))}
    </div>
  );
}

const toneColor: Record<Tone, string> = { ok: "bg-ok", rest: "bg-rest", bad: "bg-bad", off: "bg-[#a1a1a6]" };

export function Dot({ tone, className }: { tone: Tone; className?: string }) {
  return <span aria-hidden className={cn("size-2 shrink-0 rounded-full", toneColor[tone], className)} />;
}

/** 颜色旁边一定有文字。 */
export function Status({ look, className }: { look: Look; className?: string }) {
  return (
    <span className={cn("flex min-w-0 items-center gap-2 text-[13px]", className)}>
      <Dot tone={look.tone} />
      <span className="truncate tabular-nums">{look.text}</span>
    </span>
  );
}

const expiryColor: Record<ExpiryTone, string> = { normal: "text-sub", soon: "text-warn", expired: "text-err" };

/** 有效期文字：快到期橙色加时钟，过期红色。 */
export function ExpiryText({ view, className, link }: { view: { text: string; tone: ExpiryTone }; className?: string; link?: boolean }) {
  return (
    <span className={cn("flex min-w-0 items-center gap-[5px] text-xs tabular-nums", expiryColor[view.tone], className)}>
      {view.tone !== "normal" && <Clock size={13} strokeWidth={1.8} className="shrink-0" />}
      {/* 横线直接加在文字上，Windows 上才显示得出来；多留 2px 免得被切掉 */}
      <span className={cn("truncate", link && "-mb-0.5 pb-0.5 underline decoration-icon underline-offset-3")}>{view.text}</span>
    </span>
  );
}

/** 绿色对勾加文字。 */
export function Found({ children }: { children: ReactNode }) {
  return (
    <span className="flex shrink-0 items-center gap-[5px] text-xs text-sub">
      <Check size={14} strokeWidth={2.4} className="text-ok" />
      {children}
    </span>
  );
}

/** 平台图标：彩色方块加首字。 */
export function Tile({ preset, name, size = 34 }: { preset: string; name: string; size?: 24 | 34 }) {
  const p = presets.find((x) => x.id === preset);
  return (
    <span
      aria-hidden
      className={cn("flex shrink-0 items-center justify-center text-white", size === 34 ? "size-[34px] rounded-[9px] text-base" : "size-6 rounded-md text-[11px]")}
      style={{ background: p?.color ?? "#475569" }}
    >
      {p?.mark ?? (Array.from(name.trim())[0] ?? "?").toUpperCase()}
    </span>
  );
}

export function Card({ className, ...p }: ComponentProps<"section">) {
  return <section className={cn("shrink-0 overflow-hidden rounded-card border border-edge bg-card", className)} {...p} />;
}

/** 卡片里的一行：左边小标签，中间内容，右边操作。 */
export function Line({ label, children, className }: { label: string; children: ReactNode; className?: string }) {
  return (
    <div className={cn("box-content flex min-h-12 items-center gap-3 border-t border-line px-4 first:border-0", className)}>
      <span className="w-[52px] shrink-0 text-[13px] text-sub">{label}</span>
      {children}
    </div>
  );
}

/** 从主页面点进去的那一层页面：标题和“关闭”。 */
export function SubPage({ title, onClose, children }: { title: string; onClose: () => void; children: ReactNode }) {
  const t = useT();
  return (
    <div className="flex min-h-0 flex-1 flex-col px-5 pb-4">
      <div className="flex h-10 shrink-0 items-center">
        <h2 className="flex-1 truncate text-base font-semibold">{title}</h2>
        <button type="button" className="py-2 pl-2 text-[13px] text-sub hover:text-text" onClick={onClose}>
          {t("close")}
        </button>
      </div>
      {children}
    </div>
  );
}

export const overlay = "fixed inset-0 z-40 bg-[rgba(20,22,28,.28)] dark:bg-black/50";

/** 删除、清空这类找不回来的操作，先问一句。 */
export function Confirm(p: { title: string; text: string; action: string; onYes: () => void; children: ReactNode }) {
  const t = useT();
  return (
    <AlertDialog.Root>
      <AlertDialog.Trigger asChild>{p.children}</AlertDialog.Trigger>
      <AlertDialog.Portal>
        <AlertDialog.Overlay className={cn(overlay, "z-50")} />
        <AlertDialog.Content className="fixed top-1/2 left-1/2 z-50 flex w-[320px] -translate-x-1/2 -translate-y-1/2 flex-col gap-2 rounded-card border border-edge bg-card p-5 outline-none">
          <AlertDialog.Title className="font-semibold break-words">{p.title}</AlertDialog.Title>
          <AlertDialog.Description className="text-[13px] text-sub">{p.text}</AlertDialog.Description>
          <div className="mt-2 flex justify-end gap-2.5">
            <AlertDialog.Cancel asChild>
              <Button>{t("cancel")}</Button>
            </AlertDialog.Cancel>
            <AlertDialog.Action asChild>
              <Button look="bad" onClick={p.onYes}>
                {p.action}
              </Button>
            </AlertDialog.Action>
          </div>
        </AlertDialog.Content>
      </AlertDialog.Portal>
    </AlertDialog.Root>
  );
}
