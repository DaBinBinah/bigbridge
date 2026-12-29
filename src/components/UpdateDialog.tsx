import { Dialog } from "radix-ui";
import type { ReactNode } from "react";
import logo from "@/assets/logo.svg";
import { api } from "@/lib/api";
import { reasonText, type TextKey } from "@/lib/i18n";
import { run, useData, useT } from "@/lib/store";
import type { Update } from "@/lib/types";
import { Button, cn, overlay } from "./ui";

/** 7.4 MB、12 MB */
export const mb = (bytes: number) => {
  const n = bytes / 1e6;
  return `${n < 9.95 ? n.toFixed(1) : Math.round(n)} MB`;
};

/** 更新小窗。只有用户点了才会打开；关掉它，下载照样在后台继续。 */
export function UpdateDialog({ u, onClose }: { u: Update; onClose: () => void }) {
  const t = useT();
  const { version } = useData();
  const notes = u.notes.split("\n").map((l) => l.replace(/^\s*[-*•]\s*/, "").trim()).filter(Boolean);
  const download = () => void run(api.downloadUpdate);
  const later = (key: TextKey) => <Button size="lg" className="px-4" onClick={onClose}>{t(key)}</Button>;
  const main = (key: TextKey, job: () => void, disabled = false) => (
    <Button look="main" size="lg" className="px-4 font-semibold" disabled={disabled} onClick={job}>
      {t(key)}
    </Button>
  );

  const looks: Record<Update["phase"], { title: string; sub: string; body: ReactNode; buttons: ReactNode }> = {
    found: {
      title: t("updateFound", { v: u.version }),
      sub: t("updateNow", { v: version }) + (u.size ? t("updateSize", { s: mb(u.size) }) : ""),
      body: (
        <>
          {!!notes.length && (
            <div className="mb-3.5 rounded-card border border-edge bg-card px-3.5 py-2.5">
              <h3 className="text-xs leading-4 text-sub">{t("updateNotes")}</h3>
              <ul className="mt-1 max-h-[176px] list-disc overflow-y-auto pl-4 text-[13px] leading-[22px] text-text">
                {notes.map((n, i) => (
                  <li key={i}>{n}</li>
                ))}
              </ul>
            </div>
          )}
          {t("updateKeep")}
        </>
      ),
      buttons: (
        <>
          {later("updateLater")}
          {main("updateGo", download)}
        </>
      ),
    },
    downloading: {
      title: t("updating", { v: u.version }),
      sub: mb(u.got) + (u.size ? ` / ${mb(u.size)}` : ""),
      body: (
        <>
          <div role="progressbar" aria-label={t("updating", { v: u.version })} aria-valuemin={0} aria-valuemax={u.size ?? undefined} aria-valuenow={u.size ? u.got : undefined} className="mb-3.5 h-2 overflow-hidden rounded-full bg-[#dde0e6] dark:bg-[#3a3b41]">
            {!!u.size && <div className="h-full rounded-full bg-main" style={{ width: `${Math.min(100, (u.got / u.size) * 100)}%` }} />}
          </div>
          {t("updatingHint")}
        </>
      ),
      buttons: (
        <Button size="lg" className="px-4" onClick={() => void run(api.cancelUpdate)}>
          {t("cancel")}
        </Button>
      ),
    },
    ready: {
      title: t("updateReady"),
      sub: t("updateReadySub", { v: u.version }),
      body: t("updateReadyHint"),
      buttons: (
        <>
          {later("updateWait")}
          {main("updateReopen", () => void run(api.installUpdate))}
        </>
      ),
    },
    installing: {
      title: t("updateInstalling"),
      sub: t("updateReadySub", { v: u.version }),
      body: t("updateInstallingHint"),
      buttons: main("updateReopen", () => {}, true),
    },
    failed: {
      title: t("updateFailed"),
      sub: t("updateStillOk", { v: version }),
      body: <span className="text-err">{reasonText(t, u.reason, "u")}</span>,
      buttons: (
        <>
          {later("updateLater")}
          {main("updateRetry", download)}
        </>
      ),
    },
  };
  const { title, sub, body, buttons } = looks[u.phase];
  return (
    <Dialog.Root open onOpenChange={(o) => !o && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className={cn(overlay, "bg-[rgba(20,22,28,.25)]")} />
        <Dialog.Content
          aria-describedby={undefined}
          onOpenAutoFocus={(e) => e.preventDefault()}
          className="fixed top-1/2 left-1/2 z-40 w-[380px] -translate-x-1/2 -translate-y-1/2 rounded-2xl bg-bg p-[18px] shadow-[0_8px_30px_rgba(0,0,0,.2)] outline-none"
        >
          <div className="flex h-11 items-center gap-3">
            <img src={logo} alt="" className="size-11" />
            <div className="min-w-0">
              <Dialog.Title className="truncate text-[15px] font-semibold">{title}</Dialog.Title>
              <p className="mt-px text-xs text-sub tabular-nums">{sub}</p>
            </div>
          </div>
          <div className="mt-3.5 text-xs text-sub">{body}</div>
          <div className="mt-3.5 flex justify-end gap-2">{buttons}</div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
