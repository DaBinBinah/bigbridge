import { cva, type VariantProps } from "class-variance-authority";
import { clsx, type ClassValue } from "clsx";
import { AlertDialog, Switch as RSwitch } from "radix-ui";
import type { ComponentProps, ReactNode } from "react";
import { twMerge } from "tailwind-merge";
import presets from "@/config/platforms.json";
import type { Look, Tone } from "@/lib/status";
import { useT } from "@/lib/store";

export const cn = (...c: ClassValue[]) => twMerge(clsx(c));

const button = cva(
  "inline-flex shrink-0 items-center justify-center gap-1.5 rounded-btn whitespace-nowrap transition-colors disabled:opacity-45",
  {
    variants: {
      look: {
        main: "bg-main text-on-main hover:not-disabled:opacity-90",
        plain: "border border-line bg-card hover:not-disabled:bg-hover",
        text: "text-main hover:not-disabled:opacity-75",
        quiet: "text-sub hover:not-disabled:bg-hover hover:not-disabled:text-text",
        bad: "bg-bad text-white hover:not-disabled:opacity-90",
      },
      size: { md: "h-[30px] px-3", sm: "h-6 px-2 text-xs", icon: "size-7" },
    },
    defaultVariants: { look: "plain", size: "md" },
  },
);

export function Button({ look, size, className, ...p }: ComponentProps<"button"> & VariantProps<typeof button>) {
  return <button type="button" className={cn(button({ look, size }), className)} {...p} />;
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

const field =
  "w-full min-w-0 rounded-btn border border-line bg-card px-2.5 outline-none transition-colors focus:border-main disabled:opacity-60";

export function Input({ className, ...p }: ComponentProps<"input">) {
  return <input spellCheck={false} autoComplete="off" autoCapitalize="off" className={cn(field, "h-[30px]", className)} {...p} />;
}

export function Textarea({ className, ...p }: ComponentProps<"textarea">) {
  return (
    <textarea spellCheck={false} autoComplete="off" autoCapitalize="off" className={cn(field, "resize-none py-1.5 leading-5", className)} {...p} />
  );
}

export function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-baseline gap-2">
        <span>{label}</span>
        {hint && <span className="truncate text-xs text-sub">{hint}</span>}
      </div>
      {children}
    </div>
  );
}

/** 两三个选项里选一个。 */
export function Segmented<V extends string>(p: {
  value: V;
  options: { value: V; label: string; title?: string }[];
  onChange: (v: V) => void;
  label: string;
  /** tabs：顶部标签；pill：主页底部；small：设置里 */
  look: "tabs" | "pill" | "small";
}) {
  const box = {
    tabs: "h-[30px] w-[216px] rounded-[9px] bg-track p-0.5",
    pill: "h-7 w-[200px] rounded-full border border-line bg-card p-px",
    small: "h-[30px] rounded-[9px] bg-track p-0.5",
  }[p.look];
  const item = {
    tabs: "rounded-[7px] text-sub data-[on=true]:bg-seg data-[on=true]:text-text data-[on=true]:ring-1 data-[on=true]:ring-black/5",
    pill: "rounded-full text-xs text-sub data-[on=true]:bg-main-soft data-[on=true]:text-main",
    small: "rounded-[7px] px-3 text-sub data-[on=true]:bg-seg data-[on=true]:text-text data-[on=true]:ring-1 data-[on=true]:ring-black/5",
  }[p.look];
  return (
    <div role="radiogroup" aria-label={p.label} className={cn("flex shrink-0", box)}>
      {p.options.map((o) => (
        <button
          key={o.value}
          type="button"
          role="radio"
          aria-checked={p.value === o.value}
          data-on={p.value === o.value}
          title={o.title}
          onClick={() => p.onChange(o.value)}
          className={cn("h-full flex-1 whitespace-nowrap transition-colors", item)}
        >
          {o.label}
        </button>
      ))}
    </div>
  );
}

const toneColor: Record<Tone, string> = { ok: "bg-ok", rest: "bg-rest", bad: "bg-bad", off: "bg-[#A1A1A8]" };

export function Dot({ tone, className }: { tone: Tone; className?: string }) {
  return <span className={cn("size-2 shrink-0 rounded-full", toneColor[tone], className)} />;
}

/** 颜色旁边一定有文字。 */
export function Status({ look, className }: { look: Look; className?: string }) {
  return (
    <span className={cn("flex min-w-0 items-center gap-2 text-sub", className)}>
      <Dot tone={look.tone} />
      <span className="truncate tabular-nums">{look.text}</span>
    </span>
  );
}

/** 平台图标：彩色方块加首字。 */
export function Tile({ preset, name, size = 34 }: { preset: string; name: string; size?: number }) {
  const p = presets.find((x) => x.id === preset);
  return (
    <span
      aria-hidden
      className="flex shrink-0 items-center justify-center rounded-[9px] text-white dark:data-[dark=true]:ring-1 dark:data-[dark=true]:ring-white/20"
      data-dark={p?.color === "#1C1C1E"}
      style={{ width: size, height: size, background: p?.color ?? "#64748B", fontSize: size * 0.47 }}
    >
      {p?.mark ?? (Array.from(name.trim())[0] ?? "?").toUpperCase()}
    </span>
  );
}

export const overlay = "fixed inset-0 z-40 bg-black/25 dark:bg-black/45";

/** 删除、清空这类找不回来的操作，先问一句。 */
export function Confirm(p: { title: string; text: string; action: string; onYes: () => void; children: ReactNode }) {
  const t = useT();
  return (
    <AlertDialog.Root>
      <AlertDialog.Trigger asChild>{p.children}</AlertDialog.Trigger>
      <AlertDialog.Portal>
        <AlertDialog.Overlay className={cn(overlay, "z-50")} />
        <AlertDialog.Content className="fixed top-1/2 left-1/2 z-50 flex w-[320px] -translate-x-1/2 -translate-y-1/2 flex-col gap-2 rounded-card border border-line bg-card p-5 outline-none">
          <AlertDialog.Title className="font-medium break-words">{p.title}</AlertDialog.Title>
          <AlertDialog.Description className="text-sub">{p.text}</AlertDialog.Description>
          <div className="mt-2 flex justify-end gap-2">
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
