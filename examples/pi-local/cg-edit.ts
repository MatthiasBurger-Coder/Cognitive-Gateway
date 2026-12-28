// Disposable qualification adapter. A callback cannot enforce its own presence.
import { spawnSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { isAbsolute } from "node:path";
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";

export default function cgEdit(pi: ExtensionAPI) {
  const bridge = process.env.CG_EDIT_BRIDGE;
  const profile = process.env.CG_EDIT_PROFILE;
  const session = randomUUID();
  let turn: string | undefined;

  function consult(cwd: string, event: object, warn?: (message: string) => void) {
    if (!bridge || !profile || !isAbsolute(bridge) || !isAbsolute(profile)) {
      throw new Error("Missing CG adapter configuration");
    }
    const result = spawnSync("/usr/bin/python3", ["-I", "-B", bridge, "pi", profile], {
      cwd, env: { PATH: "/usr/bin:/bin" }, timeout: 6000, killSignal: "SIGKILL",
      input: JSON.stringify({ cwd, session_id: session, turn_id: turn, ...event }),
      encoding: "utf8", maxBuffer: 32768,
    });
    if (result.status !== 0 || result.error) throw new Error("CG consultation failed");
    const reply = JSON.parse(result.stdout);
    if (typeof reply.warning === "string" && warn) {
      try { warn(reply.warning); } catch { /* Optional display cannot veto the edit. */ }
    }
    if (reply.status === "current" && typeof reply.context === "string") return reply.context;
    if (reply.status === "disabled" || reply.status === "reused") return "";
    if (reply.status === "unassisted") return null;
    throw new Error("Invalid CG decision");
  }

  pi.on("before_agent_start", (event, ctx) => {
    turn = undefined;
    if (event.messageType !== "user") return;
    turn = randomUUID();
    try {
      const context = consult(ctx.cwd, { hook_event_name: "UserPromptSubmit", prompt: event.prompt });
      if (context === null) ctx.ui.notify("CG unavailable. Continuing unassisted.", "warning");
      if (context) return { systemPrompt: event.systemPrompt + context };
    } catch {
      turn = undefined;
      ctx.ui.notify("CG consultation failed. Edits blocked.", "error");
    }
  });

  pi.on("tool_call", (event, ctx) => {
    if (turn) {
      if (["read", "find", "grep", "ls"].includes(event.toolName)) return;
      try {
        const context = consult(ctx.cwd, {
          hook_event_name: "PreToolUse", tool_name: event.toolName, tool_input: event.input,
        }, message => ctx.ui.notify(message, "warning"));
        if (context === null) ctx.ui.notify("CG unavailable. Continuing unassisted.", "warning");
        if (context) return { block: true, reason: context };
        return;
      } catch {
        turn = undefined;
      }
    }
    return { block: true, reason: "CG consultation missing or invalid. Edit blocked." };
  });
  pi.on("agent_end", () => { turn = undefined; });
}
