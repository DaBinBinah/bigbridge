import { ChevronLeft, X } from "lucide-react";
import { Dialog } from "radix-ui";
import { useState } from "react";
import { toast } from "sonner";
import presets from "@/config/platforms.json";
import { api } from "@/lib/api";
import { host } from "@/lib/status";
import { run, useData, useT } from "@/lib/store";
import type { Platform } from "@/lib/types";
import { ModelPicker } from "./ModelPicker";
import { Button, Field, Input, overlay, Segmented, Textarea, Tile } from "./ui";

interface Choice {
  id: string;
  name: string;
  url: string;
}

export function AddPlatform({ onClose, onOpen }: { onClose: () => void; onOpen: (id: number) => void }) {
  const t = useT();
  const { platforms, settings } = useData();
  const [picked, setPicked] = useState<Choice | null>(null);
  const label = (p: (typeof presets)[number]) => (settings.language === "en" && p.nameEn) || p.name;

  return (
    <Dialog.Root open onOpenChange={(o) => !o && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className={overlay} />
        <Dialog.Content
          aria-describedby={undefined}
          className="fixed top-1/2 left-1/2 z-40 flex max-h-[calc(100vh-40px)] w-[520px] -translate-x-1/2 -translate-y-1/2 flex-col rounded-card border border-line bg-card outline-none"
        >
          <header className="flex h-12 shrink-0 items-center gap-1.5 border-b border-line pr-3 pl-4">
            {picked && (
              <Button look="quiet" size="icon" className="-ml-2" aria-label={t("back")} onClick={() => setPicked(null)}>
                <ChevronLeft size={18} />
              </Button>
            )}
            <Dialog.Title className="flex-1 truncate font-medium">{picked ? picked.name || t("custom") : t("pickPlatform")}</Dialog.Title>
            <Dialog.Close asChild>
              <Button look="quiet" size="icon" aria-label={t("close")}>
                <X size={16} />
              </Button>
            </Dialog.Close>
          </header>
          {picked ? (
            <Form key={picked.id} choice={picked} onClose={onClose} />
          ) : (
            <div className="grid grid-cols-2 gap-2 overflow-y-auto p-4">
              {presets.map((p) => {
                const have: Platform | undefined = platforms.find((x) => x.preset === p.id);
                return (
                  <Item
                    key={p.id}
                    preset={p.id}
                    name={label(p)}
                    sub={have ? t("added") : host(p.url)}
                    // 已经加过的，直接打开它继续加 Key
                    onClick={() => (have ? onOpen(have.id) : setPicked({ id: p.id, name: label(p), url: p.url }))}
                  />
                );
              })}
              <Item preset="" name={t("custom")} mark="+" sub={t("customSub")} onClick={() => setPicked({ id: "", name: "", url: "" })} />
            </div>
          )}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function Item(p: { preset: string; name: string; mark?: string; sub: string; onClick: () => void }) {
  return (
    <button
      type="button"
      onClick={p.onClick}
      className="flex h-14 min-w-0 items-center gap-3 rounded-[10px] border border-line px-3 text-left transition-colors hover:bg-hover"
    >
      <Tile preset={p.preset} name={p.mark ?? p.name} size={30} />
      <span className="min-w-0">
        <span className="block truncate">{p.name}</span>
        <span className="block truncate text-xs text-sub">{p.sub}</span>
      </span>
    </button>
  );
}

function Form({ choice, onClose }: { choice: Choice; onClose: () => void }) {
  const t = useT();
  const custom = !choice.id;
  const [name, setName] = useState(choice.name);
  const [apiUrl, setApiUrl] = useState(choice.url);
  const [format, setFormat] = useState<"openai" | "claude">("openai");
  const [keys, setKeys] = useState("");
  const [model, setModel] = useState("");
  const [models, setModels] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const ready = name.trim() && apiUrl.trim() && keys.trim() && model.trim();

  const fetchModels = async () => {
    try {
      const list = await api.fetchModels({ apiUrl, format, key: keys });
      setModels(list);
      toast.success(t("gotModels", { n: list.length }));
    } catch (e) {
      toast.error(String(e));
    }
  };
  const submit = async () => {
    setBusy(true);
    const ok = await run(() => api.addPlatform({ preset: choice.id, name, apiUrl, format, keys, model: model.trim(), models }));
    setBusy(false);
    if (ok) onClose();
  };
  return (
    <>
      <div className="flex flex-col gap-4 overflow-y-auto p-4">
        {custom && (
          <>
            <Field label={t("name")}>
              <Input autoFocus aria-label={t("name")} placeholder={t("namePlaceholder")} value={name} onChange={(e) => setName(e.target.value)} />
            </Field>
            <Field label={t("url")}>
              <Input aria-label={t("url")} placeholder="https://api.example.com/v1" value={apiUrl} onChange={(e) => setApiUrl(e.target.value)} />
            </Field>
            <Field label={t("format")} hint={format === "claude" ? t("claudeNote") : undefined}>
              <div>
                <Segmented
                  look="small"
                  label={t("format")}
                  value={format}
                  onChange={setFormat}
                  options={[
                    { value: "openai", label: "OpenAI" },
                    { value: "claude", label: "Claude" },
                  ]}
                />
              </div>
            </Field>
          </>
        )}
        <Field label={t("keysLabel")}>
          <Textarea
            autoFocus={!custom}
            rows={3}
            aria-label={t("keysLabel")}
            placeholder={t("keysPlaceholder")}
            value={keys}
            onChange={(e) => setKeys(e.target.value)}
          />
        </Field>
        <Field label={t("defaultModel")} hint={t("defaultModelHint")}>
          <ModelPicker value={model} models={models} onChange={setModel} onFetch={fetchModels} canFetch={!!keys.trim() && !!apiUrl.trim()} />
        </Field>
      </div>
      <footer className="flex shrink-0 justify-end gap-2 border-t border-line px-4 py-3">
        <Button onClick={onClose}>{t("cancel")}</Button>
        <Button look="main" disabled={!ready || busy} onClick={submit}>
          {t("add")}
        </Button>
      </footer>
    </>
  );
}
