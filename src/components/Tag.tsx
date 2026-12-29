import { Check } from "lucide-react";
import type { ComponentProps } from "react";
import { cn } from "./ui";

const base = "flex shrink-0 items-center gap-1 rounded-[5px] border px-1.5 text-xs leading-4 whitespace-nowrap";
const looks = {
  main: "border-transparent bg-main-soft text-link",
  soon: "border-transparent bg-warn-soft text-warn",
  quiet: "border-transparent bg-quiet text-sub",
};

/** 平台名字旁边的小标签，只看不点。 */
export function Tag({ look, className, ...p }: ComponentProps<"span"> & { look: keyof typeof looks }) {
  return <span className={cn(base, looks[look], className)} {...p} />;
}

/** 名字旁边的小按钮。on 是已经选中，蓝底带勾。点它不会顺带打开整行。 */
export function TagButton({ on, blue, onClick, children, ...p }: Omit<ComponentProps<"button">, "onClick"> & { on?: boolean; blue?: boolean; onClick: () => void }) {
  return (
    <button
      type="button"
      aria-pressed={on}
      onClick={(e) => {
        e.stopPropagation();
        onClick();
      }}
      className={cn(base, on ? looks.main : blue ? "border-link/50 bg-card text-link hover:bg-main-soft" : "border-edge bg-card text-sub hover:border-link/50 hover:text-link")}
      {...p}
    >
      {on && <Check size={12} strokeWidth={2.4} />}
      {children}
    </button>
  );
}
