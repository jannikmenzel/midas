import { useEffect, useState } from "react";
import { Plus } from "lucide-react";
import { api, errorMessage, type Account, type Price, type Security, type SecurityInput, type SecurityKind, type Trade, type TradeKind } from "../lib/api";
import { centsToInput, date, money, parseMoney, todayIso } from "../lib/format";
import { t } from "../lib/i18n";
import { SECURITY_KINDS, TRADE_KINDS } from "../lib/labels";
import { dataChanged } from "../lib/nav";
import { MICROS, parseDecimal, price, QTY, quantity, toInput } from "../lib/units";
import { Button, CurrencySelect, DateInput, Field, Input, PickSelect, Sheet, Textarea, useToast } from "./ui";
import { DeleteButton, DeleteIcon } from "./DeleteButton";

export type SecurityTarget = Security | { new: true } | null;

function emptySecurity(): SecurityInput {
  return { name: "", isin: null, symbol: null, kind: "etf", currency: "EUR" };
}

function Prices({ security }: { security: Security }) {
  const toast = useToast();
  const [items, setItems] = useState<Price[]>([]);
  const [day, setDay] = useState(todayIso());
  const [value, setValue] = useState("");
  const load = () => api.listPrices(security.id).then(setItems).catch((e) => toast.error(errorMessage(e)));
  useEffect(() => {
    load();
  }, [security.id]);
  const add = async () => {
    const micros = parseDecimal(value, 6);
    if (!micros || micros <= 0) return toast.error(t("Enter a price"));
    try {
      await api.savePrice(security.id, day, micros);
      setValue("");
      await load();
      dataChanged();
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };
  return (
    <div className="flex flex-col gap-2">
      <div className="grid grid-cols-[minmax(0,1fr)_minmax(0,1fr)_auto] items-end gap-2">
        <Field label={t("Date")}>
          <DateInput value={day} onChange={setDay} />
        </Field>
        <Field label={t("Price per unit")}>
          <Input inputMode="decimal" value={value} onChange={(e) => setValue(e.target.value)} placeholder="0,00" />
        </Field>
        <Button icon={<Plus className="size-3.5" />} onClick={add}>
          {t("Add")}
        </Button>
      </div>
      <ul className="divide-y divide-line rounded-md border border-line">
        {items.length === 0 && <li className="px-3 py-2 text-xs text-muted">{t("No prices yet. Without prices, the last order price is used.")}</li>}
        {items.slice(0, 12).map((p) => (
          <li key={p.date} className="flex items-center gap-2 px-3 py-1.5 text-body">
            <span className="text-muted">{date(p.date)}</span>
            {p.source !== "manual" && <span className="text-2xs text-muted">{p.source}</span>}
            <span className="tabular ml-auto">{price(p.price_micros, security.currency)}</span>
            <DeleteIcon onConfirm={() => api.deletePrice(security.id, p.date).then(load).then(dataChanged)} />
          </li>
        ))}
      </ul>
    </div>
  );
}

export function SecuritySheet({ target, onClose, onSaved }: { target: SecurityTarget; onClose: () => void; onSaved?: (id: string) => void }) {
  const toast = useToast();
  const existing = target && "id" in target ? target : null;
  const [form, setForm] = useState<SecurityInput>(emptySecurity());
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (!target) return;
    setForm(existing ?? emptySecurity());
  }, [target]);

  const set = <K extends keyof SecurityInput>(key: K, value: SecurityInput[K]) => setForm((f) => ({ ...f, [key]: value }));

  const save = async () => {
    setSaving(true);
    try {
      const id = await api.saveSecurity(form);
      toast.success(existing ? t("Security saved") : t("Security added"));
      dataChanged();
      onSaved?.(id);
      onClose();
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Sheet
      open={target !== null}
      onClose={onClose}
      title={existing ? existing.name : t("New security")}
      footer={
        <>
          {existing && (
            <div className="mr-auto">
              <DeleteButton
                onConfirm={async () => {
                  await api.deleteSecurity(existing.id);
                  dataChanged();
                  onClose();
                }}
              />
            </div>
          )}
          <Button onClick={onClose} className="max-md:hidden">{t("Cancel")}</Button>
          <Button variant="primary" loading={saving} onClick={save}>
            {t("Save")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
          <Field label={t("Name")} className="col-span-2">
            <Input autoFocus value={form.name} onChange={(e) => set("name", e.target.value)} placeholder={t("e.g. MSCI World ETF")} />
          </Field>
          <Field label="ISIN" className="sm:col-span-2">
            <Input value={form.isin ?? ""} onChange={(e) => set("isin", e.target.value || null)} placeholder="IE00B4L5Y983" />
          </Field>
          <Field label={t("Type")} className="sm:col-span-2">
            <PickSelect value={form.kind} onChange={(v) => set("kind", v as SecurityKind)} options={Object.entries(SECURITY_KINDS).map(([value, label]) => ({ value, label }))} />
          </Field>
          <Field label={t("Currency")}>
            <CurrencySelect value={form.currency} onChange={(e) => set("currency", e.target.value)} />
          </Field>
          <Field label={t("Ticker")}>
            <Input value={form.symbol ?? ""} onChange={(e) => set("symbol", e.target.value || null)} placeholder="EUNL.DE" />
          </Field>
        </div>
        {existing && (
          <Field label={t("Prices")}>
            <Prices security={existing} />
          </Field>
        )}
      </div>
    </Sheet>
  );
}

export type TradeTarget = Trade | { new: true; security_id?: string; account_id?: string } | null;

interface TradeForm {
  kind: TradeKind;
  security_id: string;
  account_id: string;
  date: string;
  quantity: string;
  price: string;
  amount: string;
  fees: string;
  taxes: string;
  note: string;
}

export function TradeSheet({
  target,
  securities,
  accounts,
  onClose,
  onNewSecurity,
}: {
  target: TradeTarget;
  securities: Security[];
  accounts: Account[];
  onClose: () => void;
  onNewSecurity: () => void;
}) {
  const toast = useToast();
  const existing = target && "id" in target ? target : null;
  const depots = accounts.filter((a) => !a.archived && (a.kind === "depot" || a.kind === "crypto"));
  const [form, setForm] = useState<TradeForm | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (!target) return;
    if ("id" in target) {
      setForm({
        kind: target.kind,
        security_id: target.security_id,
        account_id: target.account_id,
        date: target.date,
        quantity: toInput(target.quantity, QTY, 8),
        price: toInput(target.price_micros, MICROS, 6),
        amount: target.amount_cents ? centsToInput(target.amount_cents) : "",
        fees: target.fees_cents ? centsToInput(target.fees_cents) : "",
        taxes: target.taxes_cents ? centsToInput(target.taxes_cents) : "",
        note: target.note ?? "",
      });
    } else {
      setForm({
        kind: "buy",
        security_id: target.security_id ?? securities[0]?.id ?? "",
        account_id: target.account_id ?? depots[0]?.id ?? "",
        date: todayIso(),
        quantity: "",
        price: "",
        amount: "",
        fees: "",
        taxes: "",
        note: "",
      });
    }
  }, [target]);

  if (!form) return null;
  const set = <K extends keyof TradeForm>(key: K, value: TradeForm[K]) => setForm((f) => (f ? { ...f, [key]: value } : f));
  const security = securities.find((s) => s.id === form.security_id);
  const currency = security?.currency ?? "EUR";
  const qty = parseDecimal(form.quantity, 8) ?? 0;
  const unit = parseDecimal(form.price, 6) ?? 0;
  const fees = parseMoney(form.fees) ?? 0;
  const taxes = parseMoney(form.taxes) ?? 0;
  const gross = Math.round((qty * unit) / 1e12);
  const total = form.kind === "buy" ? gross + fees : form.kind === "sell" ? gross - fees - taxes : (parseMoney(form.amount) ?? 0) - taxes - fees;

  const save = async () => {
    setSaving(true);
    try {
      await api.saveTrade({
        id: existing?.id ?? null,
        account_id: form.account_id,
        security_id: form.security_id,
        date: form.date,
        kind: form.kind,
        quantity: form.kind === "dividend" ? 0 : qty,
        price_micros: form.kind === "buy" || form.kind === "sell" ? unit : 0,
        amount_cents: form.kind === "dividend" ? Math.abs(parseMoney(form.amount) ?? 0) : 0,
        fees_cents: Math.abs(fees),
        taxes_cents: Math.abs(taxes),
        note: form.note || null,
      });
      toast.success(existing ? t("Order saved") : t("Order added"));
      dataChanged();
      onClose();
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Sheet
      open={target !== null}
      onClose={onClose}
      title={existing ? `${TRADE_KINDS[existing.kind]} · ${existing.security_name}` : t("New order")}
      footer={
        <>
          {existing && (
            <div className="mr-auto">
              <DeleteButton
                onConfirm={async () => {
                  await api.deleteTrade(existing.id);
                  dataChanged();
                  onClose();
                }}
              />
            </div>
          )}
          <Button onClick={onClose} className="max-md:hidden">{t("Cancel")}</Button>
          <Button variant="primary" loading={saving} disabled={!form.security_id || !form.account_id} onClick={save}>
            {t("Save")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <Field label={t("Type")}>
          <PickSelect options={Object.entries(TRADE_KINDS).map(([value, label]) => ({ value, label }))} value={form.kind} onChange={(v) => set("kind", v as TradeKind)} />
        </Field>
        <Field label={t("Security")}>
          <div className="flex gap-2">
            <PickSelect
              value={form.security_id}
              onChange={(v) => set("security_id", v)}
              placeholder={t("Choose…")}
              options={securities.map((s) => ({ value: s.id, label: s.name, description: [s.isin, SECURITY_KINDS[s.kind]].filter(Boolean).join(" · ") }))}
            />
            <Button icon={<Plus className="size-3.5" />} onClick={onNewSecurity} aria-label={t("New security")} />
          </div>
        </Field>
        <div className="grid grid-cols-2 gap-3">
          <Field label={t("Depot")}>
            <PickSelect value={form.account_id} onChange={(v) => set("account_id", v)} placeholder={t("Choose…")} options={depots.map((a) => ({ value: a.id, label: a.name, color: a.color }))} />
          </Field>
          <Field label={t("Date")}>
            <DateInput value={form.date} onChange={(v) => set("date", v)} />
          </Field>
        </div>
        <div className="flex flex-wrap gap-3">
          {(form.kind === "buy" || form.kind === "sell") && (
            <>
              <Field label={t("Quantity")} className="min-w-28 flex-1">
                <Input inputMode="decimal" value={form.quantity} onChange={(e) => set("quantity", e.target.value)} placeholder="0" className="tabular text-right" />
              </Field>
              <Field label={t("Price per unit")} className="min-w-28 flex-1">
                <Input inputMode="decimal" value={form.price} onChange={(e) => set("price", e.target.value)} placeholder="0,00" className="tabular text-right" />
              </Field>
            </>
          )}
          {form.kind === "dividend" && (
            <Field label={t("Gross amount")} className="min-w-28 flex-1">
              <Input inputMode="decimal" value={form.amount} onChange={(e) => set("amount", e.target.value)} placeholder="0,00" className="tabular text-right" />
            </Field>
          )}
          {form.kind === "split" && (
            <Field label={t("New units per old unit")} hint={t("4 for a 4:1 split, 0.5 for a reverse split.")} className="min-w-28 flex-1">
              <Input inputMode="decimal" value={form.quantity} onChange={(e) => set("quantity", e.target.value)} placeholder="4" className="tabular text-right" />
            </Field>
          )}
          {form.kind !== "split" && (
            <Field label={t("Fees")} className="min-w-28 flex-1">
              <Input inputMode="decimal" value={form.fees} onChange={(e) => set("fees", e.target.value)} placeholder="0,00" className="tabular text-right" />
            </Field>
          )}
          {(form.kind === "sell" || form.kind === "dividend") && (
            <Field label={t("Taxes")} className="min-w-28 flex-1">
              <Input inputMode="decimal" value={form.taxes} onChange={(e) => set("taxes", e.target.value)} placeholder="0,00" className="tabular text-right" />
            </Field>
          )}
        </div>
        {form.kind !== "split" && (
          <div className="flex items-center justify-between rounded-md bg-subtle px-3 py-2 text-body">
            <span className="text-muted">{form.kind === "buy" ? t("Total cost") : t("Net proceeds")}</span>
            <span className="tabular font-medium">{money(total, currency)}</span>
          </div>
        )}
        {security && (form.kind === "buy" || form.kind === "sell") && qty > 0 && unit > 0 && (
          <p className="text-xs text-muted">
            {quantity(qty)} × {price(unit, currency)}
          </p>
        )}
        <Field label={t("Note")}>
          <Textarea rows={2} value={form.note} onChange={(e) => set("note", e.target.value)} />
        </Field>
      </div>
    </Sheet>
  );
}
