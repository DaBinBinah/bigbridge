import { Popover } from "radix-ui";
import { useState, type ReactNode } from "react";
import { useT } from "@/lib/store";
import { cn, Input } from "./ui";

/** 添加平台时选模型：点开后能搜索列表，列表里没有也能直接填，选了马上测试。 */
export function ModelPicker(p: { value: string; models: string[]; onPick: (v: string) => void; children: ReactNode }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [q, setQ] = useState("");
  const typed = q.trim();
  const list = p.models.filter((m) => m.toLowerCase().includes(typed.toLowerCase()));

  const toggle = (on: boolean) => {
    setOpen(on);
    setQ("");
  };
  const pick = (m: string) => {
    toggle(false);
    if (m && m !== p.value) p.onPick(m);
  };
  return (
    <Popover.Root open={open} onOpenChange={toggle}>
      <Popover.Trigger asChild>{p.children}</Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          align="end"
          sideOffset={6}
          collisionPadding={12}
          className="z-50 flex w-[340px] flex-col rounded-[10px] border border-edge bg-card p-2 shadow-[0_6px_20px_rgba(0,0,0,.14)] outline-none"
        >
          <Input
            autoFocus
            aria-label={t("modelPlaceholder")}
            placeholder={t("modelPlaceholder")}
            value={q}
            onChange={(e) => setQ(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && pick(list.length === 1 ? list[0] : typed)}
          />
          <div role="listbox" aria-label={t("model")} className="mt-1.5 max-h-[168px] overflow-y-auto">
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
          </div>
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}
