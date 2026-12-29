import { useEffect, useState, type ReactNode } from "react";
import { toast } from "sonner";
import logo from "@/assets/logo.svg";
import { ExpiryEditor } from "@/components/ExpiryEditor";
import { ModelPicker } from "@/components/ModelPicker";
import { Button, Card, cn, Dot, Found, Input, Line, SubPage, Textarea, Tile } from "@/components/ui";
import { answer, missing, recognize, rename, reset, save, setExpiry, setModel, test, trust, useFlow, type Draft, type DraftKey } from "@/lib/flow";
import { failText } from "@/lib/i18n";
import { maskKey } from "@/lib/parse";
import { seconds, type Tone } from "@/lib/status";
import { useData, useT } from "@/lib/store";

/** 添加平台。first：软件里还没有平台，粘贴框直接放在主页上。 */
export function Add({ first, onClose, onSaved }: { first: boolean; onClose: () => void; onSaved: (first: boolean) => void }) {
  const t = useT();
  const { step, items } = useFlow();
  const close = () => {
    reset();
    onClose();
  };
  if (step === "ask") return <Ask onClose={close} />;
  if (step === "parsed") return <Parsed onClose={close} onSaved={() => onSaved(first)} />;
  if (!first) {
    return (
      <SubPage title={t("addPlatform")} onClose={close}>
        <PasteBox tall />
      </SubPage>
    );
  }
  return (
    <div className="flex min-h-0 flex-1 flex-col justify-center gap-4 px-5 pb-4" key={items.length}>
      <div className="flex flex-col items-center gap-1.5">
        <img src={logo} alt="" className="size-[68px]" />
        <h2 className="mt-1 text-lg font-semibold">{t("welcome")}</h2>
        <p className="text-[13px] text-sub">{t("welcomeSub")}</p>
      </div>
      <PasteBox />
    </div>
  );
}

const Oops = ({ className }: { className?: string }) => {
  const t = useT();
  const error = useFlow((s) => s.error);
  return error ? (
    <p role="alert" className={cn("text-xs text-warn", className)}>
      {t(error)}
    </p>
  ) : null;
};

function PasteBox({ tall }: { tall?: boolean }) {
  const t = useT();
  const saved = useFlow((s) => s.text);
  const error = useFlow((s) => s.error);
  const [text, setText] = useState(saved);
  return (
    <Card className="px-4 pt-3.5 pb-3">
      <label htmlFor="paste" className="block font-semibold">
        {t("pasteLabel")}
      </label>
      <p className="mt-[3px] mb-2.5 text-xs text-sub">{t("pasteHint")}</p>
      <Textarea
        id="paste"
        autoFocus
        className={tall ? "h-[190px]" : "h-[76px]"}
        placeholder={t("pasteExample")}
        value={text}
        onChange={(e) => setText(e.target.value)}
        onPaste={(e) => {
          const box = e.currentTarget;
          // 等粘贴的字进了输入框再认
          setTimeout(() => void recognize(box.value));
        }}
      />
      <div className="mt-2.5 flex items-center justify-between gap-3">
        {error ? <Oops /> : <span className="text-xs text-sub">{t("pasteLocal")}</span>}
        <Button look="main" size="lg" className="min-w-[104px]" onClick={() => recognize(text)}>
          {t("pasteGo")}
        </Button>
      </div>
    </Card>
  );
}

function Ask({ onClose }: { onClose: () => void }) {
  const t = useT();
  const d = useFlow((s) => s.items).find(missing);
  const [text, setText] = useState("");
  // 刚补齐，马上翻到下一页
  if (!d) return null;
  const lack = missing(d);
  const go = async (v: string) => {
    await answer(v);
    setText("");
  };
  return (
    <SubPage title={t("almost")} onClose={onClose}>
      <Card>
        {lack === "url" ? (
          d.keys.map((k) => (
            <Line key={k.key} label="Key">
              <span className="min-w-0 flex-1 font-mono text-[13px]">{maskKey(k.key)}</span>
              <Found>{t("recognized")}</Found>
            </Line>
          ))
        ) : (
          <Line label={t("url")}>
            <span className="min-w-0 flex-1 truncate font-mono text-[13px]">{d.apiUrl}</span>
            <Found>{t("recognized")}</Found>
          </Line>
        )}
        <div className="px-4 pt-3.5 pb-4">
          <label htmlFor="ask" className="block font-semibold">
            {t(lack === "url" ? "askUrl" : "askKey")}
          </label>
          <p className="mt-[3px] mb-2.5 text-xs text-sub">{t(lack === "url" ? "askUrlHint" : "askKeyHint")}</p>
          <div className="flex gap-2.5">
            <Input
              id="ask"
              autoFocus
              className="h-9 flex-1 px-3"
              placeholder={lack === "url" ? "https://" : "sk-"}
              value={text}
              onChange={(e) => setText(e.target.value)}
              onKeyDown={(e) => e.key === "Enter" && void go(text)}
              onPaste={(e) => {
                e.preventDefault();
                void go(text + e.clipboardData.getData("text"));
              }}
            />
            <Button look="main" size="lg" className="h-9" onClick={() => go(text)}>
              {t("askGo")}
            </Button>
          </div>
          <Oops className="mt-2.5" />
        </div>
      </Card>
    </SubPage>
  );
}

function Parsed({ onClose, onSaved }: { onClose: () => void; onSaved: () => void }) {
  const t = useT();
  const { items, busy } = useFlow();
  const mine = items.flatMap((d) => (d.insecure ? [] : d.keys.filter((k) => !k.known)));
  const nothing = items.every((d) => d.keys.every((k) => k.known));
  const testing = mine.some((k) => k.test.state === "testing" || k.test.state === "wait");
  const failed = mine.some((k) => k.test.state === "fail");
  const passed = mine.some((k) => k.test.state === "ok");

  const done = async () => {
    try {
      const n = await save();
      toast.success(t("addedPlatforms", { n }));
      onSaved();
    } catch (e) {
      toast.error(String(e));
    }
  };
  const again = () => items.forEach((d) => void test(d.id));
  return (
    <SubPage title={items.length > 1 ? t("parsedMany", { n: items.length }) : t("parsedTitle")} onClose={onClose}>
      <div className="-mx-5 flex min-h-0 flex-col gap-3 overflow-y-scroll pr-3 pl-5">
        {items.map((d) => (
          <Item key={d.id} d={d} />
        ))}
      </div>
      <div className="mt-4 flex shrink-0 justify-end gap-2.5">
        {nothing ? (
          <Button look="main" size="lg" onClick={onClose}>
            {t("allKnown")}
          </Button>
        ) : (
          <>
            <Button size="lg" onClick={() => reset(true)}>
              {t("repaste")}
            </Button>
            {failed && !testing && passed && (
              <Button size="lg" onClick={again}>
                {t("retry")}
              </Button>
            )}
            {failed && !testing && !passed ? (
              <>
                <Button size="lg" disabled={busy} onClick={done}>
                  {t("saveFirst")}
                </Button>
                <Button look="main" size="lg" onClick={again}>
                  {t("retry")}
                </Button>
              </>
            ) : (
              <Button look="main" size="lg" disabled={busy || testing || !mine.length} onClick={done}>
                {t("saveUse")}
              </Button>
            )}
          </>
        )}
      </div>
      <div className="flex-1" />
      <p className="shrink-0 pt-3 text-xs text-sub">{t("manyHint")}</p>
    </SubPage>
  );
}

/** 顶上那张卡：测试得怎么样，下一步做什么。 */
function Result({ d }: { d: Draft }) {
  const t = useT();
  const [detail, setDetail] = useState(false);
  const keys = d.keys.filter((k) => !k.known);
  const ok = keys.filter((k) => k.test.state === "ok");
  const bad = keys.find((k) => k.test.state === "fail");
  let look: [Tone, string, string];
  let action: ReactNode;
  if (!keys.length) look = ["off", t("known"), t("knownSub", { name: d.keys[0].known! })];
  else if (d.insecure) {
    look = ["rest", t("insecure"), t("insecureSub")];
    action = (
      <Button look="main" size="lg" onClick={() => trust(d.id)}>
        {t("goOn")}
      </Button>
    );
  } else if (keys.some((k) => k.test.state === "testing" || k.test.state === "wait")) look = ["off", t("testing"), t("testingSub")];
  else if (ok.length && !bad) look = ["ok", t("passed"), t("passedSub", { s: seconds(Math.max(100, ok[0].test.ms)) })];
  else if (ok.length) look = ["ok", t("passed"), t("passedPart", { a: keys.length, b: ok.length })];
  else {
    const [what, next] = failText(t, bad!.test.reason);
    look = [["rate_limit", "quota", "need_model"].includes(bad!.test.reason) ? "rest" : "bad", what, next];
  }
  const [tone, title, sub] = look;
  const more = bad?.test.detail;
  return (
    <Card>
      <div className="flex items-center gap-3 px-4 py-3.5">
        <Tile preset={d.preset} name={d.name} />
        <div className="min-w-0 flex-1" role="status">
          <div>{title}</div>
          <div className="mt-0.5 text-xs text-sub">
            {sub}
            {more && (
              <button type="button" className="ml-2 text-link hover:opacity-75" onClick={() => setDetail(!detail)}>
                {t(detail ? "hideDetail" : "detail")}
              </button>
            )}
          </div>
        </div>
        {action}
        <Dot tone={tone} />
      </div>
      {detail && more && <p className="border-t border-line px-4 py-2.5 text-xs break-words text-sub select-text">{more}</p>}
    </Card>
  );
}

function Item({ d }: { d: Draft }) {
  const t = useT();
  const { platforms } = useData();
  const has = platforms.find((p) => p.apiUrl === d.apiUrl);
  const [name, setName] = useState<string | null>(null);
  const needModel = d.keys.some((k) => k.test.state === "fail" && k.test.reason === "need_model");
  const shownUrl = d.apiUrl.replace(/#$/, "");
  const saveName = () => {
    if (name?.trim()) rename(d.id, name.trim());
    setName(null);
  };
  return (
    <div className="flex shrink-0 flex-col gap-3">
      <Result d={d} />
      <Card>
        <Line label={t("name")}>
          {name === null ? (
            <span className="min-w-0 flex-1 truncate">{has?.name ?? d.name}</span>
          ) : (
            <Input
              autoFocus
              maxLength={40}
              aria-label={t("name")}
              className="flex-1"
              value={name}
              onChange={(e) => setName(e.target.value)}
              onBlur={saveName}
              onKeyDown={(e) => e.key === "Enter" && saveName()}
            />
          )}
          {has ? (
            <span className="text-xs text-sub">{t("joinExisting")}</span>
          ) : (
            name === null && (
              <Button look="text" onClick={() => setName(d.name)}>
                {t("rename")}
              </Button>
            )
          )}
        </Line>
        <Line label={t("url")}>
          <span className="min-w-0 flex-1 truncate font-mono text-[13px]" title={shownUrl}>
            {shownUrl}
          </span>
          <Found>{t("recognized")}</Found>
        </Line>
        {d.keys.length === 1 && <KeyLine k={d.keys[0]} />}
        <Line label={t("model")}>
          {needModel ? (
            <ModelInput onDone={(m) => setModel(d.id, m)} />
          ) : (
            <>
              <span className={cn("min-w-0 flex-1 truncate font-mono text-[13px]", !d.model && "text-sub")}>{d.model || "—"}</span>
              <ModelPicker value={d.model} models={d.models} onPick={(m) => setModel(d.id, m)}>
                <Button look="text">{t("changeModel")}</Button>
              </ModelPicker>
            </>
          )}
        </Line>
        {d.keys.map((k) => (
          <div key={k.key} className="border-t border-line first:border-0">
            {d.keys.length > 1 && <KeyLine k={k} many />}
            {!k.known && (
              <Line label={t("expiry")} className="border-0 pt-2.5 pb-3">
                <ExpiryEditor value={k.expiry} onChange={(v) => setExpiry(d.id, k, v)} />
                {k.found && <Found>{t("recognized")}</Found>}
              </Line>
            )}
          </div>
        ))}
      </Card>
    </div>
  );
}

function KeyLine({ k, many }: { k: DraftKey; many?: boolean }) {
  const t = useT();
  const s = k.test;
  return (
    <Line label="Key" className={cn(many && "min-h-0 border-0 pt-3 pb-0")}>
      <span className="min-w-0 flex-1 font-mono text-[13px]">{maskKey(k.key)}</span>
      {k.known ? (
        <span className="text-xs text-warn">{t("known")}</span>
      ) : many && s.state === "fail" ? (
        <span className="flex items-center gap-1.5 text-xs text-err">
          <Dot tone="bad" />
          {failText(t, s.reason)[0]}
        </span>
      ) : (
        <Found>{many && s.state === "ok" ? t("available") : t("recognized")}</Found>
      )}
    </Line>
  );
}

function ModelInput({ onDone }: { onDone: (m: string) => void }) {
  const t = useT();
  const [v, setV] = useState("");
  // 填到一半去点别处也算填好了
  const done = () => v.trim() && onDone(v.trim());
  useEffect(() => setV(""), []);
  return (
    <>
      <Input autoFocus aria-label={t("modelNeeded")} placeholder={t("modelNeeded")} className="flex-1 font-mono" value={v} onChange={(e) => setV(e.target.value)} onKeyDown={(e) => e.key === "Enter" && done()} />
      <Button size="sm" disabled={!v.trim()} onClick={done}>
        {t("test")}
      </Button>
    </>
  );
}
