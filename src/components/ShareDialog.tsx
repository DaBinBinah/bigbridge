import { X } from "lucide-react";
import { Dialog } from "radix-ui";
import { useEffect, useRef, useState } from "react";
import { api } from "@/lib/api";
import { toDate } from "@/lib/expiry";
import { cardText, drawCard, H, W, type Card } from "@/lib/share";
import { run, useData, useT } from "@/lib/store";
import { Button, CopyButton, Segmented } from "./ui";

/** 分享弹窗：看到的就是发出去的那张图。 */
export function ShareDialog({ onClose }: { onClose: () => void }) {
  const t = useT();
  const { tokens, settings } = useData();
  const [big, setBig] = useState<Card["big"]>(tokens.today ? "today" : "all");
  const canvas = useRef<HTMLCanvasElement>(null);
  const card: Card = { today: tokens.today, all: tokens.all, big, date: toDate(new Date()), lang: settings.language };
  const words = cardText(card);

  const pen = () => canvas.current?.getContext("2d", { willReadFrequently: true });
  useEffect(() => {
    const g = pen();
    if (g) drawCard(g, card);
  });

  const copy = async () => {
    const px = pen()!.getImageData(0, 0, W, H).data;
    await api.copyImage(new Uint8Array(px.buffer));
  };
  const save = () =>
    run(async () => {
      const png = await new Promise<Blob | null>((r) => canvas.current!.toBlob(r, "image/png"));
      await api.saveImage(new Uint8Array(await png!.arrayBuffer()));
    });
  return (
    <Dialog.Root open onOpenChange={(o) => !o && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-[rgba(20,22,28,.42)]" />
        <Dialog.Content
          aria-describedby={undefined}
          onOpenAutoFocus={(e) => e.preventDefault()}
          className="fixed top-1/2 left-1/2 z-40 max-h-[calc(100vh-16px)] w-[460px] -translate-x-1/2 -translate-y-[54%] overflow-y-auto rounded-2xl bg-bg px-5 pt-3.5 pb-[18px] shadow-[0_20px_60px_rgba(0,0,0,.3)] outline-none"
        >
          <div className="mb-3 flex items-center gap-3">
            <Dialog.Title className="flex-1 text-base font-semibold">{t("share")}</Dialog.Title>
            <Segmented
              label={t("share")}
              item="h-7 px-4 text-[13px]"
              value={big}
              onChange={setBig}
              options={[
                ["today", t("tToday")],
                ["all", t("sAll")],
              ]}
            />
            <Dialog.Close aria-label={t("close")} className="py-2 pl-1 text-sub hover:text-text">
              <X size={17} strokeWidth={1.8} />
            </Dialog.Close>
          </div>
          <canvas
            ref={canvas}
            width={W}
            height={H}
            role="img"
            aria-label={`${words.lead} ${words.big} Token，${words.small.join(" ")} Token`}
            className="block h-[315px] w-[420px] rounded-xl"
          />
          <div className="mt-3.5 grid grid-cols-2 gap-2.5">
            <CopyButton look="main" className="h-[38px]" job={copy}>
              {t("copyImage")}
            </CopyButton>
            <Button className="h-[38px]" onClick={save}>
              {t("saveImage")}
            </Button>
          </div>
          <p className="mt-3 text-xs text-sub">{t("shareNote")}</p>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
