import { useState } from "react";
import { useT } from "@/lib/store";
import { Button, cn, Input } from "./ui";

/** 选模型：能从列表里挑，也能直接手填。 */
export function ModelPicker(p: {
  value: string;
  models: string[];
  onChange: (v: string) => void;
  /** 选好或填完时调用 */
  onDone?: (v: string) => void;
  onFetch: () => Promise<void>;
  canFetch: boolean;
}) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  // 刚点开时显示全部；开始打字才按内容筛选
  const [typed, setTyped] = useState(false);
  const q = typed ? p.value.trim().toLowerCase() : "";
  const list = p.models.filter((m) => m.toLowerCase().includes(q));

  const fetch = async () => {
    setBusy(true);
    await p.onFetch();
    setBusy(false);
    setTyped(false);
    setOpen(true);
  };
  const finish = (v: string) => {
    setOpen(false);
    setTyped(false);
    p.onDone?.(v.trim());
  };
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex gap-2">
        <Input
          aria-label={t("defaultModel")}
          placeholder={t("modelPlaceholder")}
          value={p.value}
          onFocus={() => setOpen(true)}
          onClick={() => setOpen(true)}
          onChange={(e) => {
            setTyped(true);
            setOpen(true);
            p.onChange(e.target.value);
          }}
          onBlur={() => finish(p.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") finish(p.value);
            if (e.key === "Escape" && open) {
              e.stopPropagation();
              setOpen(false);
            }
          }}
        />
        <Button disabled={!p.canFetch || busy} onClick={fetch}>
          {t(busy ? "fetching" : "fetchModels")}
        </Button>
      </div>
      {open && p.models.length > 0 && (
        <div role="listbox" className="max-h-[132px] overflow-y-auto rounded-btn border border-line py-1">
          {list.map((m) => (
            <button
              key={m}
              type="button"
              role="option"
              aria-selected={m === p.value}
              // 按下时就选，免得输入框先失去焦点把列表收起来
              onMouseDown={(e) => {
                e.preventDefault();
                p.onChange(m);
                finish(m);
              }}
              className={cn("block w-full truncate px-2.5 py-1 text-left hover:bg-hover", m === p.value && "text-main")}
            >
              {m}
            </button>
          ))}
          {!list.length && <div className="px-2.5 py-1 text-xs text-sub">{t("noMatch")}</div>}
        </div>
      )}
    </div>
  );
}
