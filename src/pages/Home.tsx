import { move } from "@dnd-kit/helpers";
import { DragDropProvider } from "@dnd-kit/react";
import { useSortable } from "@dnd-kit/react/sortable";
import { ChevronRight, GripVertical, Plus } from "lucide-react";
import { useEffect, useState } from "react";
import logo from "@/assets/logo.svg";
import { AddPlatform } from "@/components/AddPlatform";
import { PlatformDrawer } from "@/components/PlatformDrawer";
import { Button, cn, Segmented, Status, Switch, Tile } from "@/components/ui";
import { api } from "@/lib/api";
import { host, platformLook } from "@/lib/status";
import { run, useData, useNow, useT } from "@/lib/store";
import type { Platform } from "@/lib/types";

export function Home({ goSettings }: { goSettings: () => void }) {
  const t = useT();
  const d = useData();
  const [adding, setAdding] = useState(false);
  const [openId, setOpenId] = useState<number | null>(null);
  const opened = d.platforms.find((p) => p.id === openId);
  const now = useNow(d.platforms.some((p) => p.restUntil || p.keys.some((k) => k.cooldownUntil)));

  return (
    <>
      {d.platforms.length === 0 ? (
        <div className="flex flex-1 flex-col items-center justify-center gap-4 pb-14">
          <img src={logo} alt="" className="size-20" />
          <p className="text-lg">{t("emptyTitle")}</p>
          <Button look="main" onClick={() => setAdding(true)}>
            {t("addPlatform")}
          </Button>
        </div>
      ) : (
        <div className="flex min-h-0 flex-1 flex-col px-5">
          <AddressCard goSettings={goSettings} />
          {/* 平台少时卡片跟着变短，多了在卡片里滚动 */}
          <div className="mt-3.5 min-h-0 flex-1">
            <List platforms={d.platforms} now={now} onOpen={setOpenId} />
          </div>
          <div className="flex h-14 shrink-0 items-center justify-between pl-1.5">
            <button type="button" className="-ml-0.5 flex items-center gap-1 text-main hover:opacity-75" onClick={() => setAdding(true)}>
              <Plus size={15} strokeWidth={1.8} />
              {t("addPlatform")}
            </button>
            <Segmented
              look="pill"
              label={`${t("rotate")} / ${t("drain")}`}
              value={d.settings.strategy}
              onChange={(strategy) => run(() => api.saveSettings({ strategy }))}
              options={[
                { value: "rotate", label: t("rotate"), title: t("rotateHint") },
                { value: "drain", label: t("drain"), title: t("drainHint") },
              ]}
            />
          </div>
          <p className="flex h-[42px] shrink-0 items-start pt-1 pl-1.5 text-xs text-sub tabular-nums">
            {t("today", { a: d.today.requests, b: d.today.switches })}
          </p>
        </div>
      )}
      {adding && (
        <AddPlatform
          onClose={() => setAdding(false)}
          onOpen={(id) => {
            setAdding(false);
            setOpenId(id);
          }}
        />
      )}
      {opened && <PlatformDrawer p={opened} now={now} onClose={() => setOpenId(null)} />}
    </>
  );
}

function AddressCard({ goSettings }: { goSettings: () => void }) {
  const t = useT();
  const { address, current, status } = useData();
  const cell = "flex min-w-0 flex-col justify-center";
  if (status.error) {
    return (
      <div className="flex h-[58px] shrink-0 items-center gap-3 rounded-card border border-line bg-card pr-4 pl-[18px]">
        <p className="line-clamp-2 flex-1 text-bad">{status.error}</p>
        <Button look="main" onClick={goSettings}>
          {t("goSettings")}
        </Button>
      </div>
    );
  }
  return (
    <div className="flex h-[58px] shrink-0 items-stretch rounded-card border border-line bg-card pr-4 pl-[17px]">
      <div className={cn(cell, "w-[272px]")}>
        <span className="text-xs text-sub">{t("address")}</span>
        <span className="mt-0.5 truncate select-text">{address}</span>
      </div>
      <div className={cn(cell, "w-[90px]")}>
        <span className="text-xs text-sub">{t("modelName")}</span>
        <span className="mt-0.5 select-text">auto</span>
      </div>
      <div className={cn(cell, "flex-1 pr-3")}>
        <span className="text-xs text-sub">{t("using")}</span>
        <span className="mt-0.5 truncate">{current ? `${current.platform} · ${current.keyLabel}` : t("noneUsable")}</span>
      </div>
      <Button look="main" className="self-center px-[9px]" onClick={() => run(api.copyAddress, t("copied"))}>
        {t("copyAddress")}
      </Button>
    </div>
  );
}

function List({ platforms, now, onOpen }: { platforms: Platform[]; now: number; onOpen: (id: number) => void }) {
  // 拖动时先在界面上动，松手后再保存
  const [order, setOrder] = useState(platforms.map((p) => p.id));
  const saved = platforms.map((p) => p.id).join();
  useEffect(() => setOrder(saved.split(",").map(Number)), [saved]);

  return (
    <DragDropProvider
      onDragEnd={(e) => {
        if (e.canceled) return;
        const next = move(order, e);
        if (next.join() === order.join()) return;
        setOrder(next);
        // 没保存成功就退回原来的顺序
        void run(() => api.reorder(next)).then((ok) => ok || setOrder(order));
      }}
    >
      <ul className="max-h-full overflow-y-auto rounded-card border border-line bg-card">
        {order.map((id, i) => {
          const p = platforms.find((x) => x.id === id);
          return p && <Row key={id} p={p} index={i} now={now} onOpen={() => onOpen(id)} />;
        })}
      </ul>
    </DragDropProvider>
  );
}

function Row({ p, index, now, onOpen }: { p: Platform; index: number; now: number; onOpen: () => void }) {
  const t = useT();
  const { ref, handleRef, isDragging } = useSortable({ id: p.id, index });
  const warn = !p.model ? t("noModel") : p.lastError === "model_missing" ? t("checkModel") : "";
  return (
    <li
      ref={ref}
      onClick={onOpen}
      className={cn(
        "flex h-[70px] items-center border-b border-line bg-card pr-[9px] transition-colors last:border-0 hover:bg-hover",
        isDragging && "bg-hover opacity-90",
      )}
    >
      <button
        ref={handleRef}
        type="button"
        aria-label={t("dragHint")}
        title={t("dragHint")}
        onClick={(e) => e.stopPropagation()}
        className="flex h-full w-[31px] shrink-0 cursor-grab items-center justify-center text-sub/45"
      >
        <GripVertical size={16} />
      </button>
      <Tile preset={p.preset} name={p.name} />
      <span className="ml-3.5 w-[320px] shrink pr-3">
        <span className="block truncate">{p.name}</span>
        {/* 域名太长时只截域名，几把 Key 和提醒一直看得到 */}
        <span className="mt-0.5 flex text-xs whitespace-pre text-sub" title={host(p.apiUrl)}>
          <span className="truncate">{host(p.apiUrl)}</span>
          <span className="shrink-0"> · {t("keyCount", { n: p.keys.length })}</span>
          {warn && <span className="shrink-0 text-[#B45309] dark:text-rest"> · {warn}</span>}
        </span>
      </span>
      <Status look={platformLook(p, now, t)} className="flex-1 shrink-0 basis-[180px] pl-2" />
      <span className="flex items-center" onClick={(e) => e.stopPropagation()}>
        <Switch
          aria-label={t("togglePlatform", { name: p.name })}
          checked={p.enabled}
          onCheckedChange={(enabled) => run(() => api.updatePlatform(p.id, { enabled }))}
        />
      </span>
      <button type="button" aria-label={t("openPlatform", { name: p.name })} className="ml-2 text-sub/70">
        <ChevronRight size={18} />
      </button>
    </li>
  );
}
