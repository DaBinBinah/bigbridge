import { api } from "@/lib/api";
import { canUseKey } from "@/lib/status";
import { run, useData, useT } from "@/lib/store";
import type { KeyView, Platform } from "@/lib/types";
import { cn } from "./ui";

/** “先用这个”。指定后变成“先用”标签，再点一下取消。主页上平时不显示，鼠标移上去才出来。 */
export function PinButton({ p, k, now, row }: { p: Platform; k?: KeyView; now: number; row?: boolean }) {
  const t = useT();
  const { pinned } = useData();
  const inside = p.keys.find((x) => x.id === pinned?.key);
  // 主页的一行代表整个平台：指定的是它的某把 Key 时也显示标签
  const on = k ? pinned?.key === k.id : pinned?.platform === p.id || (!!row && !!inside);
  const usable = p.enabled && (k ? canUseKey(k, now) : p.keys.some((x) => canUseKey(x, now)));
  if (!on && !usable) return null;
  const name = k ? k.label : p.name;
  return (
    <button
      type="button"
      aria-pressed={on}
      aria-label={t(on ? "unpinOf" : "pinOf", { name })}
      title={on ? (row && inside ? t("unpinKeyHint", { name: inside.label }) : t("unpinHint")) : t("pinHint")}
      onClick={(e) => {
        e.stopPropagation();
        void run(() => api.pinFirst(on ? null : k ? { key: k.id } : { platform: p.id }));
      }}
      className={cn(
        "shrink-0 rounded-[5px] px-1.5 py-px text-xs leading-4 whitespace-nowrap text-link",
        on ? "bg-main-soft hover:opacity-75" : "bg-transparent hover:bg-main-soft",
        row && !on && "opacity-0 group-hover:opacity-100 focus-visible:opacity-100",
      )}
    >
      {t(on ? "pinned" : "pin")}
    </button>
  );
}
