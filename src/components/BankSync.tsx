import { useEffect, useRef, useState } from "react";
import { Landmark, RefreshCw, Smartphone } from "lucide-react";
import { api, errorMessage, type BankConnection, type BankHit, type SyncStep } from "../lib/api";
import { date, isToday, money, relativeTime } from "../lib/format";
import { t } from "../lib/i18n";
import { dataChanged, useDataChanged } from "../lib/nav";
import { syncableBanks } from "../lib/queries";
import { afterFirstSync } from "../lib/sync";
import { setSyncStatus } from "./SyncStatus";
import { DeleteIcon } from "./DeleteButton";
import { Button, Dialog, ErrorNote, Field, IconButton, Input, Section, Toggle, useFloatingPanel, useToast } from "./ui";

const REQUEST = "bank-sync";
const AUTO_KEY = "bank-auto";
const SETTLE_MS = 1500;

export function requestBankSync(connection: BankConnection, auto = false) {
  window.dispatchEvent(new CustomEvent(REQUEST, { detail: { connection, auto } }));
}

export async function requestAllBankSync() {
  for (const connection of await syncableBanks()) requestBankSync(connection);
}

export function autoBankSync(): boolean {
  try {
    return localStorage.getItem(AUTO_KEY) === "1";
  } catch {
    return false;
  }
}

export function setAutoBankSync(on: boolean) {
  try {
    if (on) localStorage.setItem(AUTO_KEY, "1");
    else localStorage.removeItem(AUTO_KEY);
  } catch {}
}

type Phase = { kind: "idle" } | { kind: "pin" } | { kind: "busy" } | { kind: "tan"; run: string; step: SyncStep };

function summary(step: SyncStep): string[] {
  const lines = step.accounts.map((a) => {
    const line =
      a.imported === 1
        ? t("{account}: 1 new booking", { account: a.account_name })
        : t("{account}: {n} new bookings", {
            account: a.account_name,
            n: a.imported,
          });
    const b = a.balance;
    return b && b.file_cents !== b.midas_cents
      ? `${line}. ${t("Bank balance on {date}: {bank}, Midas: {midas}", { date: date(b.date), bank: money(b.file_cents), midas: money(b.midas_cents) })}`
      : line;
  });
  if (step.unlinked.length)
    lines.push(
      t("Not linked, no account with this IBAN: {ibans}", {
        ibans: step.unlinked.join(", "),
      }),
    );
  return lines;
}

const NEW_KEY = "bank-new";

function rememberNew(ids: string[]) {
  if (!ids.length) return;
  try {
    const known: string[] = JSON.parse(localStorage.getItem(NEW_KEY) ?? "[]");
    localStorage.setItem(NEW_KEY, JSON.stringify([...new Set([...known, ...ids])]));
  } catch {}
}

export function newBookings(): Set<string> {
  try {
    return new Set(JSON.parse(localStorage.getItem(NEW_KEY) ?? "[]") as string[]);
  } catch {
    return new Set();
  }
}

export function clearNewBookings(seen: Set<string>) {
  try {
    const left = [...newBookings()].filter((id) => !seen.has(id));
    if (left.length) localStorage.setItem(NEW_KEY, JSON.stringify(left));
    else localStorage.removeItem(NEW_KEY);
  } catch {}
}

const mismatched = (step: SyncStep) => step.unlinked.length > 0 || step.accounts.some((a) => a.balance && a.balance.file_cents !== a.balance.midas_cents);

export function BankSyncHost() {
  const toast = useToast();
  const [queue, setQueue] = useState<{ connection: BankConnection; auto: boolean }[]>([]);
  const [phase, setPhase] = useState<Phase>({ kind: "idle" });
  const [pin, setPin] = useState("");
  const [remember, setRemember] = useState(false);
  const [tan, setTan] = useState("");
  const [checking, setChecking] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout>>();
  const turn = useRef(0);
  const held = useRef<(() => void) | null>(null);
  const shownAt = useRef(0);
  const current = queue[0];
  const background = Boolean(current?.auto);

  useEffect(() => {
    const onRequest = (e: Event) => {
      const detail = (e as CustomEvent<{ connection: BankConnection; auto: boolean }>).detail;
      setQueue((q) => (q.some((x) => x.connection.id === detail.connection.id) ? q : [...q, detail]));
    };
    window.addEventListener(REQUEST, onRequest);
    return () => window.removeEventListener(REQUEST, onRequest);
  }, []);

  const later = (poll: () => void, ms: number) => {
    timer.current = setTimeout(() => {
      if (document.visibilityState === "hidden") {
        held.current = poll;
        return;
      }
      const rest = shownAt.current + SETTLE_MS - Date.now();
      if (rest > 0) return later(poll, rest);
      poll();
    }, ms);
  };

  useEffect(() => {
    const onVisibility = () => {
      if (document.visibilityState === "hidden") return;
      shownAt.current = Date.now();
      const poll = held.current;
      held.current = null;
      if (poll) later(poll, SETTLE_MS);
    };
    document.addEventListener("visibilitychange", onVisibility);
    return () => document.removeEventListener("visibilitychange", onVisibility);
  }, []);

  const next = () => {
    clearTimeout(timer.current);
    held.current = null;
    turn.current += 1;
    setPin("");
    setTan("");
    setChecking(false);
    setPhase({ kind: "idle" });
    setQueue((q) => q.slice(1));
  };

  const handle = (step: SyncStep) => {
    const name = current?.connection.name ?? "";
    if (step.need_pin) return background ? next() : setPhase({ kind: "pin" });
    if (step.tan && step.run) {
      const run = step.run;
      const polling = step.tan.decoupled && !step.tan.ask_before_poll;
      if (background && !polling) {
        api.bankSyncCancel(run).catch(() => {});
        toast.warn(t("{bank} needs a TAN. Fetch it in the account under Bank sync.", { bank: name }));
        return next();
      }
      setTan("");
      setPhase({ kind: "tan", run, step });
      if (polling) later(() => call(() => api.bankSyncPoll(run), true), Math.max(1000, step.tan.wait_ms));
      return;
    }
    dataChanged();
    rememberNew(step.accounts.flatMap((a) => a.new_ids));
    const imported = step.accounts.reduce((n, a) => n + a.imported, 0);
    if (imported > 0) toast.success(imported === 1 ? t("{bank}: 1 new booking", { bank: name }) : t("{bank}: {n} new bookings", { bank: name, n: imported }));
    if (mismatched(step)) toast.warn(`${name}: ${summary(step).join(". ")}`);
    next();
  };

  const call = async (request: () => Promise<SyncStep>, keepOpen = false) => {
    const mine = turn.current;
    if (!background && !keepOpen) setPhase({ kind: "busy" });
    try {
      const step = await request();
      if (turn.current !== mine) return;
      setChecking(false);
      handle(step);
    } catch (e) {
      if (turn.current !== mine) return;
      toast.error(background ? `${current?.connection.name}: ${errorMessage(e)}` : errorMessage(e));
      dataChanged();
      next();
    }
  };

  useEffect(() => {
    if (!current || phase.kind !== "idle") return;
    if (background) setPhase({ kind: "busy" });
    call(() => api.bankSync(current.connection.id, null, false));
  }, [current, phase.kind]);

  useEffect(() => () => clearTimeout(timer.current), []);

  const cancel = () => {
    if (phase.kind === "tan") api.bankSyncCancel(phase.run).catch(() => {});
    next();
  };

  const tanPrompt = phase.kind === "tan" ? phase.step.tan : null;
  const run = phase.kind === "tan" ? phase.run : null;
  const bankBusy = Boolean(current) && phase.kind !== "idle" && (background || phase.kind === "busy");
  const status =
    current && bankBusy
      ? tanPrompt
        ? t("{bank}: approve in your banking app", { bank: current.connection.name })
        : t("Fetching {bank}...", { bank: current.connection.name })
      : null;

  useEffect(() => {
    setSyncStatus("bank", status, current?.connection.name);
  }, [status]);

  useEffect(() => () => setSyncStatus("bank", null), []);

  if (!current || phase.kind === "idle" || bankBusy) return null;

  const footer =
    phase.kind === "pin" ? (
      <>
        <Button onClick={cancel}>{t("Cancel")}</Button>
        <Button variant="primary" disabled={!pin} onClick={() => call(() => api.bankSync(current.connection.id, pin, remember))}>
          {t("Fetch")}
        </Button>
      </>
    ) : tanPrompt && run && !tanPrompt.decoupled ? (
      <>
        <Button onClick={cancel}>{t("Cancel")}</Button>
        <Button variant="primary" disabled={!tan.trim()} onClick={() => call(() => api.bankSyncTan(run, tan))}>
          {t("Confirm")}
        </Button>
      </>
    ) : tanPrompt && run && tanPrompt.ask_before_poll ? (
      <>
        <Button onClick={cancel}>{t("Cancel")}</Button>
        <Button
          variant="primary"
          loading={checking}
          onClick={() => {
            setChecking(true);
            call(() => api.bankSyncPoll(run), true);
          }}
        >
          {t("Approved")}
        </Button>
      </>
    ) : (
      <Button onClick={cancel}>{t("Cancel")}</Button>
    );

  return (
    <Dialog open onClose={cancel} title={current.connection.name} footer={footer}>
      {phase.kind === "pin" && (
        <>
          <Field label={t("Online banking PIN")}>
            <Input type="password" autoFocus value={pin} onChange={(e) => setPin(e.target.value)} autoComplete="off" />
          </Field>
          <Toggle checked={remember} onChange={setRemember} label={t("Remember PIN on this device")} hint={t("Needed to fetch on start without asking")} />
        </>
      )}
      {tanPrompt && (
        <>
          {tanPrompt.rejected && <p className="text-body text-neg">{tanPrompt.rejected}</p>}
          {tanPrompt.decoupled ? (
            <div className="flex items-start gap-3">
              <Smartphone className="mt-0.5 size-5 shrink-0 text-muted" />
              <p data-selectable className="text-body wrap-anywhere">
                {tanPrompt.challenge || t("Approve the access in your banking app.")}
              </p>
            </div>
          ) : (
            <>
              <p data-selectable className="text-body wrap-anywhere">
                {tanPrompt.challenge}
              </p>
              <Field label="TAN">
                <Input autoFocus inputMode="numeric" autoComplete="one-time-code" value={tan} onChange={(e) => setTan(e.target.value)} />
              </Field>
            </>
          )}
        </>
      )}
    </Dialog>
  );
}

export function useBankAutoSync(ready: boolean) {
  const started = useRef(false);
  useEffect(() => {
    if (!ready || started.current || !autoBankSync()) return;
    started.current = true;
    afterFirstSync()
      .then(syncableBanks)
      .then((list) => {
        for (const c of list) if (!isToday(c.last_sync_at)) requestBankSync(c, true);
      })
      .catch(() => {});
  }, [ready]);
}

export function blzOf(iban: string | null): string | null {
  const clean = (iban ?? "").replace(/\s/g, "").toUpperCase();
  return clean.startsWith("DE") && clean.length === 22 ? clean.slice(4, 12) : null;
}

export function BankLink({ accountId, iban }: { accountId: string; iban: string | null }) {
  const toast = useToast();
  const [available, setAvailable] = useState(false);
  const [list, setList] = useState<BankConnection[]>([]);
  const [bank, setBank] = useState<BankHit | null>(null);
  const [user, setUser] = useState("");
  const [saving, setSaving] = useState(false);
  const savedLogins = useFloatingPanel(220, 320, t("Bank sync"));
  const blz = blzOf(iban);

  const reload = () =>
    api
      .bankConnections()
      .then(setList)
      .catch(() => setList([]));
  useEffect(() => {
    api
      .fintsAvailable()
      .then(setAvailable)
      .catch(() => setAvailable(false));
    reload();
  }, []);
  useDataChanged(reload);
  useEffect(() => {
    setBank(null);
    if (!blz) return;
    api
      .fintsBanks(blz)
      .then((hits) => setBank(hits.find((h) => h.blz === blz) ?? null))
      .catch(() => setBank(null));
  }, [blz]);

  if (!available) return null;
  const linked = list.find((c) => c.accounts.some((a) => a.id === accountId));
  const others = linked ? [] : list.filter((c) => c.blz === blz);

  const remove = async (id: string) => {
    try {
      await api.deleteBankConnection(id);
      dataChanged();
    } catch (e) {
      toast.error(errorMessage(e));
    }
  };

  const connect = async () => {
    if (!bank) return;
    setSaving(true);
    try {
      const saved = await api.saveBankConnection({
        id: null,
        name: bank.name,
        blz: bank.blz,
        user_id: user,
      });
      setUser("");
      await reload();
      requestBankSync(saved);
    } catch (e) {
      toast.error(errorMessage(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <section className="flex flex-col gap-1" aria-label={t("Bank sync")}>
      <span className="text-xs font-medium text-muted">{t("Bank sync")}</span>
      {linked ? (
        <>
          <div className="flex items-center gap-3 rounded-md border border-line px-3 py-2.5">
            <Landmark className="size-4 shrink-0 text-muted" />
            <div className="min-w-0 flex-1">
              <div className="truncate text-body">{[linked.name, linked.user_id].filter(Boolean).join(" · ")}</div>
              <div className="text-xs text-muted">
                {linked.last_sync_at
                  ? t("Fetched {time}", {
                      time: relativeTime(linked.last_sync_at),
                    })
                  : t("Not fetched yet")}
              </div>
            </div>
            <div className="flex items-center gap-1 md:gap-3">
              <Button size="sm" icon={<RefreshCw className="size-3.5" />} className="max-md:hidden" onClick={() => requestBankSync(linked)}>
                {t("Fetch")}
              </Button>
              <IconButton label={t("Fetch")} className="md:hidden" onClick={() => requestBankSync(linked)}>
                <RefreshCw className="size-3.5" />
              </IconButton>
              <DeleteIcon label={t("Remove bank connection")} onConfirm={() => remove(linked.id)} />
            </div>
          </div>
          {linked.last_error && (
            <div className="mt-1">
              <ErrorNote message={linked.last_error} />
            </div>
          )}
        </>
      ) : !blz || !bank ? (
        <div className="flex items-center gap-3 rounded-md border border-line px-3 py-2.5">
          <Landmark className="size-4 shrink-0 text-muted" />
          <span className="min-w-0 flex-1 text-body text-muted">{t("This account cannot be fetched over FinTS.")}</span>
        </div>
      ) : (
        <>
          <div className="flex flex-col gap-2 sm:flex-row">
            <div
              ref={savedLogins.anchor}
              className="min-w-0 flex-1"
              onFocusCapture={() => {
                if (others.length) savedLogins.show();
              }}
              onBlurCapture={(event) => {
                const next = event.relatedTarget;
                if (next instanceof Node && (savedLogins.anchor.current?.contains(next) || savedLogins.popup.current?.contains(next))) return;
                savedLogins.hide();
              }}
            >
              <Input
                aria-label={t("Login name at {bank}", { bank: bank.name })}
                aria-expanded={savedLogins.open}
                value={user}
                onChange={(e) => setUser(e.target.value)}
                placeholder={t("Login name at {bank}", { bank: bank.name })}
                autoCapitalize="none"
                autoCorrect="off"
                spellCheck={false}
                autoComplete="off"
              />
              {savedLogins.open &&
                others.length > 0 &&
                savedLogins.panel(
                  <div className="divide-y divide-line" role="group" aria-label={t("Saved bank logins")}>
                    {others.map((c) => (
                      <div key={c.id} className="group flex items-center gap-2 px-2 hover:bg-hover focus-within:bg-hover">
                        <Button
                          variant="ghost"
                          size="sm"
                          className="h-10 min-w-0 flex-1 justify-start rounded-none bg-transparent px-1 hover:bg-transparent"
                          icon={<RefreshCw className="size-3.5 shrink-0" />}
                          onClick={() => requestBankSync(c)}
                        >
                          <span className="truncate">{t("Fetch with login {user}", { user: c.user_id ?? c.name })}</span>
                        </Button>
                        <DeleteIcon label={t("Remove bank connection")} onConfirm={() => remove(c.id)} />
                      </div>
                    ))}
                  </div>,
                )}
            </div>
            <Button variant="primary" className="shrink-0" disabled={!user.trim()} loading={saving} onClick={connect}>
              {t("Connect")}
            </Button>
          </div>
        </>
      )}
    </section>
  );
}

export function BankAutoToggle() {
  const [shown, setShown] = useState(false);
  const [auto, setAuto] = useState(autoBankSync);
  useEffect(() => {
    Promise.all([api.fintsAvailable(), api.bankConnections()])
      .then(([available, list]) => setShown(available && list.length > 0))
      .catch(() => setShown(false));
  }, []);
  if (!shown) return null;
  return (
    <Section title={t("Bank sync")}>
      <Toggle
        checked={auto}
        onChange={(v) => {
          setAuto(v);
          setAutoBankSync(v);
        }}
        label={t("Fetch once a day on this device")}
        hint={t("For all banks with a remembered PIN.")}
      />
    </Section>
  );
}
