import { useEffect, useRef, useState } from "react";
import { toast } from "sonner";
import { api, type AddedModel } from "@/lib/api";
import { reasonText } from "@/lib/i18n";
import { refresh, run, useT } from "@/lib/store";
import type { Model, Platform } from "@/lib/types";
import { TrashIcon } from "./icons";
import { Button, Card, cn, Input, Textarea } from "./ui";

/** 这么多个以内全部显示，再多就先显示前几个 */
const FEW = 5;
const FIRST = 4;
const MOST = 20;

/** 平台自己说给不出列表；别的都是这次没拿到 */
const NONE = ["empty", "model_missing", "bad_request", "forbidden"];

/** 一段文字里的模型名：换行、逗号、顿号、空格都能隔开。 */
export const splitModels = (text: string) => [...new Set(text.split(/[\s,，、]+/).map((s) => s.replace(/^["'`]+|["'`]+$/g, "")).filter(Boolean))];

const quote = (l: string[]) => l.join("”、“");

/** 平台详情里的模型列表：点一行就换默认，也能手动加。 */
export function Models({ p }: { p: Platform }) {
  const t = useT();
  const id = p.id;
  const [loading, setLoading] = useState(true);
  const [testing, setTesting] = useState("");
  // 展开全部时记住当时排第一的，换默认后行的位置不会跳
  const [top, setTop] = useState<string | null>(null);
  const [q, setQ] = useState("");
  const [byHand, setByHand] = useState(false);
  const [fresh, setFresh] = useState<string[]>([]);

  useEffect(() => {
    let here = true;
    void (async () => {
      // 离上次不到 24 小时不会真的去拉；没拿到也不打扰用户
      await api.fetchModels(id, false).catch(() => null);
      await refresh();
      if (here) setLoading(false);
      await api.checkModel(id).catch(() => {});
      await refresh();
    })();
    return () => void (here = false);
  }, [id]);

  const again = async () => {
    setLoading(true);
    await run(async () => {
      const why = await api.fetchModels(id, true);
      if (!why) toast.success(t("modelsGot"));
      else if (NONE.includes(why)) toast.info(t("modelsNone"));
      else toast.error(t("modelsFailed", { why: reasonText(t, why) }));
    });
    setLoading(false);
  };

  const pick = async (m: Model) => {
    const old = p.model;
    if (m.name === old || testing) return;
    if (m.untested) setTesting(m.name);
    await run(async () => {
      const r = await api.setDefaultModel(id, m.name);
      if (r === "missing") toast.error(t("modelGone", { m: m.name }));
      else if (r === "unsure") toast.info(t("modelNotSwitched", { m: m.name }));
      else {
        toast.success(t("switched", { m: m.name }), {
          duration: 6000,
          action: old ? { label: t("undo"), onClick: () => void run(() => api.setDefaultModel(id, old)) } : undefined,
        });
      }
    });
    setTesting("");
  };

  const many = p.models.length > FEW;
  const all = many && top !== null;
  const first = all ? top : p.model;
  const sorted = many ? [...p.models.filter((m) => m.name === first), ...p.models.filter((m) => m.name !== first)] : p.models;
  const shown = all ? sorted.filter((m) => m.name.toLowerCase().includes(q.trim().toLowerCase())) : many ? sorted.slice(0, FIRST) : sorted;
  // 平台给不出列表，只能手动加，就不用多点一下
  const mustAdd = !p.listed && !loading;
  return (
    <div className="flex shrink-0 flex-col gap-1.5">
      <div className="flex items-center justify-between">
        <h3 className="text-xs text-sub">{t("modelsOf", { n: p.models.length })}</h3>
        <button type="button" disabled={loading} onClick={again} className="text-xs text-link hover:not-disabled:opacity-75 disabled:opacity-45">
          {t(loading ? "fetching" : "refetch")}
        </button>
      </div>
      <Card>
        {all && (
          <div className="flex items-center gap-2 border-b border-line p-2">
            <Input autoFocus aria-label={t("searchModels")} placeholder={t("searchModels")} value={q} onChange={(e) => setQ(e.target.value)} />
            <Button look="text" size="tiny" onClick={() => setTop(null)}>
              {t("collapse")}
            </Button>
          </div>
        )}
        <div role="radiogroup" aria-label={t("model")}>
          {shown.map((m) => (
            <Row key={m.name} m={m} on={m.name === p.model} fresh={fresh.includes(m.name)} testing={testing === m.name} onPick={() => pick(m)} onRemove={() => run(() => api.removeModel(id, m.name))} />
          ))}
        </div>
        {!shown.length && <p className="px-3 py-2.5 text-[13px] text-sub">{t(all ? "noMatch" : "noModelsYet")}</p>}
        {many && !all && (
          <button
            type="button"
            className="block h-9 w-full border-t border-line text-[13px] text-link hover:bg-hover"
            onClick={() => {
              setQ("");
              setTop(p.model);
            }}
          >
            {t("showAll", { n: p.models.length })}
          </button>
        )}
      </Card>
      <div className="flex items-start justify-between gap-3 text-xs">
        <p className="text-sub">
          {t("modelHint")}
          {p.format === "claude" && ` ${t("claudeNote")}`}
        </p>
        {!mustAdd && (
          <button type="button" aria-expanded={byHand} className="shrink-0 text-link hover:opacity-75" onClick={() => setByHand(!byHand)}>
            {t(byHand ? "collapse" : "addByHand")}
          </button>
        )}
      </div>
      {(mustAdd || byHand) && <ByHand id={id} noList={mustAdd} onAdded={(names) => setFresh((f) => [...f, ...names])} />}
    </div>
  );
}

function Row({ m, on, fresh, testing, onPick, onRemove }: { m: Model; on: boolean; fresh: boolean; testing: boolean; onPick: () => void; onRemove: () => void }) {
  const t = useT();
  return (
    <div className="flex items-center border-t border-line pr-3 first:border-0 hover:bg-hover">
      <button type="button" role="radio" aria-checked={on} onClick={onPick} className="flex min-h-9 min-w-0 flex-1 items-center gap-2.5 py-1.5 pl-3 text-left text-[13px]">
        <span aria-hidden className={cn("flex size-4 shrink-0 items-center justify-center rounded-full border", on ? "border-main" : "border-icon")}>
          {on && <span className="size-2 rounded-full bg-main" />}
        </span>
        <span className="min-w-0 flex-1 truncate" title={m.name}>
          {m.name}
        </span>
      </button>
      <span className="flex shrink-0 items-center gap-2 pl-2 text-xs">
        {testing ? (
          <span className="text-sub">{t("testing")}</span>
        ) : on ? (
          <span className="rounded-[5px] bg-main-soft px-2 py-0.5 text-link">{t("isDefault")}</span>
        ) : m.untested ? (
          <span className="text-sub">{t("untested")}</span>
        ) : (
          fresh && <span className="text-[#15803d] dark:text-[#4ade80]">{t("justAdded")}</span>
        )}
        {m.manual && (
          <button
            type="button"
            aria-label={t("removeModel", { m: m.name })}
            title={on ? t("removeDefault") : t("removeModel", { m: m.name })}
            disabled={on}
            onClick={onRemove}
            className="py-1 text-icon hover:not-disabled:text-err disabled:opacity-45"
          >
            <TrashIcon size={14} />
          </button>
        )}
      </span>
    </div>
  );
}

/** 手动加：每个名字先测一下，通过才进列表。 */
function ByHand({ id, noList, onAdded }: { id: number; noList: boolean; onAdded: (names: string[]) => void }) {
  const t = useT();
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<AddedModel[]>([]);
  const box = useRef<HTMLTextAreaElement>(null);
  // 用户自己点开的，直接能粘贴；平台没列表自动展开的，不抢焦点
  useEffect(() => void (noList || box.current?.focus()), []);
  const of = (r: AddedModel["result"]) => result.filter((x) => x.result === r).map((x) => x.name);
  const missing = of("missing");

  const add = async () => {
    const names = splitModels(text);
    if (names.length > MOST) return void toast.error(t("tooManyModels"));
    setBusy(true);
    setResult([]);
    await run(async () => {
      const r = await api.addModels(id, names);
      setResult(r);
      onAdded(r.filter((x) => x.result === "ok").map((x) => x.name));
      // 没加上的留在框里，方便改
      setText(r.filter((x) => x.result === "missing").map((x) => x.name).join("\n"));
    });
    setBusy(false);
  };
  return (
    <div className="mt-1.5 flex flex-col gap-1.5">
      <label htmlFor="add-models" className="text-xs text-sub">
        {t(noList ? "pasteModelsNoList" : "pasteModels")}
      </label>
      <Textarea
        ref={box}
        id="add-models"
        className={cn("h-[62px] bg-card pt-[9px]", missing.length && "border-err focus:border-err")}
        aria-invalid={missing.length > 0}
        value={text}
        onChange={(e) => {
          setText(e.target.value);
          setResult([]);
        }}
      />
      <div className="flex items-start gap-3">
        <div role="status" className="min-w-0 flex-1 pt-1.5 text-xs break-words">
          {missing.length > 0 && <p className="text-err">{t("modelMissing", { m: quote(missing) })}</p>}
          {of("unsure").length > 0 && <p className="text-warn">{t("modelUnsure", { m: quote(of("unsure")) })}</p>}
          {of("known").length > 0 && <p className="text-sub">{t("modelKnown", { m: quote(of("known")) })}</p>}
        </div>
        <Button look="main" disabled={busy || !text.trim()} onClick={add}>
          {t(busy ? "testing" : "testAndAdd")}
        </Button>
      </div>
    </div>
  );
}

/** 默认模型被自动换掉时，在窗口底部说一次。 */
export function useModelNotes(platforms: Platform[]) {
  const t = useT();
  const told = useRef(new Set<number>());
  useEffect(() => {
    // 窗口没在看时先不说，等用户回来
    if (document.visibilityState === "hidden") return;
    for (const p of platforms) {
      if (!p.modelNote) told.current.delete(p.id);
      else if (!told.current.has(p.id)) {
        told.current.add(p.id);
        const seen = () => void run(() => api.dismissModelNote(p.id));
        const { gone, now } = p.modelNote;
        toast.warning(t(now ? "noteSwapped" : "noteEmpty", { name: p.name, gone, now }), {
          duration: 15_000,
          action: { label: t("allKnown"), onClick: seen },
          onDismiss: seen,
          onAutoClose: seen,
        });
      }
    }
  }, [platforms, t]);
}
