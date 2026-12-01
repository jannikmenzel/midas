import { useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { ArrowDownUp, Plus, RefreshCw, Repeat, X } from "lucide-react";
import { api, errorMessage, type Contract, type ContractInput, type Suggestion } from "../lib/api";
import { date, money } from "../lib/format";
import { useQuery } from "../lib/hooks";
import { queries } from "../lib/queries";
import { t, type MessageKey } from "../lib/i18n";
import { categoryName, FREQUENCIES, translated } from "../lib/labels";
import { dataChanged, useApp, useDataChanged } from "../lib/nav";
import { ContractSheet, type ContractDraft, type ContractTarget } from "../components/ContractSheet";
import { Amount, AnimatedMoney, Badge, Card, CategoryDot, cx, Empty, IconButton, Kpi, PickSelect, PageHeader, Placeholder, Skeleton, Tabs, useToast } from "../components/ui";

type View = "costs" | "income" | "inactive";
type GroupBy = "type" | "frequency";

const SORT_KEY = "contracts-sort";
const FREQUENCY_ORDER = Object.keys(FREQUENCIES) as (keyof typeof FREQUENCIES)[];
const FREQUENCY_AMOUNT: Record<keyof typeof FREQUENCIES, MessageKey> = {
  weekly: "{amount} / week",
  biweekly: "{amount} / 2 weeks",
  monthly: "{amount} / month",
  quarterly: "{amount} / quarter",
  half_yearly: "{amount} / half year",
  yearly: "{amount} / year",
  custom: "{amount} / {n} days",
};

function readSort(): GroupBy {
  try {
    const stored = localStorage.getItem(SORT_KEY);
    if (stored === "type" || stored === "frequency") return stored;
  } catch {
  }
  return "type";
}

function draftFrom(raw?: string): ContractDraft {
  if (!raw) return { name: "" };
  try {
    const value = JSON.parse(raw) as Partial<ContractInput>;
    return { ...value, name: value.name || "" };
  } catch {
    return { name: "" };
  }
}

function Short({ short, long }: { short: string; long: string }) {
  return (
    <>
      <span className="md:hidden">{short}</span>
      <span className="max-md:hidden">{long}</span>
    </>
  );
}

function Note({ c }: { c: Contract }) {
  const toast = useToast();
  if (c.status === "paused") return <Badge>{t("Paused")}</Badge>;
  if (c.status === "cancelled") return <Badge tone="neg">{t("Cancelled")}</Badge>;
  if (!c.price_change_cents) return null;
  const dismiss = () =>
    api
      .dismissPriceChange(c.id)
      .then(dataChanged)
      .catch((e) => toast.error(errorMessage(e)));
  return (
    <Badge tone="warn" className="pr-0.5">
      {t("Price changed")}
      <button type="button" onClick={dismiss} aria-label={t("Dismiss")} title={t("Dismiss")} className="relative z-10 rounded-sm p-0.5 opacity-70 hover:bg-warn/15 hover:opacity-100 touch:-my-1.5 touch:p-1.5 touch:opacity-100">
        <X className="size-3" />
      </button>
    </Badge>
  );
}

function ContractRow({ c, onOpen, groupBy }: { c: Contract; onOpen: () => void; groupBy: GroupBy }) {
  const tint = c.category_color;
  const subtitle = groupBy === "frequency" && c.next_due ? t("next {date}", { date: date(c.next_due) }) : FREQUENCIES[c.frequency];
  return (
    <li
      style={tint ? ({ "--tint": tint } as CSSProperties) : undefined}
      className={cx(
        "group relative flex items-center gap-3 border-b border-line px-4 py-2.5 last:border-0 touch:py-3.5",
        tint
          ? "bg-[color-mix(in_srgb,var(--tint)_7%,transparent)] hover:bg-[color-mix(in_srgb,var(--tint)_13%,transparent)] active:bg-[color-mix(in_srgb,var(--tint)_13%,transparent)]"
          : "hover:bg-subtle active:bg-subtle",
      )}
    >
      <span className="flex size-3.5 shrink-0 items-center justify-center touch:size-5">
        <CategoryDot color={c.category_color} />
      </span>
      <span className="min-w-0 flex-1">
        <span className="flex items-center gap-2">
          <button type="button" onClick={onOpen} className="truncate text-left text-body after:absolute after:inset-0 focus-visible:outline-none focus-visible:after:ring-2 focus-visible:after:ring-fg/20">
            {c.name}
          </button>
          <Note c={c} />
        </span>
        <span className="mt-0.5 block truncate text-xs text-muted">{subtitle}</span>
      </span>
      {c.amount_cents === 0 ? <span className="text-right text-body text-muted">{t("Variable")}</span> : <Amount cents={c.amount_cents} className="text-right text-body" />}
    </li>
  );
}

const EASE = "cubic-bezier(0.2, 0.8, 0.2, 1)";

function SuggestionRow({ s, onAccept, onDismiss }: { s: Suggestion; onAccept: (s: Suggestion) => void; onDismiss: (s: Suggestion) => void }) {
  const [dx, setDx] = useState(0);
  const [phase, setPhase] = useState<"idle" | "drag" | "out" | "collapse">("idle");
  const drag = useRef<{ x: number; y: number; width: number; active: boolean; t: number; v: number } | null>(null);
  const moved = useRef(false);
  const width = drag.current?.width || 1;
  const end = () => {
    const d = drag.current;
    drag.current = null;
    if (!d?.active) return;
    if (Math.abs(dx) > d.width * 0.4 || (Math.abs(d.v) > 0.6 && Math.sign(d.v) === Math.sign(dx))) {
      setDx(Math.sign(dx) * d.width);
      setPhase("out");
      setTimeout(() => setPhase("collapse"), 200);
      setTimeout(() => onDismiss(s), 420);
    } else {
      setDx(0);
      setPhase("idle");
    }
  };
  const fade = phase === "out" || phase === "collapse" ? 0 : 1 - Math.min(Math.abs(dx) / width, 1) * 0.6;
  return (
    <li
      className="grid overflow-hidden border-b border-line last:rounded-b-[9px] last:border-0"
      style={{ gridTemplateRows: phase === "collapse" ? "0fr" : "1fr", transition: `grid-template-rows 220ms ${EASE}` }}
    >
      <div className="min-h-0">
        <div
          className="flex touch-pan-y items-center gap-3 px-4 py-2.5"
          style={{
            transform: `translateX(${dx}px)`,
            opacity: fade,
            transition: phase === "drag" ? "none" : `transform 200ms ${EASE}, opacity 200ms ${EASE}`,
          }}
          onPointerDown={(e) => {
            moved.current = false;
            drag.current = e.pointerType === "mouse" ? null : { x: e.clientX, y: e.clientY, width: e.currentTarget.offsetWidth, active: false, t: e.timeStamp, v: 0 };
          }}
          onPointerMove={(e) => {
            const d = drag.current;
            if (!d) return;
            const mx = e.clientX - d.x;
            const my = e.clientY - d.y;
            if (!d.active) {
              if (Math.abs(my) > 10 && Math.abs(my) > Math.abs(mx)) drag.current = null;
              else if (Math.abs(mx) > 10) {
                d.active = true;
                moved.current = true;
                setPhase("drag");
                e.currentTarget.setPointerCapture(e.pointerId);
              }
              return;
            }
            const dt = e.timeStamp - d.t;
            if (dt > 0) d.v = (mx - dx) / dt;
            d.t = e.timeStamp;
            setDx(mx);
          }}
          onPointerUp={end}
          onPointerCancel={end}
          onClickCapture={(e) => {
            if (moved.current) e.stopPropagation();
          }}
        >
          <IconButton label={t("Add")} onClick={() => onAccept(s)} className="bg-subtle hover:bg-line">
            <Plus className="size-3.5" />
          </IconButton>
          <span className="min-w-0 flex-1">
            <span className="block truncate text-body">{s.name}</span>
            <span className="block truncate text-xs text-muted">
              {FREQUENCIES[s.frequency]} · {t("{n} payments", { n: s.count })}
            </span>
          </span>
          <Amount cents={s.amount_cents} className="text-body" />
          <IconButton label={t("Dismiss")} onClick={() => onDismiss(s)} className="bg-subtle hover:bg-line touch:hidden">
            <X className="size-3.5" />
          </IconButton>
        </div>
      </div>
    </li>
  );
}

function Suggestions({ items, onAccept, onDismiss }: { items: Suggestion[]; onAccept: (s: Suggestion) => void; onDismiss: (s: Suggestion) => void }) {
  const [all, setAll] = useState(false);
  if (!items.length) return null;
  const shown = all ? items : items.slice(0, 3);
  return (
    <Card title={t("Recurring payments found")}>
      <ul>
        {shown.map((s) => (
          <SuggestionRow key={s.key} s={s} onAccept={onAccept} onDismiss={onDismiss} />
        ))}
      </ul>
      {items.length > 3 && (
        <button type="button" onClick={() => setAll(!all)} className="w-full border-t border-line px-4 py-2 text-left text-xs text-muted hover:bg-subtle hover:text-fg">
          {all ? t("Show less") : t("Show all ({n})", { n: items.length })}
        </button>
      )}
    </Card>
  );
}

export default function Contracts() {
  const toast = useToast();
  const { params } = useApp();
  const [view, setView] = useState<View>("costs");
  const [groupBy, setGroupBy] = useState<GroupBy>(readSort);
  const [sheet, setSheet] = useState<ContractTarget>(() => (params.new === "1" ? { draft: draftFrom(params.draft) } : null));
  const chooseSort = (next: GroupBy) => {
    setGroupBy(next);
    try {
      localStorage.setItem(SORT_KEY, next);
    } catch {
    }
  };
  const contracts = useQuery(queries.contracts());
  const overview = useQuery(queries.contractOverview());
  const suggestions = useQuery(queries.suggestions());
  const categories = useQuery(queries.categories());
  const accounts = useQuery(queries.accounts());

  useDataChanged(() => {
    contracts.reload();
    overview.reload();
    suggestions.reload();
  });

  const list = contracts.data ?? [];
  const pendingOpen = useRef<string | undefined>(params.open);
  useEffect(() => {
    const c = pendingOpen.current && list.find((i) => i.id === pendingOpen.current);
    if (!c) return;
    pendingOpen.current = undefined;
    setSheet(c);
  }, [list]);
  const inView = (c: Contract, v: View) => (v === "inactive" ? c.status !== "active" : c.status === "active" && (v === "costs" ? c.amount_cents <= 0 : c.amount_cents > 0));
  const shown = list.filter((c) => inView(c, view));
  const groups = useMemo(() => {
    const out = new Map<string, { name: string; items: Contract[]; monthly: number; total: number; order: number }>();
    for (const c of shown) {
      const byFrequency = groupBy === "frequency";
      const days = c.interval_days ?? 0;
      const key = byFrequency ? `${c.frequency}:${c.frequency === "custom" ? days : ""}` : c.category_id ?? "";
      const name = byFrequency ? FREQUENCIES[c.frequency] : c.category_name ? translated(c.category_name, c.category_builtin) : categoryName(null);
      const order = byFrequency ? FREQUENCY_ORDER.indexOf(c.frequency) * 10000 + (c.frequency === "custom" ? days : 0) : 0;
      const g = out.get(key) ?? { name, items: [], monthly: 0, total: 0, order };
      g.items.push(c);
      g.monthly += c.monthly_cents;
      g.total += c.amount_cents;
      out.set(key, g);
    }
    return [...out.values()].sort((a, b) => (groupBy === "frequency" ? a.order - b.order : Math.abs(b.monthly) - Math.abs(a.monthly)));
  }, [shown, groupBy]);

  const o = overview.data;
  const accept = (s: Suggestion) =>
    setSheet({
      draft: {
        name: s.name,
        amount_cents: s.amount_cents,
        frequency: s.frequency,
        first_due: s.next_due,
        category_id: s.category_id,
        account_id: s.account_id,
        match_counterparty: s.counterparty,
      },
    });
  const dismiss = async (s: Suggestion) => {
    try {
      await api.dismissSuggestion(s.key);
      suggestions.reload();
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };
  const rescan = async () => {
    try {
      await api.clearDismissedSuggestions();
      const found = await suggestions.reload();
      if (!found) return;
      if (found.length) toast.success(found.length === 1 ? t("1 contract suggestion found") : t("{n} contract suggestions found", { n: found.length }));
      else toast.warn(t("No contract suggestions found"));
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };

  return (
    <div className="flex flex-col gap-4">
      <PageHeader
        title={t("Contracts")}
        subtitle={t("Fixed costs, subscriptions and regular income.")}
        primary={{ label: t("New contract"), icon: <Plus className="size-3.5" />, onClick: () => setSheet({ draft: { name: "" } }) }}
      />

      <div className="grid grid-cols-2 gap-3 md:grid-cols-3 md:gap-4">
        <Kpi
          label={<Short short={t("Fixed costs / month")} long={t("Fixed costs per month")} />}
          value={o ? <AnimatedMoney cents={o.monthly_cost_cents} /> : <Placeholder className="w-[9ch]" />}
        />
        <Kpi
          label={<Short short={t("Income / month")} long={t("Regular income per month")} />}
          value={o ? <AnimatedMoney cents={o.monthly_income_cents} /> : <Placeholder className="w-[9ch]" />}
          tone="pos"
        />
        <Kpi
          className="order-first col-span-2 md:order-none md:col-span-1"
          label={t("Left after fixed costs")}
          value={o ? <AnimatedMoney cents={o.monthly_income_cents - o.monthly_cost_cents} /> : <Placeholder className="w-[9ch]" />}
          tone={o && o.monthly_income_cents < o.monthly_cost_cents ? "neg" : undefined}
        />
      </div>

      {contracts.data && <Suggestions items={suggestions.data ?? []} onAccept={accept} onDismiss={dismiss} />}

      <Tabs
        items={[
          { value: "costs", label: t("Costs"), count: list.filter((c) => inView(c, "costs")).length },
          { value: "income", label: t("Income"), count: list.filter((c) => inView(c, "income")).length },
          { value: "inactive", label: t("Inactive"), count: list.filter((c) => inView(c, "inactive")).length },
        ]}
        value={view}
        onChange={setView}
        actions={
          <>
            <IconButton label={t("Search again")} onClick={rescan}>
              <RefreshCw className="size-4 touch:size-5" />
            </IconButton>
            <PickSelect
              aria-label={t("Sort by")}
              icon={<ArrowDownUp className="size-4" />}
              options={[
                { value: "type", label: t("Type") },
                { value: "frequency", label: t("Frequency") },
              ]}
              value={groupBy}
              onChange={(v) => chooseSort(v as GroupBy)}
            />
          </>
        }
      />

      <Card className="overflow-hidden">
        {contracts.loading && !contracts.data ? (
          <Skeleton rows={6} />
        ) : groups.length === 0 ? (
          <Empty icon={<Repeat className="size-6" />} title={t("No contracts here yet")} text={t("Add rent, insurance, phone or subscriptions to see your fixed costs.")} />
        ) : (
          groups.map((g) => (
            <section key={g.name}>
              <header className="flex items-center justify-between gap-2 border-b border-line bg-subtle px-4 py-1.5 text-xs text-muted">
                <span>{g.name}</span>
                {view !== "inactive" && (
                  <span className="tabular">
                    {groupBy === "frequency"
                      ? t(FREQUENCY_AMOUNT[g.items[0].frequency], { amount: money(Math.abs(g.total)), n: g.items[0].interval_days ?? 1 })
                      : t("{amount} / month", { amount: money(Math.abs(g.monthly)) })}
                  </span>
                )}
              </header>
              <ul>
                {g.items.map((c) => (
                  <ContractRow key={c.id} c={c} groupBy={groupBy} onOpen={() => setSheet(c)} />
                ))}
              </ul>
            </section>
          ))
        )}
      </Card>

      <ContractSheet target={sheet} categories={categories.data ?? []} accounts={accounts.data ?? []} onClose={() => setSheet(null)} />
    </div>
  );
}
