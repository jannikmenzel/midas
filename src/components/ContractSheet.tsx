import { useCallback, useEffect, useState } from "react";
import { Link2, Plus, Unlink } from "lucide-react";
import { api, errorMessage, type Account, type Category, type Contract, type ContractInput, type Frequency, type NoticeUnit, type Transaction } from "../lib/api";
import { centsToInput, date, parseMoney, todayIso } from "../lib/format";
import { t } from "../lib/i18n";
import { categoryOptions, FREQUENCIES } from "../lib/labels";
import { dataChanged, useDataChanged } from "../lib/nav";
import { Amount, Button, DateInput, Field, IconButton, Input, PickSelect, Sheet, useToast } from "./ui";
import { DeleteButton } from "./DeleteButton";
import { TransactionSheet, type TransactionTarget } from "./TransactionSheet";

export type ContractDraft = Partial<ContractInput> & { name: string };
export type ContractTarget = Contract | { draft: ContractDraft } | null;

interface Form {
  kind: "cost" | "income";
  name: string;
  amount: string;
  frequency: Frequency;
  interval_days: string;
  first_due: string;
  category_id: string;
  account_id: string;
  match_counterparty: string;
  start_date: string;
  min_term_months: string;
  renewal_months: string;
  notice_value: string;
  notice_unit: NoticeUnit;
  status: Contract["status"];
  end_date: string;
  contract_number: string;
  customer_number: string;
  note: string;
}

const num = (v: number | null | undefined) => (v === null || v === undefined ? "" : String(v));
const int = (v: string) => (v.trim() === "" ? null : Math.max(0, Math.round(Number(v))) || null);

function toForm(c: Partial<ContractInput> & { name: string; variable?: boolean }): Form {
  return {
    kind: (c.amount_cents ?? 0) > 0 ? "income" : "cost",
    name: c.name,
    amount: c.amount_cents && !c.variable ? centsToInput(Math.abs(c.amount_cents)) : "",
    frequency: c.frequency ?? "monthly",
    interval_days: num(c.interval_days),
    first_due: c.first_due ?? todayIso(),
    category_id: c.category_id ?? "",
    account_id: c.account_id ?? "",
    match_counterparty: c.match_counterparty ?? "",
    start_date: c.start_date ?? "",
    min_term_months: num(c.min_term_months),
    renewal_months: num(c.renewal_months),
    notice_value: num(c.notice_value),
    notice_unit: c.notice_unit ?? "months",
    status: c.status ?? "active",
    end_date: c.end_date ?? "",
    contract_number: c.contract_number ?? "",
    customer_number: c.customer_number ?? "",
    note: c.note ?? "",
  };
}

function Payments({ contract, onOpen, onAdd }: { contract: Contract; onOpen: (tx: Transaction) => void; onAdd: () => void }) {
  const toast = useToast();
  const [items, setItems] = useState<Transaction[]>([]);
  const load = useCallback(() => {
    api
      .listTransactions({ contract_id: contract.id, limit: 100 })
      .then((page) => setItems(page.items))
      .catch(() => setItems([]));
  }, [contract.id]);
  useEffect(load, [load]);
  useDataChanged(load);

  const run = async <T,>(action: Promise<T>, done?: (result: T) => string) => {
    try {
      const result = await action;
      if (done) toast.success(done(result));
      dataChanged();
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };
  const unlink = (tx: Transaction) => run(api.bulkEdit({ ids: [tx.id], set_contract: true, contract_id: null }));
  const linkMatching = () => run(api.linkContractTransactions(contract.id), (n) => (n === 1 ? t("1 payment linked") : t("{n} payments linked", { n })));

  return (
    <div className="flex flex-col gap-2 border-t border-line pt-4">
      <div className="flex gap-3">
        {contract.match_counterparty && (
          <Button size="sm" icon={<Link2 className="size-3.5" />} onClick={linkMatching} className="flex-1">
            {t("Link matching")}
          </Button>
        )}
        <Button size="sm" icon={<Plus className="size-3.5" />} onClick={onAdd} className="flex-1">
          {t("Add")}
        </Button>
      </div>
      {items.length === 0 ? (
        <p className="text-xs text-muted">{t("No payments linked yet.")}</p>
      ) : (
        <ul className="divide-y divide-line rounded-md border border-line">
          {items.map((tx) => (
            <li key={tx.id} className="group flex items-center gap-1 pr-1">
              <button
                type="button"
                onClick={() => onOpen(tx)}
                className="grid min-w-0 flex-1 grid-cols-[minmax(0,1fr)_auto] items-center gap-3 px-3 py-2 text-left text-body hover:bg-subtle md:grid-cols-[auto_minmax(0,1fr)_auto] md:py-1.5"
              >
                <span className="tabular text-muted max-md:hidden">{date(tx.date)}</span>
                <span className="min-w-0">
                  <span className="block truncate">{tx.name || tx.counterparty || tx.purpose}</span>
                  <span className="tabular block text-xs text-muted md:hidden">{date(tx.date)}</span>
                </span>
                <Amount cents={tx.amount_cents} className="text-right" />
              </button>
              <IconButton label={t("Remove from contract")} onClick={() => unlink(tx)} className="opacity-0 group-hover:opacity-100 focus-visible:opacity-100 touch:opacity-100">
                <Unlink className="size-3.5" />
              </IconButton>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

export function ContractSheet({
  target,
  categories,
  accounts,
  onClose,
}: {
  target: ContractTarget;
  categories: Category[];
  accounts: Account[];
  onClose: () => void;
}) {
  const toast = useToast();
  const existing = target && "id" in target ? target : null;
  const [form, setForm] = useState<Form>(toForm({ name: "" }));
  const [saving, setSaving] = useState(false);
  const [payment, setPayment] = useState<TransactionTarget>(null);

  useEffect(() => {
    if (!target) return;
    if ("id" in target) setForm(toForm(target));
    else setForm(toForm(target.draft));
  }, [target]);

  const set = <K extends keyof Form>(key: K, value: Form[K]) => setForm((f) => ({ ...f, [key]: value }));

  const save = async () => {
    const parsed = parseMoney(form.amount);
    if (form.amount.trim() && parsed === null) {
      toast.error(t("Enter a valid amount"));
      return;
    }
    const cents = parsed ?? 0;
    setSaving(true);
    try {
      await api.saveContract({
        id: existing?.id ?? null,
        name: form.name,
        category_id: form.category_id || null,
        account_id: form.account_id || null,
        amount_cents: form.kind === "cost" ? -Math.abs(cents) : Math.abs(cents),
        frequency: form.frequency,
        interval_days: form.frequency === "custom" ? int(form.interval_days) : null,
        first_due: form.start_date || form.first_due,
        start_date: form.start_date || null,
        min_term_months: int(form.min_term_months),
        renewal_months: form.renewal_months.trim() === "" ? null : Math.max(0, Math.round(Number(form.renewal_months))),
        notice_value: int(form.notice_value),
        notice_unit: form.notice_value ? form.notice_unit : null,
        status: form.status,
        end_date: form.end_date || null,
        contract_number: form.contract_number || null,
        customer_number: form.customer_number || null,
        match_counterparty: form.match_counterparty || null,
        note: form.note || null,
      });
      toast.success(existing ? t("Contract saved") : t("Contract added"));
      dataChanged();
      onClose();
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      setSaving(false);
    }
  };

  const addPayment = () =>
    existing &&
    setPayment({
      new: true,
      account_id: existing.account_id ?? undefined,
      contract_id: existing.id,
      amount_cents: existing.amount_cents,
      counterparty: existing.match_counterparty ?? undefined,
      category_id: existing.category_id ?? undefined,
    });

  return (
    <>
      <Sheet
        open={target !== null}
        onClose={onClose}
        title={existing ? existing.name : t("New contract")}
        footer={
          <>
            {existing && (
              <div className="mr-auto">
                <DeleteButton
                  onConfirm={async () => {
                    await api.deleteContract(existing.id);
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
          <Field label={t("Type")}>
            <PickSelect
              options={[
                { value: "cost", label: t("Cost") },
                { value: "income", label: t("Income") },
              ]}
              value={form.kind}
              onChange={(v) => set("kind", v as typeof form.kind)}
            />
          </Field>
          <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
            <Field label={t("Name")} className="col-span-2 sm:col-span-3">
              <Input autoFocus value={form.name} onChange={(e) => set("name", e.target.value)} placeholder={t("e.g. Mobile phone")} />
            </Field>
            <Field label={t("Amount")}>
              <Input inputMode="decimal" value={form.amount} onChange={(e) => set("amount", e.target.value)} placeholder="0,00" className="tabular text-right" />
            </Field>
            <Field label={t("Frequency")} className="sm:col-span-2">
              <div className="flex gap-2">
                <PickSelect
                  value={form.frequency}
                  onChange={(v) => set("frequency", v as Frequency)}
                  options={Object.entries(FREQUENCIES).map(([value, label]) => ({ value, label }))}
                  className="min-w-0 flex-1"
                />
                {form.frequency === "custom" && (
                  <Input
                    type="number"
                    min={1}
                    value={form.interval_days}
                    onChange={(e) => set("interval_days", e.target.value)}
                    aria-label={t("days")}
                    placeholder="30"
                    className="tabular w-16 shrink-0 text-right touch:w-20"
                  />
                )}
              </div>
            </Field>
            <Field label={t("Category")} className="col-span-2">
              <PickSelect value={form.category_id} onChange={(v) => set("category_id", v)} options={categoryOptions(categories, [form.kind === "cost" ? "expense" : "income", "transfer"], t("Uncategorized"))} />
            </Field>
            <Field label={t("Account")} className="col-span-2">
              <PickSelect
                value={form.account_id}
                onChange={(v) => set("account_id", v)}
                options={[{ value: "", label: t("None") }, ...accounts.filter((a) => !a.archived).map((a) => ({ value: a.id, label: a.name, color: a.color }))]}
              />
            </Field>
            <Field label={form.kind === "income" ? t("From") : t("Recipient")} className="col-span-2">
              <Input value={form.match_counterparty} onChange={(e) => set("match_counterparty", e.target.value)} placeholder={t("e.g. Telekom")} />
            </Field>
            <Field label={t("Status")} className={form.status === "cancelled" ? "col-span-2" : "col-span-2 sm:col-span-4"}>
              <PickSelect
                value={form.status}
                onChange={(v) => set("status", v as Contract["status"])}
                options={[
                  { value: "active", label: t("Active") },
                  { value: "paused", label: t("Paused") },
                  { value: "cancelled", label: t("Cancelled") },
                ]}
              />
            </Field>
            {form.status === "cancelled" && (
              <Field label={t("Ends on")} className="col-span-2">
                <DateInput value={form.end_date} onChange={(v) => set("end_date", v)} />
              </Field>
            )}
          </div>

          {existing && <Payments contract={existing} onOpen={setPayment} onAdd={addPayment} />}
        </div>
      </Sheet>
      <TransactionSheet target={payment} accounts={accounts} categories={categories} onClose={() => setPayment(null)} />
    </>
  );
}
