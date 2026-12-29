import { move } from "@dnd-kit/helpers";
import { DragDropProvider } from "@dnd-kit/react";
import { useSortable } from "@dnd-kit/react/sortable";
import { Check, ChevronRight, GripVertical, Plus } from "lucide-react";
import { useEffect, useState } from "react";
import { PlatformDrawer } from "@/components/PlatformDrawer";
import { Tag, TagButton } from "@/components/Tag";
import { Button, Card, cn, Dot, ExpiryText, Segmented, Status, Switch, Tile } from "@/components/ui";
import { api } from "@/lib/api";
import { host, howLong, platformExpiry, platformLook, type Tone } from "@/lib/status";
import { run, useBackInTime, useData, useLang, useNow, useT } from "@/lib/store";
import { canUse, chosen, ranks, soonKey, usingWhy } from "@/lib/ways";
import type { Page, Platform, Strategy } from "@/lib/types";

export function Home({ go, openPort }: { go: (p: Page) => void; openPort: () => void }) {
  const t = useT();
  const d = useData();
  const [openId, setOpenId] = useState<number | null>(null);
  const opened = d.platforms.find((p) => p.id === openId);
  useBackInTime();
  const now = useNow(d.platforms.some((p) => p.restUntil || p.keys.some((k) => k.cooldownUntil)));
  return (
    <div className="flex min-h-0 flex-1 flex-col px-5 pb-4">
      <Now now={now} go={go} openPort={openPort} />
      <Notice />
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

/** 最上面的卡片：正在用哪把，下面一行选 Key 怎么用。出问题时说清楚，按钮就是解决办法。 */
function Now({ now, go, openPort }: { now: number; go: (p: Page) => void; openPort: () => void }) {
  const t = useT();
  const d = useData();
  const { status, current, stopped } = d;
  const way = d.settings.strategy;
  const setWay = (to: Strategy) => void run(() => api.setStrategy(to));
  let look: [Tone, string, string];
  let button: [string, () => void] = [t("connectApps"), () => go("connect")];
  if (status.error) {
    look = ["bad", t("errorTitle"), status.error];
    button = [t("goSettings"), openPort];
  } else if (!status.running) {
    look = ["off", t("pausedTitle"), t("pausedSub")];
    button = [t("start"), () => void run(api.start)];
  } else if (stopped) {
    const left = (stopped.until ?? 0) - now;
    look = ["bad", t(`stop_${stopped.reason}`, { name: stopped.name }), left > 0 ? t("stopBack", { t: howLong(left, t) }) : t("stopWhy")];
    button = [t("toRotate"), () => setWay("rotate")];
  } else if (current) look = ["ok", t("usingNow", { name: `${current.platform} · ${current.keyLabel}` }), usingWhy(d, now, t)];
  else look = ["rest", t("noneTitle"), t("noneSub")];
  const oneKey = d.platforms.flatMap((p) => p.keys).length < 2;
  return (
    <Card>
      <div className="flex items-center gap-3 px-4 py-3">
        <Dot tone={look[0]} />
        <div className="min-w-0 flex-1">
          <div className="truncate">{look[1]}</div>
          <div className="mt-0.5 text-xs text-sub">{look[2]}</div>
        </div>
        <Button look="main" size="lg" onClick={button[1]}>
          {button[0]}
        </Button>
      </div>
      <div className="flex h-[47px] items-center gap-2.5 border-t border-line px-4">
        <span className="shrink-0">{t("howToUse")}</span>
        <span className="min-w-0 flex-1 truncate text-xs text-sub">{t(oneKey ? "wayOneKey" : `way_${way}`)}</span>
        <Segmented
          label={t("howToUse")}
          value={way}
          onChange={setWay}
          item="min-w-[78px] px-2.5 text-[13px]"
          options={[
            ["rotate", t("rotate")],
            ["drain", t("drain")],
            ["one", t("one")],
          ]}
        />
      </div>
    </Card>
  );
}

/** 软件自己改了用法时说一声，点“知道了”就不再出现。 */
function Notice() {
  const t = useT();
  const n = useData().notice;
  if (!n) return null;
  return (
    <div role="status" className="mt-3 flex shrink-0 items-center gap-3 rounded-[10px] bg-main-soft py-1 pr-2 pl-4 text-[13px]">
      <span className="min-w-0 flex-1 py-1">{t(`notice_${n.kind}`, { name: n.name, way: t(n.strategy) })}</span>
      <Button look="text" size="tiny" className="py-1" onClick={() => run(api.dismissNotice)}>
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

  const save = (next: number[]) => {
    setOrder(next);
    // 没保存成功就退回原来的顺序
    void run(() => api.reorder(next)).then((ok) => ok || setOrder(order));
  };
  // 编号跟着界面上的顺序走，松手马上就变
  const nth = ranks(order.flatMap((id) => platforms.find((p) => p.id === id) ?? []), now);

  return (
    <DragDropProvider
      onDragEnd={(e) => {
        if (e.canceled) return;
        const next = move(order, e);
        if (next.join() !== order.join()) save(next);
      }}
    >
      <ul className="min-h-0 overflow-y-auto rounded-card border border-edge bg-card">
        {order.map((id, i) => {
          const p = platforms.find((x) => x.id === id);
          return p && <Row key={id} p={p} index={i} n={nth.get(id)} now={now} onOpen={() => onOpen(id)} onTop={() => save([id, ...order.filter((x) => x !== id)])} />;
        })}
      </ul>
    </DragDropProvider>
  );
}

/** 平台名字旁边：轮流用标快到期的，用完再换标第几个，单独用选哪个。 */
function Mark({ p, n, now, onTop }: { p: Platform; n?: number; now: number; onTop: () => void }) {
  const t = useT();
  const d = useData();
  if (d.platforms.length < 2) return null;
  const way = d.settings.strategy;
  if (way === "one") {
    const on = chosen(d)?.id === p.id;
    if (!on && !canUse(p, now)) return null;
    return on ? (
      <Tag look="main">
        <Check size={12} strokeWidth={2.4} />
        {t("onlyThis")}
      </Tag>
    ) : (
      <TagButton aria-label={t("useThisOf", { name: p.name })} onClick={() => void run(() => api.useOnly({ platform: p.id }))}>
        {t("useThis")}
      </TagButton>
    );
  }
  const using = p.keys.find((k) => k.id === d.current?.keyId);
  if (way === "rotate") return using && soonKey(using, now) ? <Tag look="soon">{t("soonFirst")}</Tag> : null;
  if (!n) return null;
  return (
    <>
      <Tag look={using ? "main" : "quiet"}>{t("nth", { n })}</Tag>
      {/* 已经在用它时不用再排 */}
      {n > 1 && !using && p.keys.some((k) => soonKey(k, now)) && (
        <TagButton blue aria-label={t("toTopOf", { name: p.name })} onClick={onTop}>
          {t("toTop")}
        </TagButton>
      )}
    </>
  );
}

function Row({ p, index, n, now, onOpen, onTop }: { p: Platform; index: number; n?: number; now: number; onOpen: () => void; onTop: () => void }) {
  const t = useT();
  const lang = useLang();
  const { ref, handleRef, isDragging } = useSortable({ id: p.id, index });
  const warn = !p.model ? t("noModel") : p.lastError === "model_missing" ? t("checkModel") : "";
  const expiry = platformExpiry(p, now, t, lang);
  return (
    <li
      ref={ref}
      onClick={onOpen}
      className={cn("box-content flex h-[66px] items-center gap-3 border-t border-line bg-card pr-3.5 transition-colors first:border-0 hover:bg-hover", isDragging && "bg-hover opacity-90")}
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
        <span className="flex items-center gap-2">
          <span className="truncate">{p.name}</span>
          <Mark p={p} n={n} now={now} onTop={onTop} />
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
