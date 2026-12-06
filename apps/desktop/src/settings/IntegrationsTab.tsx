import { useEffect, useState } from "react";
import { Check, Copy, Download, Terminal } from "lucide-react";
import { call, isTauri, native } from "../api/client";
import { useInfo } from "../api/hooks";
import { toast } from "../store/toast";
import { Button, Section } from "../components/ui";
import { errorMessage } from "../lib/format";
import { ProofroomSection } from "./ProofroomSection";

function CodeBlock({ code, label }: { code: string; label?: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <div className="group relative">
      {label && <div className="mb-1 text-[12px] text-muted">{label}</div>}
      <pre className="selectable overflow-x-auto rounded-ui border border-border bg-bg p-3 font-mono text-[12px] leading-relaxed">{code}</pre>
      <button
        type="button"
        aria-label="Copy"
        onClick={() =>
          navigator.clipboard?.writeText(code).then(() => {
            setCopied(true);
            window.setTimeout(() => setCopied(false), 1200);
          })
        }
        className="absolute top-2 right-2 rounded border border-border bg-surface p-1 text-muted opacity-0 transition-opacity group-hover:opacity-100 hover:text-fg"
        style={label ? { top: 28 } : undefined}
      >
        {copied ? <Check size={13} /> : <Copy size={13} />}
      </button>
    </div>
  );
}

const AGENT_SNIPPET = `## Task management (Tudoli)

Track work in Tudoli. Identify yourself and use JSON output:
  export TUDOLI_AGENT=claude TUDOLI_OUTPUT=json

- Orient: \`tudoli context\`, \`tudoli list\`, \`tudoli show KEY-12\`
- Pick up work: \`tudoli next --claim\`
- Report: \`tudoli comment KEY-12 "progress…"\`, then \`tudoli done KEY-12\`
- Plan: \`tudoli add "Fix flaky test #ci !high @tomorrow"\`,
  \`tudoli schedule KEY-12 --start "fri 14:00" --duration 90\`
- Don't delete tasks; set \`--status Cancelled\` instead.`;

export function IntegrationsTab() {
  const [cli, setCli] = useState<{ bundled: string | null; installed: string | null } | null>(null);
  const [shortcut, setShortcut] = useState("CommandOrControl+Shift+Space");

  useEffect(() => {
    native<{ bundled: string | null; installed: string | null }>("cli_status").then(setCli).catch(() => {});
    call<Record<string, unknown>>("get_settings").then((s) => {
      if (typeof s["ui.global_shortcut"] === "string") setShortcut(s["ui.global_shortcut"] as string);
    });
  }, []);

  const install = async () => {
    try {
      const path = await native<string>("install_cli");
      toast(`Installed: ${path}`, "success");
      setCli(await native("cli_status"));
    } catch (e) {
      toast(errorMessage(e), "error");
    }
  };

  const cmd = cli?.installed ?? "tudoli";

  return (
    <div className="space-y-8">
      <Section title="Command line">
        <p className="text-[12.5px] text-muted">
          The <code className="font-mono">tudoli</code> CLI reads and writes the same database as this app — changes made by agents appear here instantly.
        </p>
        {isTauri ? (
          <div className="flex items-center gap-3 rounded-ui border border-border p-3">
            <Terminal size={18} className="text-muted" />
            <div className="min-w-0 flex-1 text-[12.5px]">
              {cli?.installed ? (
                <>
                  Installed at <code className="font-mono">{cli.installed}</code>
                </>
              ) : (
                "Not on your PATH yet."
              )}
            </div>
            <Button size="sm" variant={cli?.installed ? "outline" : "primary"} icon={<Download size={13} />} disabled={!cli?.bundled} onClick={install}>
              {cli?.installed ? "Reinstall" : "Install CLI"}
            </Button>
          </div>
        ) : (
          <CodeBlock code={"cargo install --path crates/tudoli-cli"} label="Install from source" />
        )}
        <CodeBlock
          label="Try it"
          code={`cd ~/code/my-repo && tudoli init
tudoli add "Fix login redirect #auth !high @tomorrow"
TUDOLI_AGENT=claude tudoli next --claim --json`}
        />
      </Section>

      <ProofroomSection />

      <Section title="MCP server">
        <p className="text-[12.5px] text-muted">Agents that speak the Model Context Protocol get Tudoli tools (get_context, create_task, claim_next_task, schedule_task, …) natively.</p>
        <CodeBlock label="Claude Code" code={`claude mcp add tudoli -- ${cmd} mcp`} />
        <CodeBlock
          label="Claude Desktop / Cursor (mcpServers in the client's config)"
          code={JSON.stringify({ mcpServers: { tudoli: { command: cmd, args: ["mcp"], env: { TUDOLI_AGENT: "claude-desktop" } } } }, null, 2)}
        />
      </Section>

      <Section title="Agent instructions">
        <p className="text-[12.5px] text-muted">
          Paste into your repo's <code className="font-mono">CLAUDE.md</code> or <code className="font-mono">AGENTS.md</code> (or run <code className="font-mono">tudoli instructions</code>).
        </p>
        <CodeBlock code={AGENT_SNIPPET} />
      </Section>

      {isTauri && (
        <Section title="Global quick-add shortcut">
          <div className="flex items-center gap-2">
            <input
              value={shortcut}
              onChange={(e) => setShortcut(e.target.value)}
              className="h-8 flex-1 rounded-ui-sm border border-border bg-surface px-2 font-mono text-[12.5px] outline-none focus:border-accent/60"
              aria-label="Global shortcut"
            />
            <Button
              size="sm"
              onClick={() => call("set_setting", { key: "ui.global_shortcut", value: shortcut }).then(() => toast("Saved — takes effect after restarting Tudoli", "success"))}
            >
              Save
            </Button>
          </div>
          <p className="text-[12px] text-muted">Brings Tudoli to the front with the quick-add bar focused, from any app.</p>
        </Section>
      )}
    </div>
  );
}

export function DataTab() {
  const { data: info } = useInfo();
  const exportJson = async () => {
    try {
      const data = await call("export");
      const text = JSON.stringify(data, null, 2);
      if (isTauri) {
        await navigator.clipboard.writeText(text);
        toast("Export copied to clipboard", "success");
      } else {
        const url = URL.createObjectURL(new Blob([text], { type: "application/json" }));
        const a = document.createElement("a");
        a.href = url;
        a.download = `tudoli-export-${new Date().toISOString().slice(0, 10)}.json`;
        a.click();
        URL.revokeObjectURL(url);
      }
    } catch (e) {
      toast(errorMessage(e), "error");
    }
  };
  return (
    <div className="space-y-8">
      <Section title="Database">
        <div className="space-y-1 text-[13px]">
          <div>
            <span className="text-muted">Location: </span>
            <code className="selectable font-mono text-[12px]">{info?.db_path ?? "…"}</code>
          </div>
          <div>
            <span className="text-muted">Changes recorded: </span>
            {info?.last_seq ?? "…"}
          </div>
          <div>
            <span className="text-muted">Version: </span>
            {info?.version}
          </div>
        </div>
        <p className="text-[12.5px] text-muted">
          Set <code className="font-mono">TUDOLI_DB</code> to use a different file. Everything is local — a single SQLite file you can back up or sync.
        </p>
      </Section>
      <Section title="Export">
        <Button variant="outline" icon={<Download size={13} />} onClick={exportJson}>
          Export everything as JSON
        </Button>
      </Section>
    </div>
  );
}
