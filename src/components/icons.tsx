import type { ReactNode } from "react";

// 设计稿里自己画的几个小图标，其余用 lucide
const icon = (d: string, width: number): ((p: { size: number; className?: string }) => ReactNode) =>
  function Icon({ size, className }) {
    return (
      <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={width} strokeLinecap="round" strokeLinejoin="round" aria-hidden className={className}>
        <path d={d} />
      </svg>
    );
  };

export const ShareIcon = icon("M12 15V4M8 8l4-4 4 4M5 13v6h14v-6", 2);
export const SwitchIcon = icon("M4 8h13l-4-4M20 16H7l4 4", 1.8);
export const TrashIcon = icon("M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13", 1.8);
