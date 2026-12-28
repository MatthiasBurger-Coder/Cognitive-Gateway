// One managed extension per isolated Pi process. Never load a workspace helper.
import { appendFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";

export default function activate(pi: ExtensionAPI) {
  const marker = process.env.CG_ACTIVATION_MARKER;
  const python = process.env.CG_ACTIVATION_PYTHON;
  const helper = process.env.CG_ACTIVATION_HELPER;
  pi.on("session_start", () => {
    if (marker) appendFileSync(marker, "session_start\n");
  });
  function consult(event: object) {
    if (!python || !helper || marker) throw new Error("Missing CG turn host");
    const result = spawnSync(python, ["-IB", helper], {
      input: JSON.stringify(event), encoding: "utf8", timeout: 6000, maxBuffer: 32768,
    });
    if (result.status !== 0 || result.error) throw new Error("CG consultation failed");
    return JSON.parse(result.stdout);
  }
  pi.on("before_agent_start", event => {
    if (event.messageType !== "user") return;
    const result = consult({hook_event_name: "UserPromptSubmit", prompt: event.prompt});
    if (result.context) return {systemPrompt: event.systemPrompt + result.context};
  });
  pi.on("tool_call", event => {
    try {
      consult({hook_event_name: "PreToolUse", tool_name: event.toolName, tool_input: event.input});
    } catch {
      return {block: true, reason: "CG consultation unavailable"};
    }
  });
}
