import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Check, Copy, Plus, Wand2 } from "lucide-react";
import { api, errorMessage, type Account, type Category, type CategoryInput, type CategoryKind, type ImportLogEntry, type McpAccess, type McpSetup, type Rule, type RuleInput } from "../lib/api";
import { centsToInput, iban, money, parseMoney, relativeTime } from "../lib/format";
import { useAsync, useQuery } from "../lib/hooks";
import { IMPORTS_PAGE_SIZE, queries, type Query } from "../lib/queries";
import { useDesktop } from "../lib/platform";
import { LANGUAGES, lang, t } from "../lib/i18n";
import { ACCOUNT_KINDS, categoryName, categoryOptions, DEFAULT_COLOR } from "../lib/labels";
import { dataChanged, notifyUpdateChecked, useApp, useDataChanged, type Theme } from "../lib/nav";
import { AccountSheet, ColorPicker, type AccountTarget } from "../components/AccountSheet";
import { DeleteButton } from "../components/DeleteButton";
import { UpdateNotes, useUpdate } from "../components/Update";
import { BankAutoToggle } from "../components/BankSync";
import { SyncCard } from "../components/SyncCard";
import { WealthfolioCard } from "../components/Wealthfolio";
import { BIOMETRICS, PIN_CHANGED, PIN_LENGTH, PinInput, PinScreen, usePinCooldown } from "../components/LockScreen";
import { useBackClose, useEscape } from "../components/overlay";
import { Amount, Badge, Button, Card, CategoryDot, Dialog, Empty, ErrorNote, Field, IbanInput, Input, PageHeader, PickSelect, Section, Select, Tabs, Toggle, useToast } from "../components/ui";

type Tab = "general" | "accounts" | "categories" | "rules";

function HeaderAction({ slot, children }: { slot: HTMLElement | null; children: ReactNode }) {
  return (
    <>
      {slot && createPortal(<div className="max-sm:hidden">{children}</div>, slot)}
      <div className="sm:hidden">{children}</div>
    </>
  );
}

function useData<T>(query: Query<T>) {
  const state = useQuery(query);
  useDataChanged(state.reload);
  return state;
}

function General() {
  const toast = useToast();
  const { settings, reloadSettings, theme, setTheme } = useApp();
  const update = async (patch: Partial<typeof settings>) => {
    try {
      await api.saveSettings({ ...settings, ...patch });
      await reloadSettings();
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };
  return (
    <div className="flex flex-col gap-4">
      <Card title={t("General")}>
        <div className="flex flex-col gap-6 p-4">
          <Section title={t("Appearance")}>
            <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
              <Field label={t("Language")}>
                <Select value={lang()} onChange={(e) => update({ language: e.target.value })}>
                  {LANGUAGES.map((l) => (
                    <option key={l.value} value={l.value}>
                      {l.label}
                    </option>
                  ))}
                </Select>
              </Field>
              <Field label={t("Theme")}>
                <Select value={theme} onChange={(e) => setTheme(e.target.value as Theme)}>
                  <option value="system">{t("Match system")}</option>
                  <option value="light">{t("Light")}</option>
                  <option value="dark">{t("Dark")}</option>
                </Select>
              </Field>
            </div>
          </Section>
          <Section title={t("Price service")}>
            <Toggle
              checked={settings.quotes_enabled}
              onChange={(v) => update({ quotes_enabled: v })}
              label={t("Fetch prices from Yahoo Finance")}
              hint={t("Daily prices for your securities, looked up by ISIN and updated on every start")}
              desktopHint
            />
          </Section>
          <BankAutoToggle />
        </div>
      </Card>
      <AppLockCard />
      <UpdatesCard checkUpdates={settings.check_updates} onCheckUpdates={(v) => update({ check_updates: v })} />
      <SyncCard />
      <WealthfolioCard />
      <McpCard />
    </div>
  );
}

type PinMode = "set" | "change" | "off";

function PinFlow({ mode, onClose, onDone }: { mode: PinMode; onClose: () => void; onDone: (enabled: boolean) => void }) {
  const toast = useToast();
  const steps = mode === "off" ? (["current"] as const) : mode === "change" ? (["current", "new", "repeat"] as const) : (["new", "repeat"] as const);
  const [step, setStep] = useState(0);
  const [values, setValues] = useState({ current: "", new: "", repeat: "" });
  const [wrong, setWrong] = useState(false);
  const [busy, setBusy] = useState(false);
  const [cooling, checkCooldown] = usePinCooldown();
  const key = steps[step];
  useEscape(true, onClose);
  useBackClose(true, onClose);

  const save = async (current: string | null, pin: string | null) => {
    try {
      const on = await api.setPin(current, pin);
      window.dispatchEvent(new CustomEvent(PIN_CHANGED, { detail: on }));
      toast.success(!on ? t("App lock turned off") : mode === "set" ? t("Midas is now protected") : t("Your new PIN is active"));
      onDone(on);
    } catch (e) {
      toast.error(errorMessage(e));
      setValues({ current: "", new: "", repeat: "" });
      setStep(0);
      setBusy(false);
    }
  };

  const fail = (field: keyof typeof values) => {
    setValues((v) => ({ ...v, [field]: "" }));
    setWrong(true);
    setBusy(false);
  };

  const submit = async (next: typeof values) => {
    setBusy(true);
    if (key === "current") {
      const ok = await api.unlock(next.current).catch(() => false);
      if (!ok) {
        fail("current");
        return checkCooldown();
      }
      if (mode === "off") return save(next.current, null);
    }
    if (key === "repeat") {
      if (next.repeat !== next.new) return fail("repeat");
      return save(mode === "change" ? next.current : null, next.new);
    }
    setStep(step + 1);
    setBusy(false);
  };

  const label = key === "current" ? t("Current PIN") : key === "new" ? t("New PIN") : t("Repeat PIN");
  const title = mode === "off" ? t("Turn off app lock") : mode === "change" ? t("Change PIN") : t("Set PIN");

  return createPortal(
    <PinScreen title={title} className="anim-pop fixed inset-0 z-50 bg-bg">
      <PinInput
        key={key}
        label={label}
        value={values[key]}
        autoFocus
        invalid={wrong || (key === "current" && cooling)}
        disabled={key === "current" && cooling}
        onChange={(value) => {
          if (busy) return;
          const next = { ...values, [key]: value };
          setValues(next);
          setWrong(false);
          if (value.length === PIN_LENGTH) submit(next);
        }}
      />
      <Button className="w-full" onClick={onClose}>
        {t("Cancel")}
      </Button>
    </PinScreen>,
    document.body,
  );
}

function AppLockCard() {
  const toast = useToast();
  const status = useAsync(() => api.pinEnabled(), []);
  const [mode, setMode] = useState<PinMode | null>(null);
  const enabled = status.data ?? false;
  const bio = useAsync(() => api.biometricsStatus(), [enabled]);
  const switchBio = async (on: boolean) => {
    try {
      const now = await api.setBiometrics(on);
      bio.setData({ available: true, enabled: now });
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };
  return (
    <Card title={t("App lock")} actions={enabled && <Badge tone="pos">{t("On")}</Badge>}>
      <div className="flex flex-col gap-4 p-4">
        <div className="flex items-start justify-between gap-4 max-sm:flex-col">
          <span className="flex flex-col">
            <span className="text-body">{t("Lock with PIN")}</span>
            <span className="text-xs text-muted">{t("A forgotten PIN cannot be reset. Keep it somewhere safe.")}</span>
          </span>
          <div className="flex w-full flex-col gap-2 sm:w-auto sm:flex-row">
            {enabled ? (
              <>
                <Button className="w-full sm:w-auto" onClick={() => setMode("change")}>{t("Change PIN")}</Button>
                <Button className="w-full sm:w-auto" onClick={() => setMode("off")}>{t("Turn off")}</Button>
              </>
            ) : (
              <Button variant="primary" className="w-full sm:w-auto" onClick={() => setMode("set")} disabled={status.loading}>
                {t("Set PIN")}
              </Button>
            )}
          </div>
        </div>
        {enabled && bio.data?.available && <Toggle checked={bio.data.enabled} onChange={switchBio} label={t("Unlock with {method}", { method: BIOMETRICS })} />}
      </div>
      {mode && (
        <PinFlow
          mode={mode}
          onClose={() => setMode(null)}
          onDone={(on) => {
            setMode(null);
            status.setData(on);
          }}
        />
      )}
    </Card>
  );
}

function UpdatesCard({ checkUpdates, onCheckUpdates }: { checkUpdates: boolean; onCheckUpdates: (v: boolean) => void }) {
  const toast = useToast();
  const state = useUpdate();
  const [checking, setChecking] = useState(false);
  const check = async () => {
    setChecking(true);
    try {
      const release = await api.checkUpdate();
      notifyUpdateChecked(release);
      if (!release) toast.success(t("Midas is up to date"));
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      setChecking(false);
    }
  };
  return (
    <Card title={t("Updates")} actions={state.current && <Badge>{t("Version {current}", { current: state.current })}</Badge>}>
      <div className="flex flex-col gap-4 p-4">
        <Toggle
          checked={checkUpdates}
          onChange={onCheckUpdates}
          label={t("Check for updates automatically")}
          hint={t("Checks GitHub for new releases at startup and every six hours")}
          desktopHint
        />
        <div>
          <Button className="w-full sm:w-auto" loading={checking} onClick={check}>
            {t("Check now")}
          </Button>
        </div>
        <UpdateNotes update={state} />
      </div>
    </Card>
  );
}

function McpCard() {
  const toast = useToast();
  const [setup, setSetup] = useState<McpSetup | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [installing, setInstalling] = useState(false);
  const load = () =>
    api
      .mcpSetup()
      .then((s) => {
        setSetup(s);
        setError(null);
      })
      .catch((e) => setError(errorMessage(e)));
  useEffect(() => {
    load();
  }, []);
  const install = async () => {
    setInstalling(true);
    try {
      await api.mcpInstallClaudeDesktop();
      await load();
      toast.success(t("Added to Claude Desktop. Restart Claude Desktop to use it."));
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      setInstalling(false);
    }
  };
  if (!setup && !error) return null;
  const s = setup;
  return (
    <Card title={t("MCP server")} actions={s && (s.server_exists ? <Badge tone="pos">{t("Available")}</Badge> : <Badge tone="warn">{t("Not found")}</Badge>)}>
      <div className="flex flex-col gap-4 p-4">
        {error && <ErrorNote message={error} />}
        {s && !s.server_exists && (
          <p className="text-xs text-warn">{t("midas-mcp was not found next to the app. In development, build it with: cargo build --bin midas-mcp")}</p>
        )}
        <McpAccessSection />
        {s && (
          <>
            <Section title="Claude Desktop">
              <div className="flex flex-wrap items-center gap-3">
                <Button variant={s.desktop_configured ? undefined : "primary"} className="w-full sm:w-auto" loading={installing} disabled={!s.server_exists} onClick={install}>
                  {s.desktop_configured ? t("Add again") : t("Add to Claude Desktop")}
                </Button>
                {s.desktop_configured ? <Badge tone="pos">{t("Configured")}</Badge> : <Badge>{t("Not configured")}</Badge>}
              </div>
              <p className="text-xs text-muted">{t("Or add this to the configuration file yourself:")}</p>
              {s.desktop_config_path && (
                <code className="block text-xs text-muted" data-selectable>
                  {s.desktop_config_path}
                </code>
              )}
              <CopyBlock text={s.desktop_snippet} />
            </Section>
            <Section title="Claude Code">
              <p className="text-xs text-muted">{t("Run in the terminal:")}</p>
              <CopyBlock text={s.claude_code_command} />
            </Section>
          </>
        )}
      </div>
    </Card>
  );
}

function McpAccessSection() {
  const toast = useToast();
  const [access, setAccess] = useState<McpAccess | null>(null);
  useEffect(() => {
    api.getMcpAccess().then(setAccess).catch((e) => toast.error(errorMessage(e)));
  }, []);
  if (!access) return null;
  const update = async (patch: Partial<McpAccess>) => {
    const previous = access;
    const next = { ...access, ...patch };
    setAccess(next);
    try {
      setAccess(await api.saveMcpAccess(next));
    } catch (e) {
      setAccess(previous);
      toast.error(errorMessage(e));
    }
  };
  return (
    <Section title={t("Access")}>
      <Toggle
        checked={access.read_only}
        onChange={(v) => update({ read_only: v })}
        label={t("Read only")}
        hint={t("AI assistants can read your data but cannot create, change or delete anything.")}
      />
    </Section>
  );
}

function CopyBlock({ text }: { text: string }) {
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    await navigator.clipboard.writeText(text);
    setCopied(true);
    setTimeout(() => setCopied(false), 1500);
  };
  return (
    <div className="flex flex-col gap-2 sm:flex-row sm:items-start">
      <pre className="min-w-0 flex-1 overflow-x-auto rounded-md bg-subtle px-2.5 py-2 text-xs" data-selectable>
        {text}
      </pre>
      <Button className="w-full sm:w-auto" icon={copied ? <Check className="size-3.5" /> : <Copy className="size-3.5" />} onClick={copy}>
        {copied ? t("Copied") : t("Copy")}
      </Button>
    </div>
  );
}

function ImportLogRow({ log }: { log: ImportLogEntry }) {
  const toast = useToast();
  const rollback = async () => {
    try {
      await api.rollbackImport(log.id);
      dataChanged();
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };
  return (
    <li className="flex h-14 shrink-0 items-center gap-3 px-4">
      <span className="min-w-0 flex-1">
        <span className="block truncate text-body font-medium">
          {log.file_name || (log.source === "broker" ? t("Broker CSV") : log.source === "wealthfolio" ? "Wealthfolio" : log.source === "fints" ? t("Bank sync") : t("Bank CSV"))}
        </span>
        <span className="block truncate text-xs text-muted">
          {log.account_name} · {relativeTime(log.created_at)} · {log.source === "wealthfolio" ? t("{n} changes", { n: log.imported }) : t("{n} imported", { n: log.imported })}
          {log.duplicates > 0 && ` · ${t("{n} duplicates", { n: log.duplicates })}`}
        </span>
      </span>
      {log.source !== "wealthfolio" && <DeleteButton size="sm" label={t("Undo import")} onConfirm={rollback} collapse />}
    </li>
  );
}

function Accounts({ slot }: { slot: HTMLElement | null }) {
  const accounts = useData(queries.accounts());
  const imports = useData(queries.imports());
  const toast = useToast();
  const [sheet, setSheet] = useState<AccountTarget>(null);
  const [olderImports, setOlderImports] = useState<ImportLogEntry[]>([]);
  const [loadingMore, setLoadingMore] = useState(false);
  const desktop = useDesktop();
  const importScroller = useRef<HTMLDivElement>(null);
  const importMore = useRef<HTMLDivElement>(null);
  const loadingMoreRef = useRef(false);
  const pageVersion = useRef(0);
  const list = accounts.data ?? [];
  const importLogs = [...(imports.data?.items ?? []), ...olderImports];
  const hasMoreImports = Boolean(imports.data && importLogs.length < imports.data.total_count);

  useEffect(() => {
    pageVersion.current++;
    setOlderImports([]);
  }, [imports.data]);

  const loadMoreImports = useCallback(async () => {
    if (!hasMoreImports || loadingMoreRef.current) return;
    loadingMoreRef.current = true;
    setLoadingMore(true);
    const version = pageVersion.current;
    try {
      const page = await api.listImportsPage(IMPORTS_PAGE_SIZE, importLogs.length);
      if (pageVersion.current === version) setOlderImports((logs) => [...logs, ...page.items]);
    } catch (e) {
      if (pageVersion.current === version) toast.error(errorMessage(e));
    } finally {
      loadingMoreRef.current = false;
      setLoadingMore(false);
    }
  }, [hasMoreImports, importLogs.length, toast]);

  const clearImportLog = async () => {
    try {
      await api.clearImportLog();
      dataChanged();
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };

  useEffect(() => {
    const root = importScroller.current;
    const sentinel = importMore.current;
    if (!desktop || !root || !sentinel || !hasMoreImports || loadingMore || typeof IntersectionObserver === "undefined") return;
    const observer = new IntersectionObserver(([entry]) => {
      if (entry.isIntersecting) void loadMoreImports();
    }, { root });
    observer.observe(sentinel);
    return () => observer.disconnect();
  }, [desktop, hasMoreImports, loadingMore, loadMoreImports]);

  return (
    <div className="flex flex-col gap-4">
      <HeaderAction slot={slot}>
        <Button variant="primary" icon={<Plus className="size-3.5" />} className="w-full sm:w-auto" onClick={() => setSheet({ kind: "checking" })}>
          {t("Add account")}
        </Button>
      </HeaderAction>
      <Card>
        {list.length === 0 ? (
          <Empty title={t("No accounts yet")} />
        ) : (
          <ul className="divide-y divide-line">
            {list.map((a: Account) => (
              <li key={a.id}>
                <button type="button" onClick={() => setSheet(a)} className="group flex w-full items-center gap-3 px-4 py-2.5 text-left hover:bg-subtle">
                  <CategoryDot color={a.color} className="size-2.5" />
                  <span className="min-w-0 flex-1">
                    <span className="flex items-center gap-2 text-body font-medium">
                      {a.name}
                      {a.archived && <Badge>{t("Archived")}</Badge>}
                    </span>
                    <span className="block truncate text-xs text-muted">{[ACCOUNT_KINDS[a.kind], a.institution].filter(Boolean).join(" · ")}</span>
                  </span>
                  <Amount cents={a.balance_cents} currency={a.currency} signed={false} className="text-right text-body" />
                </button>
              </li>
            ))}
          </ul>
        )}
      </Card>
      <Card
        title={t("Import log")}
        actions={Boolean(imports.data?.total_count) && (
          <DeleteButton
            size="sm"
            label={t("Clear")}
            onConfirm={clearImportLog}
            variant="secondary"
            icon={null}
            armedClassName=""
          />
        )}
      >
        {imports.data === null ? null : importLogs.length ? (
          <>
            <div ref={importScroller} className="md:max-h-[17.5rem] md:overflow-y-auto md:overscroll-contain">
              <ul className="divide-y divide-line">
                {importLogs.map((log) => (
                  <ImportLogRow key={log.id} log={log} />
                ))}
              </ul>
              <div ref={importMore} className="hidden h-px md:block" />
            </div>
            {hasMoreImports && !desktop && (
              <div className="flex justify-center border-t border-line p-4">
                <Button onClick={() => void loadMoreImports()} loading={loadingMore} className="w-full sm:w-auto">
                  {t("Show more ({n} left)", { n: imports.data!.total_count - importLogs.length })}
                </Button>
              </div>
            )}
            {loadingMore && desktop && (
              <span role="status" className="block border-t border-line py-2 text-center text-xs text-muted">
                {t("Loading…")}
              </span>
            )}
          </>
        ) : (
          <Empty title={t("No imports yet")} />
        )}
      </Card>
      <AccountSheet target={sheet} onClose={() => setSheet(null)} />
    </div>
  );
}

function CategoryDialog({ target, categories, onClose }: { target: CategoryInput | null; categories: Category[]; onClose: () => void }) {
  const toast = useToast();
  const [form, setForm] = useState<CategoryInput | null>(target);
  useEffect(() => setForm(target), [target]);
  if (!form) return null;
  const parents = categories.filter((c) => !c.parent_id && c.id !== form.id && c.kind === form.kind);
  const save = async () => {
    try {
      await api.saveCategory(form);
      dataChanged();
      onClose();
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };
  return (
    <Dialog
      open={target !== null}
      onClose={onClose}
      title={form.id ? t("Edit category") : t("New category")}
      footer={
        <>
          {form.id && (
            <div className="mr-auto">
              <DeleteButton
                onConfirm={async () => {
                  await api.deleteCategory(form.id!);
                  dataChanged();
                  onClose();
                }}
              />
            </div>
          )}
          <Button onClick={onClose} className="max-md:hidden">{t("Cancel")}</Button>
          <Button variant="primary" onClick={save}>
            {t("Save")}
          </Button>
        </>
      }
    >
      <Field label={t("Name")}>
        <Input autoFocus value={form.name} onChange={(e) => setForm({ ...form, name: e.target.value })} />
      </Field>
      <Field label={t("Type")}>
        <PickSelect
          options={[
            { value: "expense", label: t("Expense") },
            { value: "income", label: t("Income") },
            { value: "transfer", label: t("Transfer") },
          ]}
          value={form.kind}
          onChange={(v) => setForm({ ...form, kind: v as CategoryKind, parent_id: null })}
        />
      </Field>
      <Field label={t("Parent category")}>
        <PickSelect
          value={form.parent_id ?? ""}
          onChange={(v) => setForm({ ...form, parent_id: v || null })}
          options={[
            { value: "", label: t("None (main category)") },
            ...parents.map((c) => ({
              value: c.id,
              label: categoryName(c),
              color: c.color,
            })),
          ]}
        />
      </Field>
      <Field label={t("Color")}>
        <ColorPicker value={form.color} onChange={(c) => setForm({ ...form, color: c })} />
      </Field>
    </Dialog>
  );
}

function Categories({ slot }: { slot: HTMLElement | null }) {
  const categories = useData(queries.categories());
  const [edit, setEdit] = useState<CategoryInput | null>(null);
  const list = categories.data ?? [];
  const sections: { kind: CategoryKind; title: string }[] = [
    { kind: "expense", title: t("Expenses") },
    { kind: "income", title: t("Income") },
    { kind: "transfer", title: t("Transfers") },
  ];
  return (
    <div className="flex flex-col gap-4">
      <HeaderAction slot={slot}>
        <Button
          variant="primary"
          icon={<Plus className="size-3.5" />}
          className="w-full sm:w-auto"
          onClick={() =>
            setEdit({
              name: "",
              kind: "expense",
              parent_id: null,
              color: DEFAULT_COLOR,
            })
          }
        >
          {t("New category")}
        </Button>
      </HeaderAction>
      {sections.map((s) => (
        <Card key={s.kind} title={s.title}>
          <ul className="divide-y divide-line">
            {list
              .filter((c) => c.kind === s.kind)
              .map((c) => (
                <li key={c.id}>
                  <button
                    type="button"
                    onClick={() =>
                      setEdit({
                        id: c.id,
                        name: categoryName(c),
                        kind: c.kind,
                        parent_id: c.parent_id,
                        color: c.color,
                      })
                    }
                    className="group flex w-full items-center gap-3 py-2 pr-4 text-left text-body hover:bg-subtle"
                    style={{ paddingLeft: c.parent_id ? 40 : 16 }}
                  >
                    <CategoryDot color={c.color} className="size-2.5" />
                    <span className={c.parent_id ? "flex-1" : "flex-1 font-medium"}>{categoryName(c)}</span>
                    {c.transaction_count > 0 && <span className="tabular text-right text-xs text-muted">{c.transaction_count}</span>}
                  </button>
                </li>
              ))}
          </ul>
        </Card>
      ))}
      <CategoryDialog target={edit} categories={list} onClose={() => setEdit(null)} />
    </div>
  );
}

function emptyRule(): RuleInput {
  return {
    name: "",
    enabled: true,
    match_counterparty: null,
    match_purpose: null,
    match_iban: null,
    match_account_id: null,
    direction: "out",
    min_cents: null,
    max_cents: null,
    set_name: null,
    set_category_id: null,
  };
}

function RuleDialog({ target, categories, accounts, onClose }: { target: RuleInput | null; categories: Category[]; accounts: Account[]; onClose: () => void }) {
  const toast = useToast();
  const [form, setForm] = useState<RuleInput | null>(target);
  const [min, setMin] = useState("");
  const [max, setMax] = useState("");
  const [matches, setMatches] = useState<number | null>(null);
  useEffect(() => {
    setForm(target);
    setMin(target?.min_cents ? centsToInput(target.min_cents) : "");
    setMax(target?.max_cents ? centsToInput(target.max_cents) : "");
  }, [target]);
  const full = form
    ? {
        ...form,
        name: form.name || form.match_counterparty || form.match_purpose || t("Rule"),
        min_cents: parseMoney(min),
        max_cents: parseMoney(max),
      }
    : null;
  useEffect(() => {
    if (!full) return;
    const id = setTimeout(() => {
      api
        .previewRule(full)
        .then(setMatches)
        .catch(() => setMatches(null));
    }, 300);
    return () => clearTimeout(id);
  }, [JSON.stringify(full)]);
  if (!form || !full) return null;
  const set = <K extends keyof RuleInput>(key: K, value: RuleInput[K]) => setForm({ ...form, [key]: value });
  const save = async () => {
    try {
      await api.saveRule(full);
      dataChanged();
      onClose();
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };
  return (
    <Dialog
      open={target !== null}
      onClose={onClose}
      wide
      title={form.id ? t("Edit rule") : t("New rule")}
      footer={
        <>
          {form.id && (
            <div className="mr-auto">
              <DeleteButton
                onConfirm={async () => {
                  await api.deleteRule(form.id!);
                  dataChanged();
                  onClose();
                }}
              />
            </div>
          )}
          <Button onClick={onClose} className="max-md:hidden">{t("Cancel")}</Button>
          <Button variant="primary" onClick={save}>
            {t("Save")}
          </Button>
        </>
      }
    >
      <Field label={t("Name")}>
        <Input value={form.name} onChange={(e) => set("name", e.target.value)} placeholder={full.name} />
      </Field>
      <Section title={t("When")} framed>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <Field label={t("Recipient contains")}>
            <Input value={form.match_counterparty ?? ""} onChange={(e) => set("match_counterparty", e.target.value || null)} />
          </Field>
          <Field label={t("Purpose contains")}>
            <Input value={form.match_purpose ?? ""} onChange={(e) => set("match_purpose", e.target.value || null)} />
          </Field>
          <Field label="IBAN">
            <IbanInput value={form.match_iban ?? ""} onChange={(v) => set("match_iban", v || null)} />
          </Field>
          <Field label={t("Account")}>
            <PickSelect
              value={form.match_account_id ?? ""}
              onChange={(v) => set("match_account_id", v || null)}
              options={[
                { value: "", label: t("All accounts") },
                ...accounts.map((a) => ({
                  value: a.id,
                  label: a.name,
                  color: a.color,
                })),
              ]}
            />
          </Field>
          <Field label={t("Direction")}>
            <PickSelect
              options={[
                { value: "any", label: t("All") },
                { value: "in", label: t("In") },
                { value: "out", label: t("Out") },
              ]}
              value={form.direction}
              onChange={(v) => set("direction", v as typeof form.direction)}
            />
          </Field>
          <div className="grid grid-cols-2 gap-2">
            <Field label={t("Min. amount")}>
              <Input inputMode="decimal" value={min} onChange={(e) => setMin(e.target.value)} />
            </Field>
            <Field label={t("Max. amount")}>
              <Input inputMode="decimal" value={max} onChange={(e) => setMax(e.target.value)} />
            </Field>
          </div>
        </div>
      </Section>
      <Section title={t("Then")} framed>
        <div className="grid grid-cols-1 gap-3">
          <Field label={t("Set name")}>
            <Input value={form.set_name ?? ""} onChange={(e) => set("set_name", e.target.value || null)} placeholder={t("Keep")} />
          </Field>
          <Field label={t("Set category")}>
            <PickSelect value={form.set_category_id ?? ""} onChange={(v) => set("set_category_id", v || null)} options={categoryOptions(categories, undefined, t("Keep"))} />
          </Field>
        </div>
      </Section>
      <div className="flex items-center justify-between gap-3">
        <Toggle checked={form.enabled} onChange={(v) => set("enabled", v)} label={t("Active")} />
        {matches !== null && <span className="text-xs text-muted">{t("Matches {n} existing transactions", { n: matches })}</span>}
      </div>
    </Dialog>
  );
}

function Rules() {
  const toast = useToast();
  const rules = useData(queries.rules());
  const categories = useData(queries.categories());
  const accounts = useData(queries.accounts());
  const [edit, setEdit] = useState<RuleInput | null>(null);
  const [query, setQuery] = useState("");
  const all = rules.data ?? [];
  const needle = query.trim().toLowerCase();
  const list = all.filter((r) => !needle || [r.name, r.match_counterparty, r.match_purpose, r.set_name].some((v) => v?.toLowerCase().includes(needle)));
  const cats = new Map((categories.data ?? []).map((c) => [c.id, c]));
  const applyAll = async () => {
    try {
      const n = await api.applyRules();
      toast.success(n === 1 ? t("1 transaction updated") : t("{n} transactions updated", { n }));
      dataChanged();
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };
  const describe = (r: Rule) =>
    [
      r.match_counterparty && t('recipient contains "{text}"', { text: r.match_counterparty }),
      r.match_purpose && t('purpose contains "{text}"', { text: r.match_purpose }),
      r.match_iban && `IBAN ${iban(r.match_iban)}`,
      r.min_cents !== null && `≥ ${money(r.min_cents)}`,
      r.max_cents !== null && `≤ ${money(r.max_cents)}`,
    ]
      .filter(Boolean)
      .join(", ");
  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-col gap-2 sm:flex-row sm:items-center">
        <Input value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t("Search…")} className="w-full sm:w-auto sm:flex-1" />
        <div className="grid grid-cols-2 gap-2 sm:flex">
          <Button className="shrink-0" icon={<Wand2 className="size-3.5" />} onClick={applyAll} disabled={!all.length}>
            {t("Apply to all")}
          </Button>
          <Button variant="primary" className="shrink-0" icon={<Plus className="size-3.5" />} onClick={() => setEdit(emptyRule())}>
            {t("New rule")}
          </Button>
        </div>
      </div>
      <Card>
        {all.length === 0 ? (
          <Empty title={t("No rules yet")} text={t("Create one here, or sort new bookings in the review after an import.")} />
        ) : list.length === 0 ? (
          <Empty title={t("No results")} />
        ) : (
          <ul className="divide-y divide-line border-b border-line last:border-0">
            {list.map((r) => {
              const cat = r.set_category_id ? cats.get(r.set_category_id) : undefined;
              const info = [describe(r), r.set_name && t('name "{name}"', { name: r.set_name })].filter(Boolean);
              return (
                <li key={r.id}>
                  <button
                    type="button"
                    onClick={() => setEdit(r)}
                    className="group flex w-full items-center gap-3 px-4 py-2.5 text-left text-body hover:bg-subtle touch:py-3.5"
                  >
                    <span className="min-w-0 flex-1">
                      <span className="flex min-w-0 items-center gap-2 font-medium">
                        <span className="truncate">{r.name}</span>
                        <span className="shrink-0 font-normal text-muted">({r.matches})</span>
                        {!r.enabled && <Badge>{t("Off")}</Badge>}
                      </span>
                      <span className="block truncate text-xs text-muted">{info.join(" · ")}</span>
                    </span>
                    <span className="flex flex-wrap justify-end gap-1">
                      {cat && (
                        <Badge>
                          <CategoryDot color={cat.color} />
                          {categoryName(cat)}
                        </Badge>
                      )}
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        )}
      </Card>
      <RuleDialog target={edit} categories={categories.data ?? []} accounts={accounts.data ?? []} onClose={() => setEdit(null)} />
    </div>
  );
}

export default function SettingsPage() {
  const { params } = useApp();
  const [tab, setTab] = useState<Tab>((params.tab as Tab) ?? "general");
  const [slot, setSlot] = useState<HTMLDivElement | null>(null);
  return (
    <div className="flex flex-col gap-4">
      <PageHeader title={t("Settings")} subtitle={t("Accounts, categories and rules.")} />
      <div className="overflow-x-auto">
        <Tabs
          items={[
            { value: "general", label: t("General") },
            { value: "accounts", label: t("Accounts") },
            { value: "categories", label: t("Categories") },
            { value: "rules", label: t("Rules") },
          ]}
          value={tab}
          onChange={setTab}
          actions={<div ref={setSlot} className="contents" />}
        />
      </div>
      {tab === "general" && <General />}
      {tab === "accounts" && <Accounts slot={slot} />}
      {tab === "categories" && <Categories slot={slot} />}
      {tab === "rules" && <Rules />}
    </div>
  );
}
