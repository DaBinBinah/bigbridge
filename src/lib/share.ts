// 分享图片：用画布在本机画，1200×900。只有 Token 数、日期、名字、一句话和官网。
import about from "@/config/about.json";
import { translator, type Lang } from "./i18n";
import { tokenText } from "./tokens";

export const W = 1200;
export const H = 900;
const FONT = "-apple-system, BlinkMacSystemFont, 'PingFang SC', 'Microsoft YaHei', 'Segoe UI', sans-serif";
/** 桥上的吊索：[横坐标, 上端]，下端都在桥面 */
const ROPES = [
  [330, 104], [368, 135], [406, 162], [444, 184], [482, 202], [520, 214], [558, 222], [596, 225], [634, 223], [672, 216], [710, 205],
  [748, 188], [786, 167], [824, 141], [862, 111], [34, 224], [1166, 224], [72, 215], [1128, 215], [110, 203], [1090, 203], [148, 188],
  [1052, 188], [186, 169], [1014, 169], [224, 145], [976, 145], [262, 114], [938, 114],
];

export interface Card {
  today: number;
  all: number;
  /** 大字显示哪个 */
  big: "today" | "all";
  date: string;
  lang: Lang;
}

/** 图片上的全部文字，除此之外什么都不画。 */
export function cardText(c: Card) {
  const t = translator(c.lang);
  const day = c.big === "today";
  return {
    name: c.lang === "en" ? "BigBridge" : "大桥 BigBridge",
    date: c.date,
    lead: t(day ? "iUsedToday" : "iUsedAll"),
    big: tokenText(day ? c.today : c.all, c.lang),
    small: [t(day ? "sAll" : "tToday"), tokenText(day ? c.all : c.today, c.lang)] as const,
    slogan: t("slogan"),
    site: about.site,
  };
}

/** 逐字画，字距收紧一点。返回画了多宽；only 为真时只量不画。 */
function tight(g: CanvasRenderingContext2D, s: string, x: number, y: number, size: number, only = false): number {
  // 量整段再减，保留字体自带的字距
  let done = "";
  let w = 0;
  for (const ch of s) {
    done += ch;
    const end = g.measureText(done).width;
    if (!only) g.fillText(ch, x + end - g.measureText(ch).width - w, y);
    w += size * 0.03;
  }
  return g.measureText(s).width - w;
}

export function drawCard(g: CanvasRenderingContext2D, c: Card) {
  const s = cardText(c);
  const font = (size: number, weight = 400) => (g.font = `${weight} ${size}px ${FONT}`);
  const text = (v: string, x: number, y: number, color = "#FFFFFF", align: CanvasTextAlign = "left") => {
    g.textAlign = align;
    g.fillStyle = color;
    g.fillText(v, x, y);
  };
  g.setTransform(1, 0, 0, 1, 0, 0);
  g.globalAlpha = 1;
  g.textBaseline = "alphabetic";
  g.fillStyle = "#1557E0";
  g.fillRect(0, 0, W, H);

  font(34, 700);
  text(s.name, 72, 93);
  font(34);
  text(s.date, W - 72, 93, "#E6EDFF", "right");
  font(46);
  text(s.lead, 72, 204, "#E6EDFF");

  // 大字：太长就缩小，连同后面的“Token”一起放得下
  g.textAlign = "left";
  font(62, 700);
  const unit = g.measureText("Token").width + 22;
  let size = 210;
  for (; size > 60; size -= 2) {
    font(size, 800);
    if (tight(g, s.big, 0, 0, size, true) + unit <= W - 144) break;
  }
  g.fillStyle = "#FFFFFF";
  const wide = tight(g, s.big, 72, 414, size);
  font(62, 700);
  text("Token", 72 + wide + 22, 414);

  font(46);
  let x = 72;
  const part = (v: string, color: string, weight: number) => {
    font(46, weight);
    text(v, x, 508, color);
    x += g.measureText(v).width;
  };
  part(`${s.small[0]} `, "#FFFFFF", 400);
  part(s.small[1], "#FFC24D", 700);
  part(" Token", "#FFFFFF", 400);

  // 桥
  g.save();
  g.translate(0, H - 88 - 290);
  g.lineCap = "round";
  g.strokeStyle = "#FFFFFF";
  g.globalAlpha = 0.55;
  g.lineWidth = 3;
  for (const [rx, top] of ROPES) {
    g.beginPath();
    g.moveTo(rx, top);
    g.lineTo(rx, 240);
    g.stroke();
  }
  g.globalAlpha = 1;
  g.lineWidth = 9;
  g.beginPath();
  g.moveTo(-10, 226);
  g.quadraticCurveTo(190, 200, 300, 70);
  g.quadraticCurveTo(600, 370, 900, 70);
  g.quadraticCurveTo(1010, 200, 1210, 226);
  g.stroke();
  g.lineWidth = 20;
  for (const px of [300, 900]) {
    g.beginPath();
    g.moveTo(px, 56);
    g.lineTo(px, 290);
    g.stroke();
  }
  g.strokeStyle = "#FFB020";
  g.lineWidth = 18;
  g.beginPath();
  g.moveTo(-20, 247);
  g.lineTo(1220, 247);
  g.stroke();
  g.restore();

  g.fillStyle = "#0D3FAE";
  g.fillRect(0, H - 92, W, 92);
  font(30);
  text(s.slogan, 72, H - 35);
  text(s.site, W - 72, H - 35, "#FFFFFF", "right");
}
