import { X } from "lucide-react";
import { Dialog } from "radix-ui";
import { Fragment, useState } from "react";
import { toast } from "sonner";
import { api } from "@/lib/api";
import { expiryView, fromText, saveText, type Validity } from "@/lib/expiry";
import { pickKeys } from "@/lib/flow";
import { reasonText } from "@/lib/i18n";
import { parsePaste } from "@/lib/parse";
import { canUseKey, host, howLong, keyExpired, keyLook, restLeft } from "@/lib/status";
import { run, useData, useLang, useT } from "@/lib/store";
import type { KeyView, Platform } from "@/lib/types";
import { ExpiryEditor } from "./ExpiryEditor";
import { TrashIcon } from "./icons";
import { Models } from "./Models";
import { TagButton } from "./Tag";
import { Button, Card, Confirm, ExpiryText, Input, overlay, Status, Switch, Textarea, Tile } from "./ui";

/** 右侧抽屉：一个平台的 Key 和模型。 */
export function PlatformDrawer({ p, now, onClose }: { p: Platform; now: number; onClose: () => void }) {
  const t = useT();
  const [adding, setAdding] = useState(false);
  const url = p.apiUrl.replace(/#$/, "");
  return (
    <Dialog.Root open onOpenChange={(o) => !o && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className={overlay} />
        <Dialog.Content
          aria-describedby={undefined}
          onOpenAutoFocus={(e) => e.preventDefault()}
          // 点底部提示里的“撤销”不算点到外面
          onInteractOutside={(e) => (e.target as Element).closest?.("[data-sonner-toaster]") && e.preventDefault()}
          className="fixed inset-y-0 right-0 z-40 flex w-[424px] flex-col gap-3.5 overflow-y-scroll bg-bg pr-2.5 pl-[18px] py-4 shadow-[-8px_0_24px_rgba(0,0,0,.14)] outline-none"
        >
          <header className="flex shrink-0 items-center gap-3">
            <Tile preset={p.preset} name={p.name} />
            <div className="min-w-0 flex-1">
              <Dialog.Title className="truncate text-[15px] font-semibold">{p.name}</Dialog.Title>
              <div className="line-clamp-2 text-xs wrap-anywhere text-sub" title={url}>
                {/* 太长时在 / 和 . 后面换行 */}
                {url.match(/[^/.]*[/.]*/g)?.map((x, i) => (
                  <Fragment key={i}>
                    {x}
                    <wbr />
                  </Fragment>
                ))}
              </div>
            </div>
            <Switch aria-label={t("togglePlatform", { name: p.name })} checked={p.enabled} onCheckedChange={(enabled) => run(() => api.updatePlatform(p.id, { enabled }))} />
            <Dialog.Close aria-label={t("close")} className="py-2 pl-1.5 text-sub hover:text-text">
              <X size={17} strokeWidth={1.8} />
            </Dialog.Close>
          </header>

          <div className="flex shrink-0 flex-col gap-1.5">
            <div className="flex items-center justify-between">
              <h3 className="text-xs text-sub">{t("keysOf", { n: p.keys.length })}</h3>
              <button type="button" aria-expanded={adding} className="text-xs text-link hover:opacity-75" onClick={() => setAdding(!adding)}>
                {t(adding ? "collapse" : "moreKeys")}
              </button>
            </div>
            {p.keys.length ? (
              <Card>
                <ul>
                  {p.keys.map((k) => (
                    <KeyRow key={k.id} p={p} k={k} now={now} />
                  ))}
                </ul>
              </Card>
            ) : (
              <p className="text-[13px] text-sub">{t("noKeys")}</p>
            )}
            {adding && <MoreKeys p={p} onDone={() => setAdding(false)} />}
          </div>

          <Models p={p} />

          <div className="flex-1" />
          <Confirm
            title={t("delPlatformTitle", { name: p.name })}
            text={t("delPlatformText", { n: p.keys.length })}
            action={t("del")}
            onYes={() => {
              onClose();
              void run(() => api.deletePlatform(p.id));
            }}
          >
            <button type="button" className="shrink-0 self-start py-1.5 text-[13px] text-err hover:opacity-75">
              {t("delPlatform")}
            </button>
          </Confirm>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function KeyRow({ p, k, now }: { p: Platform; k: KeyView; now: number }) {
  const t = useT();
  const lang = useLang();
  const { current, only: chosen, settings } = useData();
  const using = current?.keyId === k.id;
  const only = chosen?.key === k.id;
  const [testing, setTesting] = useState(false);
  const [label, setLabel] = useState<string | null>(null);
  const [editing, setEditing] = useState<"" | "date" | "swap">("");
  const [detail, setDetail] = useState(false);
  const [whyRest, setWhyRest] = useState(false);
  const gone = keyExpired(k, now);
  const dead = k.status === "invalid";
  const left = restLeft(k, now);
  const expiry = fromText(k.expiry);
  // 需要用户做点什么时多一行说明；正在休息的不用管，点“休息中”才说原因
  const why = !k.enabled ? "" : gone ? t("goneWhy") : dead ? t("deadWhy") : left && whyRest ? t("restWhy", { why: reasonText(t, k.reason), t: howLong(left, t) }) : "";

  const tell = (code: string) => {
    if (code === "ok") toast.success(t("testOk", { name: k.label }));
    else toast.error(t("testFail", { name: k.label, why: reasonText(t, code) }));
  };
  const test = async () => {
    setTesting(true);
    await run(async () => tell(await api.testKey(k.id)));
    setTesting(false);
  };
  const saveLabel = () => {
    const v = label?.trim();
    setLabel(null);
    if (v && v !== k.label) void run(() => api.updateKey(k.id, { label: v }));
  };
  const saveExpiry = async (v: Validity) => {
    setTesting(true);
    await run(async () => {
      const code = await api.setExpiry(k.id, saveText(v));
      if (code) tell(code);
      else toast.success(t("saved"));
    });
    setTesting(false);
  };
  const status = <Status look={keyLook(k, now, t, using)} className="shrink-0 gap-1.5 text-xs text-sub" />;
  return (
    <li className="flex flex-col gap-2 border-t border-line px-3 py-2.5 first:border-0">
      <div className="flex items-center gap-2.5">
        <div className="min-w-0 flex-1">
          <div className="flex items-baseline gap-2">
            {label === null ? (
              <button type="button" title={t("renameKey")} className="min-w-0 truncate hover:text-link" onClick={() => setLabel(k.label)}>
                {k.label}
              </button>
            ) : (
              <Input
                autoFocus
                maxLength={20}
                aria-label={t("renameKey")}
                className="h-[22px] w-24 px-1.5"
                value={label}
                onChange={(e) => setLabel(e.target.value)}
                onBlur={saveLabel}
                onKeyDown={(e) => {
                  if (e.key === "Enter") saveLabel();
                  if (e.key === "Escape") {
                    e.stopPropagation();
                    setLabel(null);
                  }
                }}
              />
            )}
            <span className="shrink-0 font-mono text-xs text-sub">{k.masked}</span>
            {(only || (settings.strategy === "one" && p.enabled && p.keys.length > 1 && canUseKey(k, now))) && (
              <TagButton on={only} aria-label={t("onlyKeyOf", { name: k.label })} title={t(only ? "onlyKeyOff" : "onlyKeyHint")} onClick={() => void run(() => api.useOnly(only ? { platform: p.id } : { key: k.id }))}>
                {t("onlyKey")}
              </TagButton>
            )}
          </div>
          <div className="mt-[3px] flex items-center gap-2.5">
            {left && !gone && !dead && k.enabled ? (
              <button type="button" aria-expanded={whyRest} title={t("restWhy", { why: reasonText(t, k.reason), t: howLong(left, t) })} className="shrink-0 hover:opacity-75" onClick={() => setWhyRest(!whyRest)}>
                {status}
              </button>
            ) : (
              status
            )}
            <button
              type="button"
              aria-label={t("editExpiry", { name: k.label })}
              aria-expanded={editing === "date"}
              onClick={() => setEditing(editing === "date" ? "" : "date")}
              className="min-w-0 hover:opacity-75"
            >
              <ExpiryText link view={expiryView(expiry, new Date(now), lang)} />
            </button>
          </div>
        </div>
        <Button look="text" size="tiny" disabled={testing} onClick={test}>
          {t(testing ? "testing" : "test")}
        </Button>
        <Switch aria-label={t("toggleKey", { name: k.label })} checked={k.enabled} onCheckedChange={(enabled) => run(() => api.updateKey(k.id, { enabled }))} />
        <Confirm title={t("delKeyTitle", { name: k.label })} text={t("delKeyText")} action={t("del")} onYes={() => run(() => api.deleteKey(k.id))}>
          <button type="button" aria-label={t("deleteKey", { name: k.label })} className="px-0.5 py-1.5 text-icon hover:text-err">
            <TrashIcon size={15} />
          </button>
        </Confirm>
      </div>
      {why && (
        <div className="flex items-center gap-2.5 text-xs text-sub">
          <span className="min-w-0 flex-1">
            {why}
            {k.lastError && !gone && (
              <button type="button" className="ml-2 text-link hover:opacity-75" onClick={() => setDetail(!detail)}>
                {t(detail ? "hideDetail" : "detail")}
              </button>
            )}
          </span>
          {(gone || dead) && (
            <button type="button" className="shrink-0 text-link hover:opacity-75" onClick={() => setEditing(editing === "swap" ? "" : "swap")}>
              {t("swap")}
            </button>
          )}
        </div>
      )}
      {why && detail && !gone && <p className="text-xs break-words text-sub select-text">{k.lastError}</p>}
      {editing === "swap" && <Swap id={k.id} onDone={() => setEditing("")} />}
      {editing === "date" && <ExpiryEditor compact value={expiry} onChange={saveExpiry} />}
    </li>
  );
}

function Swap({ id, onDone }: { id: number; onDone: () => void }) {
  const t = useT();
  const [text, setText] = useState("");
  const save = async () => {
    const k = pickKeys(text)[0];
    if (!k) return void toast.error(t("keyNotFound"));
    if (await run(() => api.replaceKey(id, { key: k.key, expiry: saveText(k.expiry), ok: false }), t("saved"))) onDone();
  };
  return (
    <div className="flex gap-2">
      <Input autoFocus type="password" aria-label={t("swapPlaceholder")} placeholder={t("swapPlaceholder")} value={text} onChange={(e) => setText(e.target.value)} onKeyDown={(e) => e.key === "Enter" && void save()} />
      <Button size="sm" look="main" disabled={!text.trim()} onClick={save}>
        {t("save")}
      </Button>
    </div>
  );
}

function MoreKeys({ p, onDone }: { p: Platform; onDone: () => void }) {
  const t = useT();
  const [text, setText] = useState("");
  const add = () => {
    // 内容里写了别的网站的网址，就不能把它的 Key 加到这个平台
    const other = /https?:/i.test(text) && parsePaste(text).find((f) => f.url && host(f.url) !== host(p.apiUrl));
    if (other) return void toast.error(t("otherSite", { host: host(other.url) }), { duration: 5000 });
    const keys = pickKeys(text);
    if (!keys.length) return void toast.error(t("keyNotFound"));
    void run(async () => {
      const [a, b] = await api.addKeys(p.id, keys.map((k) => ({ key: k.key, expiry: saveText(k.expiry), ok: false })));
      onDone();
      if (!a) toast.info(t("allDup"));
      else toast.success(t(b ? "addedKeysDup" : "addedKeys", { a, b }));
    });
  };
  return (
    <div className="flex shrink-0 flex-col gap-1.5">
      <Textarea autoFocus aria-label={t("moreKeys")} className="h-[62px] bg-card pt-[9px]" placeholder={t("moreKeysPlaceholder")} value={text} onChange={(e) => setText(e.target.value)} />
      <Button look="main" className="self-end" disabled={!text.trim()} onClick={add}>
        {t("add")}
      </Button>
    </div>
  );
}
