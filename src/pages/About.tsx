import { ArrowUpRight } from "lucide-react";
import logo from "@/assets/logo.svg";
import { Card, SubPage } from "@/components/ui";
import about from "@/config/about.json";
import { api } from "@/lib/api";
import type { TextKey } from "@/lib/i18n";
import { run, useData, useLang, useT } from "@/lib/store";

export function About({ onClose }: { onClose: () => void }) {
  const t = useT();
  const { version } = useData();
  const end = useLang() === "en" ? "." : "。";
  const row = "flex min-h-[49px] w-full items-center gap-3 border-t border-line px-4 text-left text-[13px] first:min-h-12 first:border-0";
  return (
    <SubPage title={t("aboutApp")} onClose={onClose}>
      <div className="-mx-5 min-h-0 overflow-y-scroll pr-3 pl-5">
        <div className="mt-1.5 mb-4 flex items-center gap-4">
          <img src={logo} alt="" className="size-[72px]" />
          <div>
            <div className="text-xl font-semibold">大桥 BigBridge</div>
            <div className="mt-[3px] text-[13px] text-sub">{t("slogan") + end}</div>
            <div className="mt-[3px] text-xs text-sub">{t("version", { v: version })}</div>
          </div>
        </div>
        <Card className="flex flex-col gap-2 px-4 py-3.5 text-[13px] leading-[1.7]">
          <p>{t("about1")}</p>
          <p>{t("about2")}</p>
          <p>{t("about3")}</p>
        </Card>
        <h3 className="mt-4 mb-1.5 ml-0.5 text-xs text-sub">{t("aboutMe")}</h3>
        <Card>
          <div className={row}>
            <span className="w-[88px] text-sub">{t("author")}</span>
            {about.author}
          </div>
          {about.links.map((l) => (
            <button key={l.id} type="button" className={`${row} hover:bg-hover`} onClick={() => run(() => api.openLink(l.id))}>
              <span className="w-[88px] text-sub">{t(`l_${l.id}` as TextKey)}</span>
              <span className="flex-1">{l.text}</span>
              <ArrowUpRight size={15} strokeWidth={1.8} className="text-icon" />
            </button>
          ))}
        </Card>
      </div>
    </SubPage>
  );
}
