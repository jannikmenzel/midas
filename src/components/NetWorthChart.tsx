import { useId, useMemo, useState } from "react";
import type { Point, ReturnPoint } from "../lib/api";
import { date, money } from "../lib/format";
import { percent } from "../lib/units";
import { smoothPath, useWidth } from "./chart";

export type Series = "total" | "depot" | "brokerage";

export const BENCHMARK_COLOR = "color-mix(in srgb, var(--fg) 55%, transparent)";

interface TrendProps {
  dates: string[];
  main: number[];
  base?: (number | null)[] | null;
  baseLabel?: string;
  format: (v: number) => string;
  zero?: boolean;
  height?: number;
}

export function TrendChart({ dates, main, base = null, baseLabel, format, zero = false, height = 220 }: TrendProps) {
  const [ref, width] = useWidth<HTMLDivElement>();
  const [hover, setHover] = useState<number | null>(null);
  const gradient = useId();
  const up = main.length < 2 || main[main.length - 1] >= main[0];
  const color = up ? "var(--pos)" : "var(--neg)";

  const geo = useMemo(() => {
    const all = [...main, ...(base ?? []).filter((v): v is number => v !== null), ...(zero ? [0] : [])];
    let min = Math.min(...all);
    let max = Math.max(...all);
    if (max === min) {
      max += 100;
      min -= 100;
    }
    const pad = (max - min) * 0.08;
    const top = 12;
    const bottom = 8;
    const x = (i: number) => (dates.length <= 1 ? width / 2 : (i / (dates.length - 1)) * width);
    const y = (v: number) => top + (1 - (v - (min - pad)) / (max + pad - (min - pad))) * (height - top - bottom);
    return { x, y };
  }, [dates, main, base, zero, width, height]);

  const line = dates.length ? smoothPath(main, geo.x, geo.y) : "";
  const floor = zero ? geo.y(0) : height;
  const area = `${line} L${geo.x(dates.length - 1)},${floor} L${geo.x(0)},${floor} Z`;
  const baseValue = hover === null ? null : (base?.[hover] ?? null);
  const benchmark = Boolean(baseLabel);
  const baseEnd = base ? base.reduce<number>((last, v, i) => (v === null ? last : i), -1) : -1;
  const baseEndValue = baseEnd >= 0 ? base?.[baseEnd] : null;

  return (
    <div ref={ref} className="relative select-none" style={{ height }}>
      {width > 0 && dates.length > 0 && (
        <svg
          width={width}
          height={height}
          className="touch-pan-y overflow-visible"
          onPointerDown={(e) => e.currentTarget.releasePointerCapture?.(e.pointerId)}
          onPointerMove={(e) => {
            const rect = e.currentTarget.getBoundingClientRect();
            const i = Math.round(((e.clientX - rect.left) / width) * (dates.length - 1));
            setHover(Math.max(0, Math.min(dates.length - 1, i)));
          }}
          onPointerLeave={() => setHover(null)}
        >
          <defs>
            <linearGradient id={gradient} x1="0" x2="0" y1="0" y2="1">
              <stop offset="0" stopColor={color} stopOpacity="0.22" />
              <stop offset="1" stopColor={color} stopOpacity="0" />
            </linearGradient>
          </defs>
          {zero && <line x1={0} x2={width} y1={geo.y(0)} y2={geo.y(0)} stroke="var(--line)" />}
          <path d={area} fill={`url(#${gradient})`} />
          {base &&
            (benchmark ? (
              <path d={smoothPath(base, geo.x, geo.y)} fill="none" stroke={BENCHMARK_COLOR} strokeWidth={1.5} strokeLinejoin="round" />
            ) : (
              <path d={smoothPath(base, geo.x, geo.y)} fill="none" stroke="var(--muted)" strokeWidth={1} strokeDasharray="3 4" />
            ))}
          <path d={line} fill="none" stroke={color} strokeWidth={1.75} strokeLinejoin="round" />
          {benchmark && hover === null && baseEndValue != null && <circle cx={geo.x(baseEnd)} cy={geo.y(baseEndValue)} r={2.5} fill={BENCHMARK_COLOR} />}
          {hover !== null && (
            <>
              <line x1={geo.x(hover)} x2={geo.x(hover)} y1={0} y2={height} stroke="var(--line)" />
              {benchmark && baseValue !== null && <circle cx={geo.x(hover)} cy={geo.y(baseValue)} r={3} fill={BENCHMARK_COLOR} stroke="var(--panel)" strokeWidth={1.5} />}
              <circle cx={geo.x(hover)} cy={geo.y(main[hover])} r={3.5} fill={color} stroke="var(--panel)" strokeWidth={1.5} />
            </>
          )}
        </svg>
      )}
      {hover !== null && (
        <div
          className="floating pointer-events-none absolute top-0 rounded-md border border-line bg-panel px-2 py-1 text-xs"
          style={{ left: Math.min(Math.max(geo.x(hover) - 80, 0), Math.max(0, width - 160)), width: 160 }}
        >
          <div className="text-muted">{date(dates[hover])}</div>
          <div className="tabular font-medium">{format(main[hover])}</div>
          {baseValue !== null && (
            <div className="flex gap-1 text-muted">
              {baseLabel && <span className="h-0.5 w-2.5 shrink-0 self-center rounded-full" style={{ background: BENCHMARK_COLOR }} />}
              {baseLabel && <span className="min-w-0 truncate">{baseLabel}</span>}
              <span className="tabular ml-auto shrink-0">{format(baseValue)}</span>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

export function NetWorthChart({ points, series, height }: { points: Point[]; series: Exclude<Series, "brokerage">; height?: number }) {
  const dates = useMemo(() => points.map((p) => p.date), [points]);
  const main = useMemo(() => points.map((p) => (series === "total" ? p.total_cents : p.securities_cents)), [points, series]);
  const base = useMemo(() => (series === "depot" ? points.map((p) => p.invested_cents) : null), [points, series]);
  return <TrendChart dates={dates} main={main} base={base} format={(v) => money(v)} height={height} />;
}

export function ReturnChart({ points, benchmark, height }: { points: ReturnPoint[]; benchmark?: string; height?: number }) {
  const dates = useMemo(() => points.map((p) => p.date), [points]);
  const main = useMemo(() => points.map((p) => p.return_pct), [points]);
  const base = useMemo(() => (benchmark ? points.map((p) => p.benchmark_pct) : null), [points, benchmark]);
  return <TrendChart dates={dates} main={main} base={base} baseLabel={benchmark} format={(v) => percent(v)} zero height={height} />;
}
