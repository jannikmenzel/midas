import { useId, useMemo, useState } from "react";
import type { Point } from "../lib/api";
import { date, money } from "../lib/format";
import { smoothPath, useWidth } from "./chart";

export type Series = "total" | "depot";

export function NetWorthChart({ points, series, height = 220 }: { points: Point[]; series: Series; height?: number }) {
  const [ref, width] = useWidth<HTMLDivElement>();
  const [hover, setHover] = useState<number | null>(null);
  const gradient = useId();
  const main = points.map((p) => (series === "total" ? p.total_cents : p.securities_cents));
  const base = series === "depot" ? points.map((p) => p.invested_cents) : null;
  const up = main.length < 2 || main[main.length - 1] >= main[0];
  const color = up ? "var(--pos)" : "var(--neg)";

  const geo = useMemo(() => {
    const all = base ? [...main, ...base] : main;
    let min = Math.min(...all);
    let max = Math.max(...all);
    if (max === min) {
      max += 100;
      min -= 100;
    }
    const pad = (max - min) * 0.08;
    const top = 12;
    const bottom = 8;
    const x = (i: number) => (points.length <= 1 ? width / 2 : (i / (points.length - 1)) * width);
    const y = (v: number) => top + (1 - (v - (min - pad)) / (max + pad - (min - pad))) * (height - top - bottom);
    return { x, y };
  }, [points, series, width, height]);

  const line = points.length ? smoothPath(main, geo.x, geo.y) : "";
  const area = `${line} L${geo.x(points.length - 1)},${height} L${geo.x(0)},${height} Z`;
  const active = hover === null ? null : points[hover];

  return (
    <div ref={ref} className="relative select-none" style={{ height }}>
      {width > 0 && points.length > 0 && (
        <svg
          width={width}
          height={height}
          className="touch-pan-y overflow-visible"
          onPointerDown={(e) => e.currentTarget.releasePointerCapture?.(e.pointerId)}
          onPointerMove={(e) => {
            const rect = e.currentTarget.getBoundingClientRect();
            const i = Math.round(((e.clientX - rect.left) / width) * (points.length - 1));
            setHover(Math.max(0, Math.min(points.length - 1, i)));
          }}
          onPointerLeave={() => setHover(null)}
        >
          <defs>
            <linearGradient id={gradient} x1="0" x2="0" y1="0" y2="1">
              <stop offset="0" stopColor={color} stopOpacity="0.22" />
              <stop offset="1" stopColor={color} stopOpacity="0" />
            </linearGradient>
          </defs>
          <path d={area} fill={`url(#${gradient})`} />
          {base && <path d={smoothPath(base, geo.x, geo.y)} fill="none" stroke="var(--muted)" strokeWidth={1} strokeDasharray="3 4" />}
          <path d={line} fill="none" stroke={color} strokeWidth={1.75} strokeLinejoin="round" />
          {hover !== null && (
            <>
              <line x1={geo.x(hover)} x2={geo.x(hover)} y1={0} y2={height} stroke="var(--line)" />
              <circle cx={geo.x(hover)} cy={geo.y(main[hover])} r={3.5} fill={color} stroke="var(--panel)" strokeWidth={1.5} />
            </>
          )}
        </svg>
      )}
      {active && (
        <div
          className="floating pointer-events-none absolute top-0 rounded-md border border-line bg-panel px-2 py-1 text-xs"
          style={{ left: Math.min(Math.max(geo.x(hover!) - 70, 0), Math.max(0, width - 140)), width: 140 }}
        >
          <div className="text-muted">{date(active.date)}</div>
          <div className="tabular font-medium">{money(main[hover!])}</div>
          {base && <div className="tabular text-muted">{money(base[hover!])}</div>}
        </div>
      )}
    </div>
  );
}
