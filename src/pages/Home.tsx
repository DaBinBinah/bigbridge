import { move } from "@dnd-kit/helpers";
import { DragDropProvider } from "@dnd-kit/react";
import { useSortable } from "@dnd-kit/react/sortable";
import { ChevronRight, GripVertical, Plus } from "lucide-react";
import { useEffect, useState } from "react";
import { PinButton } from "@/components/PinButton";
import { PlatformDrawer } from "@/components/PlatformDrawer";
import { Button, Card, cn, Dot, ExpiryText, Status, Switch, Tile } from "@/components/ui";
import { api } from "@/lib/api";
import { canUseKey, host, platformExpiry, platformLook, type Tone } from "@/lib/status";
import { run, useData, useLang, useNow, useT } from "@/lib/store";
import type { Page, Platform } from "@/lib/types";

export function Home({ go, openPort }: { go: (p: Page) => void; openPort: () => void }) {
  const t = useT();
  const d = useData();
  const [openId, setOpenId] = useState<number | null>(null);
  const opened = d.platforms.find((p) => p.id === openId);
  const now = useNow(d.platforms.some((p) => p.restUntil || p.keys.some((k) => k.cooldownUntil)));
  return (
    <div className="flex min-h-0 flex-1 flex-col px-5 pb-4">
      <Now go={go} openPort={openPort} />
      <PinLost />
      {/* 平台少时卡片跟着变短，多了在卡片里滚动 */}
      <div className="mt-3 flex min-h-0 flex-col">
        <List platforms={d.platforms} now={now} onOpen={setOpenId} />
      </div>
      <div className="flex h-[52px] shrink-0 items-center justify-between">
        <button type="button" className="flex items-center gap-1.5 text-link hover:opacity-80" onClick={() => go("add")}>
          <Plus size={15} strokeWidth={1.8} />
          {t("addPlatform")}
        </button>
        <span className="text-xs text-sub tabular-nums">{t("today", { a: d.today.requests, b: d.today.switches })}</span>
      </div>
      {opened && <PlatformDrawer p={opened} now={now} onClose={() => setOpenId(null)} />}
    </div>
  );
}

/** 最上面的状态卡：正在用哪把。出问题时说清楚，按钮就是解决办法。 */
function Now({ go, openPort }: { go: (p: Page) => void; openPort: () => void }) {
  const t = useT();
  const { status, current, platforms } = useData();
  const alone = platforms.flatMap((p) => (p.enabled ? p.keys.filter((k) => canUseKey(k, Date.now())) : [])).length < 2;
  let look: [Tone, string, string];
  let button: [string, () => void] = [t("connectApps"), () => go("connect")];
  if (status.error) {
    look = ["bad", t("errorTitle"), status.error];
    button = [t("goSettings"), openPort];
  } else if (!status.running) {
    look = ["off", t("pausedTitle"), t("pausedSub")];
    button = [t("start"), () => void run(api.start)];
  } else if (current) look = ["ok", t("usingNow", { name: `${current.platform} · ${current.keyLabel}` }), t(alone ? "usingOnly" : "usingSub")];
  else look = ["rest", t("noneTitle"), t("noneSub")];
  return (
    <Card className="flex items-center gap-3 px-4 py-3">
      <Dot tone={look[0]} />
      <div className="min-w-0 flex-1">
        <div className="truncate">{look[1]}</div>
        <div className="mt-0.5 text-xs text-sub">{look[2]}</div>
      </div>
      <Button look="main" size="lg" onClick={button[1]}>
        {button[0]}
      </Button>
    </Card>
  );
}

/** “先用”被自动取消时说一声，点“知道了”就不再出现。 */
function PinLost() {
  const t = useT();
  const lost = useData().pinLost;
  if (!lost) return null;
  return (
    <div role="status" className="mt-3 flex shrink-0 items-center gap-3 rounded-[10px] bg-main-soft py-1 pr-2 pl-4 text-[13px]">
      <span className="min-w-0 flex-1 py-1">{t(`lost_${lost.reason}`, { name: lost.name })}</span>
      <Button look="text" size="tiny" className="py-1" onClick={() => run(api.dismissPinLost)}>
        {t("allKnown")}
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
      <ul className="min-h-0 overflow-y-auto rounded-card border border-edge bg-card">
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
  const lang = useLang();
  const { ref, handleRef, isDragging } = useSortable({ id: p.id, index });
  const warn = !p.model ? t("noModel") : p.lastError === "model_missing" ? t("checkModel") : "";
  const expiry = platformExpiry(p, now, t, lang);
  return (
    <li
      ref={ref}
      onClick={onOpen}
      className={cn("group box-content flex h-[66px] items-center gap-3 border-t border-line bg-card pr-3.5 transition-colors first:border-0 hover:bg-hover", isDragging && "bg-hover opacity-90")}
    >
      <button
        ref={handleRef}
        type="button"
        aria-label={t("dragHint")}
        title={t("dragHint")}
        onClick={(e) => e.stopPropagation()}
        className="-mr-3 flex h-full w-8 shrink-0 cursor-grab items-center justify-center text-icon"
      >
        <GripVertical size={12} />
      </button>
      <Tile preset={p.preset} name={p.name} />
      <span className="min-w-0 flex-1">
        <span className="flex items-center gap-1.5">
          <span className="truncate">{p.name}</span>
          <PinButton row p={p} now={now} />
        </span>
        {/* 网址对大多数人没用，点进去再看 */}
        <span className="mt-0.5 block truncate text-xs text-sub" title={host(p.apiUrl)}>
          {t("keyCount", { n: p.keys.length })}
          {warn && <span className="text-warn"> · {warn}</span>}
        </span>
      </span>
      <span className="w-[216px] shrink-0">
        <Status look={platformLook(p, now, t)} />
        {expiry && <ExpiryText view={expiry} className="mt-[3px] ml-4" />}
      </span>
      <span className="flex items-center" onClick={(e) => e.stopPropagation()}>
        <Switch
          aria-label={t("togglePlatform", { name: p.name })}
          checked={p.enabled}
          onCheckedChange={(enabled) => run(() => api.updatePlatform(p.id, { enabled }))}
        />
      </span>
      <button type="button" aria-label={t("openPlatform", { name: p.name })} className="px-0.5 py-2 text-icon">
        <ChevronRight size={15} strokeWidth={1.8} />
      </button>
    </li>
  );
}
