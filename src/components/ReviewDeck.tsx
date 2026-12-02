import { useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { ArrowLeft, Check, Clock } from "lucide-react";
import { api, errorMessage, type Category, type ReviewCard } from "../lib/api";
import { date, money } from "../lib/format";
import { t } from "../lib/i18n";
import { categoryName, categoryOptions } from "../lib/labels";
import { dataChanged } from "../lib/nav";
import { isTouch } from "../lib/platform";
import { Badge, Button, CategoryDot, cx, Dialog, Field, Input, PickSelect, useToast } from "./ui";

const SWIPE = 90;

type Step = { card: ReviewCard; decided: boolean };

function chips(card: ReviewCard, categories: Category[]) {
  const byId = new Map(categories.map((c) => [c.id, c]));
  const kind = card.direction === "out" ? "expense" : "income";
  return card.suggestions
    .map((id) => byId.get(id))
    .filter((c): c is Category => c !== undefined && (c.kind === kind || c.kind === "transfer"));
}

export function ReviewDeck({ open, onClose, categories }: { open: boolean; onClose: () => void; categories: Category[] }) {
  const toast = useToast();
  const [cards, setCards] = useState<ReviewCard[] | null>(null);
  const [index, setIndex] = useState(0);
  const [history, setHistory] = useState<Step[]>([]);
  const [name, setName] = useState("");
  const [category, setCategory] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const working = useRef(false);
  const rename = useRef<HTMLInputElement>(null);
  const [dx, setDx] = useState(0);
  const drag = useRef<{ x: number; y: number } | null>(null);
  const swipe = isTouch();
  const picker = useRef<HTMLDivElement>(null);
  const chosen = useRef(new Map<string, { name: string; category: string }>());

  useEffect(() => {
    if (!open) return;
    let stale = false;
    setCards(null);
    setIndex(0);
    setHistory([]);
    chosen.current.clear();
    api
      .reviewQueue()
      .then((queue) => !stale && setCards(queue))
      .catch((e) => !stale && toast.error(errorMessage(e)));
    return () => {
      stale = true;
    };
  }, [open]);

  const card = cards?.[index] ?? null;
  const options = useMemo(() => (card ? chips(card, categories) : []), [card, categories]);
  const kind = card?.direction === "out" ? "expense" : "income";

  useEffect(() => {
    const before = card ? chosen.current.get(card.key) : undefined;
    setName(before?.name ?? card?.name ?? "");
    const allowed = new Set(categories.filter((c) => c.kind === kind || c.kind === "transfer").map((c) => c.id));
    const preset = before?.category ?? card?.category_id ?? card?.suggestions[0] ?? null;
    setCategory(preset && allowed.has(preset) ? preset : null);
    setDx(0);
  }, [card, categories, kind]);

  const advance = (decided: boolean) => {
    if (!card) return;
    setHistory((h) => [...h, { card, decided }]);
    setIndex((i) => i + 1);
  };

  const next = (decided: boolean) => {
    if (!card || working.current) return;
    advance(decided);
  };

  const accept = async () => {
    if (!card || !category || working.current) return;
    working.current = true;
    setBusy(true);
    try {
      const renamed = name.trim() && name.trim() !== card.name ? name.trim() : null;
      await api.reviewDecide({ name: card.pattern, direction: card.direction, new_name: renamed, category_id: category, purpose: card.purpose, ids: card.ids });
      chosen.current.set(card.key, { name: name.trim(), category });
      dataChanged();
      advance(true);
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      working.current = false;
      setBusy(false);
    }
  };

  const undo = () => {
    if (!history.length || working.current) return;
    setHistory((h) => h.slice(0, -1));
    setIndex((i) => Math.max(0, i - 1));
  };

  useEffect(() => {
    if (!open || !card) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented) return;
      if (picker.current?.querySelector('[aria-expanded="true"]')) return;
      const target = e.target instanceof Element ? e.target : null;
      if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
        if (target === rename.current && e.key === "Enter") accept();
        return;
      }
      if (target?.closest("button, a, select, [role='option'], [role='listbox']") && (e.key === "Enter" || e.key === " ")) return;
      if (e.key === "ArrowRight" || e.key === "Enter") accept();
      else if (e.key === "ArrowLeft") next(false);
      else if (e.key.toLowerCase() === "r" && !e.metaKey && !e.ctrlKey) {
        e.preventDefault();
        rename.current?.focus();
      } else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "z") undo();
      else if (["1", "2", "3"].includes(e.key) && options[Number(e.key) - 1]) setCategory(options[Number(e.key) - 1].id);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const down = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (!swipe || (e.target as HTMLElement).closest("input, button, select, a")) return;
    e.currentTarget.setPointerCapture?.(e.pointerId);
    drag.current = { x: e.clientX, y: e.clientY };
  };
  const move = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (!drag.current) return;
    const delta = e.clientX - drag.current.x;
    if (Math.abs(e.clientY - drag.current.y) > Math.abs(delta)) return;
    setDx(delta);
  };
  const up = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (!drag.current) return;
    const delta = e.clientX - drag.current.x;
    const dy = e.clientY - drag.current.y;
    drag.current = null;
    setDx(0);
    if (Math.abs(dy) > Math.abs(delta)) return;
    if (delta > SWIPE && category) accept();
    else if (delta < -SWIPE) next(false);
  };

  const left = cards ? cards.length - index : 0;
  const done = cards !== null && !card;

  return (
    <Dialog
      open={open}
      onClose={onClose}
      wide
      title={
        <>
          {t("Review")}
          {cards && <Badge className="ml-1">{t("{n} left", { n: left })}</Badge>}
        </>
      }
      footer={
        card ? (
          <>
            <Button icon={<ArrowLeft className="size-3.5" />} onClick={undo} disabled={!history.length} className="mr-auto" aria-label={t("Back")}>
              <span className="max-md:sr-only">{t("Back")}</span>
            </Button>
            <div className="flex min-w-0 flex-1 gap-2">
              <Button className="min-w-0 grow basis-0" icon={<Clock className="size-3.5" />} onClick={() => next(false)}>
                <span className="truncate">{t("Later")}</span>
              </Button>
              <Button className="min-w-0 grow basis-0" variant="primary" icon={<Check className="size-3.5" />} loading={busy} disabled={!category} onClick={accept}>
                <span className="truncate">{t("Apply")}</span>
              </Button>
            </div>
          </>
        ) : (
          <Button variant="primary" onClick={onClose}>
            {t("Close")}
          </Button>
        )
      }
    >
      {cards === null ? (
        <p className="py-10 text-center text-body text-muted">{t("Loading…")}</p>
      ) : done ? (
        <div className="flex flex-col items-center gap-2 py-10 text-center">
          <Check className="size-6 text-pos" />
          <p className="text-body font-medium">{history.length === 0 ? t("Nothing to review") : history.some((h) => h.decided) ? t("All reviewed") : t("All skipped")}</p>
        </div>
      ) : (
        card && (
          <div
            onPointerDown={down}
            onPointerMove={move}
            onPointerUp={up}
            onPointerCancel={() => {
              drag.current = null;
              setDx(0);
            }}
            style={{
              transform: `translateX(${dx}px)`,
              opacity: Math.max(0.4, 1 - Math.abs(dx) / (SWIPE * 4.5)),
              transition: drag.current ? "none" : "transform 200ms ease-out, opacity 200ms ease-out",
            }}
            className="flex touch-pan-y flex-col gap-4 rounded-xl border border-line bg-panel p-4"
          >
            <ul className="divide-y divide-line rounded-lg border border-line text-body">
              {card.samples.map((s, i) => (
                <li key={i} className="flex items-start gap-3 px-3 py-2 touch:gap-4 touch:py-3">
                  <span className="tabular shrink-0 whitespace-nowrap text-muted">{date(s.date)}</span>
                  <span className="min-w-0 flex-1 truncate" title={[s.counterparty, s.purpose].filter(Boolean).join(" · ")}>
                    {s.counterparty && <span className="font-bold">{s.counterparty}</span>}
                    {s.counterparty && s.purpose && " · "}
                    {s.purpose || (!s.counterparty && "–")}
                  </span>
                  <span className="tabular shrink-0">{money(s.amount_cents, "EUR", { sign: true })}</span>
                </li>
              ))}
            </ul>
            <Field label={t("Name")}>
              <Input ref={rename} value={name} onChange={(e) => setName(e.target.value)} aria-label={t("Name")} placeholder={t("No name available")} />
            </Field>
            <div className="flex flex-col gap-2">
              <span className="text-xs font-medium text-muted">{t("Category")}</span>
              <div className="flex flex-col gap-2 md:flex-row md:flex-wrap">
                {options.map((c) => (
                  <button
                    key={c.id}
                    type="button"
                    onClick={() => setCategory(c.id)}
                    aria-pressed={category === c.id}
                    className={cx(
                      "flex items-center gap-2 rounded-md border px-3 py-1.5 text-body touch:min-h-12 touch:px-4 touch:py-2",
                      category === c.id ? "border-fg bg-subtle" : "border-line hover:bg-subtle",
                    )}
                  >
                    <CategoryDot color={c.color} />
                    {categoryName(c)}
                  </button>
                ))}
              </div>
              <div ref={picker}>
                <PickSelect
                  value={category && !options.some((o) => o.id === category) ? category : ""}
                  placeholder={t("Other category…")}
                  options={categoryOptions(categories, [kind, "transfer"])}
                  onChange={(v) => setCategory(v || null)}
                  aria-label={t("Other category…")}
                />
              </div>
            </div>
          </div>
        )
      )}
    </Dialog>
  );
}
