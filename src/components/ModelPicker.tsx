import { ChevronDown } from "lucide-react";
import { Popover } from "radix-ui";
import { useState, type ReactNode } from "react";
import { useT } from "@/lib/store";
import { Button, cn, Input } from "./ui";

/** 选模型：点开后能搜索列表，列表里没有也能直接填。 */
export function ModelPicker(p: {
  value: string;
  models: string[];
  onPick: (v: string) => void;
  /** 有这个就显示“刷新列表”；列表是空的，打开时自动拉一次 */
  onFetch?: () => Promise<unknown>;
  /** 不传就用默认的样子：一个像输入框的按钮 */
  children?: ReactNode;
}) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [q, setQ] = useState("");
  const [busy, setBusy] = useState(false);
  const typed = q.trim();
  const list = p.models.filter((m) => m.toLowerCase().includes(typed.toLowerCase()));

  const load = async () => {
    setBusy(true);
    await p.onFetch?.();
    setBusy(false);
  };
  const toggle = (on: boolean) => {
    setOpen(on);
    setQ("");
    if (on && !p.models.length && p.onFetch) void load();
  };
  const pick = (m: string) => {
    toggle(false);
    if (m && m !== p.value) p.onPick(m);
  };
  return (
    <Popover.Root open={open} onOpenChange={toggle}>
      <Popover.Trigger asChild>
        {p.children ?? (
          <button type="button" aria-label={t("defaultModel")} className="flex h-9 items-center gap-2 rounded-[10px] border border-edge bg-card px-3 text-left text-[13px]">
            <span className={cn("min-w-0 flex-1 truncate", !p.value && "text-sub")}>{p.value || t("noModel")}</span>
            <ChevronDown size={14} className="shrink-0 text-icon" />
          </button>
        )}
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          align="end"
          sideOffset={6}
          collisionPadding={12}
          className="z-50 flex w-[340px] flex-col rounded-[10px] border border-edge bg-card p-2 shadow-[0_6px_20px_rgba(0,0,0,.14)] outline-none"
        >
          <div className="flex gap-2">
            <Input
              autoFocus
              aria-label={t("modelPlaceholder")}
              placeholder={t("modelPlaceholder")}
              value={q}
              onChange={(e) => setQ(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && pick(list.length === 1 ? list[0] : typed)}
            />
            {p.onFetch && (
              <Button size="sm" look="text" className="px-1" disabled={busy} onClick={load}>
                {t(busy ? "fetching" : "fetchModels")}
              </Button>
            )}
          </div>
          <div role="listbox" aria-label={t("defaultModel")} className="mt-1.5 max-h-[168px] overflow-y-auto">
            {list.map((m) => (
              <button
                key={m}
                type="button"
                role="option"
                aria-selected={m === p.value}
                onClick={() => pick(m)}
                className={cn("block w-full truncate rounded-md px-2 py-1.5 text-left text-[13px] hover:bg-field", m === p.value && "text-link")}
              >
                {m}
              </button>
            ))}
            {typed && !p.models.includes(typed) && (
              <button type="button" onClick={() => pick(typed)} className="block w-full truncate rounded-md px-2 py-1.5 text-left text-[13px] text-link hover:bg-field">
                {t("useTyped", { m: typed })}
              </button>
            )}
            {!typed && !list.length && <p className="px-2 py-1.5 text-xs text-sub">{t(busy ? "fetching" : "noModels")}</p>}
          </div>
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}
