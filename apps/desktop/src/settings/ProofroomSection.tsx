import { useEffect, useState } from "react";
import { KeyRound, RefreshCw } from "lucide-react";
import { call } from "../api/client";
import type { ProofroomStatus, ProofroomSyncResult } from "../api/types";
import { Button, Section, Switch } from "../components/ui";
import { toast } from "../store/toast";
import { errorMessage, formatTimestamp } from "../lib/format";

const input = "h-8 rounded-ui-sm border border-border bg-surface px-2 text-[12.5px] outline-none focus:border-accent/60";

/** Settings → Integrations → Proofroom: review results of game assets update the linked tasks. */
export function ProofroomSection() {
  const [status, setStatus] = useState<ProofroomStatus | null>(null);
  const [url, setUrl] = useState("");
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);

  const load = () =>
    call<ProofroomStatus>("proofroom_status")
      .then((s) => {
        setStatus(s);
        setUrl(s.config.url);
      })
      .catch(() => {});
  useEffect(() => {
    void load();
  }, []);

  const saveConfig = async (patch: Partial<ProofroomStatus["config"]>) => {
    if (!status) return;
    const config = { ...status.config, url: url.trim().replace(/\/+$/, ""), ...patch };
    try {
      await call("set_setting", { key: "proofroom.config", value: config });
      await load();
    } catch (e) {
      toast(errorMessage(e), "error");
    }
  };

  const run = async (what: () => Promise<void>) => {
    setBusy(true);
    try {
      await what();
    } catch (e) {
      toast(errorMessage(e), "error");
    } finally {
      setBusy(false);
      void load();
    }
  };

  const saveToken = () =>
    run(async () => {
      await call("proofroom_set_token", { token: token.trim() });
      setToken("");
      toast("Token saved in the system keychain", "success");
    });

  const test = () =>
    run(async () => {
      await saveConfig({});
      const r = await call<{ agent: string }>("proofroom_test");
      toast(`Connected to Proofroom as agent ${r.agent}`, "success");
    });

  const syncNow = () =>
    run(async () => {
      const r = await call<ProofroomSyncResult>("proofroom_sync");
      const n = r.changes.length + r.reports.length;
      toast(n ? `Proofroom: ${[...r.changes, ...r.reports].join(" · ")}` : "Proofroom: nothing new", "success");
      if (r.unknown_refs.length) toast(`Unknown task references in Proofroom: ${r.unknown_refs.join(", ")}`, "error");
    });

  if (!status) return null;
  const ready = Boolean(status.config.url) && status.has_token;

  return (
    <Section title="Proofroom">
      <p className="text-[12.5px] text-muted">
        Game assets are reviewed in Proofroom. When an agent puts the task reference (e.g. <code className="font-mono">WEB-12</code>) on its Proofroom task, review results come back here: a
        version waiting for review moves the task to <b>Review</b>, a returned one goes back to the agent queue with your comments, an approved one is <b>Done</b>, and an agent&apos;s
        “finished” report lands in the Inbox.
      </p>
      <div className="flex items-center gap-2">
        <input value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://your-proofroom.vercel.app" className={`${input} flex-1`} aria-label="Proofroom address" />
        <Button size="sm" variant="outline" disabled={busy || !url.trim()} onClick={() => saveConfig({}).then(() => toast("Saved", "success"))}>
          Save
        </Button>
      </div>
      <div className="flex items-center gap-2">
        <KeyRound size={14} className="text-muted" />
        <input
          type="password"
          value={token}
          onChange={(e) => setToken(e.target.value)}
          placeholder={status.has_token ? "Token saved — paste a new one to replace it" : "Proofroom agent token (Proofroom → Settings → Add agent)"}
          className={`${input} flex-1`}
          aria-label="Proofroom agent token"
          autoComplete="off"
        />
        <Button size="sm" variant="outline" disabled={busy || token.trim().length < 8} onClick={saveToken}>
          Save token
        </Button>
        {status.has_token && (
          <Button size="sm" variant="ghost" disabled={busy} onClick={() => run(async () => void (await call("proofroom_delete_token")))}>
            Remove
          </Button>
        )}
      </div>
      <div className="flex flex-wrap items-center gap-3">
        <label className="flex items-center gap-2 text-[12.5px]">
          <Switch checked={status.config.enabled} onChange={(v) => saveConfig({ enabled: v })} label="Sync in the background" />
          Sync in the background
        </label>
        <label className="flex items-center gap-1.5 text-[12.5px] text-muted">
          every
          <select
            value={status.config.interval_min}
            onChange={(e) => saveConfig({ interval_min: Number(e.target.value) })}
            className={input}
            aria-label="Sync interval"
          >
            {[1, 2, 5, 15, 60].map((m) => (
              <option key={m} value={m}>
                {m} min
              </option>
            ))}
          </select>
        </label>
        <span className="flex-1" />
        <Button size="sm" variant="outline" disabled={busy || !ready} onClick={test}>
          Test connection
        </Button>
        <Button size="sm" variant="primary" icon={<RefreshCw size={13} />} disabled={busy || !ready} onClick={syncNow}>
          Sync now
        </Button>
      </div>
      <p className="text-[12px] text-muted">
        {status.last_sync
          ? `Last sync ${formatTimestamp(status.last_sync.at)} · ${status.last_sync.changes} change(s)${
              status.last_sync.unknown_refs.length ? ` · unknown references: ${status.last_sync.unknown_refs.join(", ")}` : ""
            }.`
          : "Not synced yet."}{" "}
        The token stays in your system keychain.
      </p>
    </Section>
  );
}
