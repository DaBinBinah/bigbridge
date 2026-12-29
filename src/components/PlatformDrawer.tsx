import { Trash2, X } from "lucide-react";
import { Dialog } from "radix-ui";
import { useState } from "react";
import { toast } from "sonner";
import { api } from "@/lib/api";
import { reasonText } from "@/lib/i18n";
import { keyLook } from "@/lib/status";
import { run, useT } from "@/lib/store";
import type { KeyView, Platform } from "@/lib/types";
import { ModelPicker } from "./ModelPicker";
import { Button, Confirm, Field, Input, overlay, Status, Switch, Textarea, Tile } from "./ui";

/** 右侧抽屉：一个平台的 Key、默认模型和地址。 */
export function PlatformDrawer({ p, now, onClose }: { p: Platform; now: number; onClose: () => void }) {
  const t = useT();
  return (
    <Dialog.Root open onOpenChange={(o) => !o && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className={overlay} />
        <Dialog.Content
          aria-describedby={undefined}
          onOpenAutoFocus={(e) => e.preventDefault()}
          className="fixed inset-y-0 right-0 z-40 flex w-[388px] flex-col border-l border-line bg-card outline-none"
        >
          <header className="flex h-14 shrink-0 items-center gap-3 border-b border-line pr-3 pl-4">
            <Tile preset={p.preset} name={p.name} size={28} />
            <Dialog.Title className="flex-1 truncate font-medium">{p.name}</Dialog.Title>
            <Dialog.Close asChild>
              <Button look="quiet" size="icon" aria-label={t("close")}>
                <X size={16} />
              </Button>
            </Dialog.Close>
          </header>
          <div className="flex flex-1 flex-col gap-5 overflow-y-auto p-4">
            <Field label={t("keyList")}>
              {p.keys.length ? (
                <ul className="rounded-[10px] border border-line">
                  {p.keys.map((k) => (
                    <KeyRow key={k.id} k={k} now={now} />
                  ))}
                </ul>
              ) : (
                <p className="text-sub">{t("noKeys")}</p>
              )}
            </Field>
            <AddKeys id={p.id} />
            <Model key={`m${p.model}`} p={p} />
            <Address key={p.apiUrl} p={p} />
            <Confirm
              title={t("delPlatformTitle", { name: p.name })}
              text={t("delPlatformText", { n: p.keys.length })}
              action={t("del")}
              onYes={() => {
                onClose();
                void run(() => api.deletePlatform(p.id));
              }}
            >
              <button type="button" className="self-start text-bad hover:opacity-75">
                {t("delPlatform")}
              </button>
            </Confirm>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function KeyRow({ k, now }: { k: KeyView; now: number }) {
  const t = useT();
  const [testing, setTesting] = useState(false);
  const [label, setLabel] = useState<string | null>(null);
  const [replacing, setReplacing] = useState<string | null>(null);
  const bad = k.status === "invalid";

  const test = async () => {
    setTesting(true);
    await run(async () => {
      const code = await api.testKey(k.id);
      if (code === "ok") toast.success(t("testOk", { name: k.label }));
      else toast.error(t("testFail", { name: k.label, why: reasonText(t, code) }));
    });
    setTesting(false);
  };
  const saveLabel = () => {
    const v = label?.trim();
    setLabel(null);
    if (v && v !== k.label) void run(() => api.updateKey(k.id, { label: v }));
  };
  const replace = async () => {
    if (await run(() => api.replaceKey(k.id, replacing!), t("saved"))) setReplacing(null);
  };
  return (
    <li className="flex flex-col gap-1.5 border-b border-line px-3 py-2.5 last:border-0">
      <div className="flex items-center gap-2">
        {label === null ? (
          <button type="button" title={t("rename")} className="min-w-0 truncate rounded hover:text-main" onClick={() => setLabel(k.label)}>
            {k.label}
          </button>
        ) : (
          <Input
            autoFocus
            maxLength={20}
            aria-label={t("rename")}
            className="h-6 w-28 px-1.5"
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
        <span className="flex-1" />
        <Switch
          aria-label={k.label}
          className="scale-90"
          checked={k.enabled}
          onCheckedChange={(enabled) => run(() => api.updateKey(k.id, { enabled }))}
        />
      </div>
      <div className="flex h-6 items-center gap-1">
        <Status look={keyLook(k, now, t)} className="flex-1 text-xs" />
        {bad && (
          <Button look="text" size="sm" onClick={() => setReplacing(replacing === null ? "" : null)}>
            {t("replace")}
          </Button>
        )}
        <Button look="text" size="sm" disabled={testing} onClick={test}>
          {t(testing ? "testing" : bad ? "retest" : "test")}
        </Button>
        <Confirm title={t("delKeyTitle", { name: k.label })} text={t("delKeyText")} action={t("del")} onYes={() => run(() => api.deleteKey(k.id))}>
          <Button look="quiet" size="sm" className="-mr-1 px-1.5" aria-label={t("del")}>
            <Trash2 size={14} />
          </Button>
        </Confirm>
      </div>
      {k.lastError && k.enabled && (bad || (k.cooldownUntil ?? 0) > now) && (
        <p className="line-clamp-2 text-xs break-words text-sub" title={k.lastError}>
          {k.lastError}
        </p>
      )}
      {replacing !== null && (
        <div className="flex gap-2">
          <Input
            autoFocus
            type="password"
            aria-label={t("newKey")}
            placeholder={t("newKey")}
            value={replacing}
            onChange={(e) => setReplacing(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && replacing.trim() && void replace()}
          />
          <Button look="main" disabled={!replacing.trim()} onClick={replace}>
            {t("save")}
          </Button>
        </div>
      )}
    </li>
  );
}

function AddKeys({ id }: { id: number }) {
  const t = useT();
  const [text, setText] = useState("");
  const add = () =>
    run(async () => {
      const [a, b] = await api.addKeys(id, text);
      setText("");
      if (!a) toast.info(t("allDup"));
      else toast.success(t(b ? "addedKeysDup" : "addedKeys", { a, b }));
    });
  return (
    <Field label={t("addKeys")}>
      <div className="flex items-end gap-2">
        <Textarea rows={2} aria-label={t("addKeys")} placeholder={t("keysPlaceholder")} value={text} onChange={(e) => setText(e.target.value)} />
        <Button look="main" disabled={!text.trim()} onClick={add}>
          {t("add")}
        </Button>
      </div>
    </Field>
  );
}

function Model({ p }: { p: Platform }) {
  const t = useT();
  const [model, setModel] = useState(p.model);
  const save = (v: string) => {
    if (!v) setModel(p.model);
    else if (v !== p.model) void run(() => api.updatePlatform(p.id, { model: v }), t("saved"));
  };
  return (
    <Field label={t("defaultModel")} hint={t("defaultModelHint")}>
      <ModelPicker
        value={model}
        models={p.models}
        onChange={setModel}
        onDone={save}
        canFetch={p.keys.length > 0}
        onFetch={async () => void (await run(() => api.fetchModels({ platformId: p.id })))}
      />
      {p.lastError === "model_missing" && <p className="text-xs text-bad">{t("checkModel")}</p>}
    </Field>
  );
}

function Address({ p }: { p: Platform }) {
  const t = useT();
  const [url, setUrl] = useState(p.apiUrl);
  const save = async () => {
    if (!(await run(() => api.updatePlatform(p.id, { apiUrl: url }), t("saved")))) setUrl(p.apiUrl);
  };
  return (
    <Field label={t("url")} hint={p.format === "claude" ? t("claudeNote") : undefined}>
      <div className="flex gap-2">
        <Input aria-label={t("url")} value={url} onChange={(e) => setUrl(e.target.value)} />
        {url.trim() !== p.apiUrl && (
          <Button look="main" onClick={save}>
            {t("save")}
          </Button>
        )}
      </div>
    </Field>
  );
}
