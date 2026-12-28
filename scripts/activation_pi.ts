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
  const turns = process.env.CG_TURN_RESULT?.split(",") ?? [];
  let context = "";
  function consult(event: object) {
    const id = turns.shift();
    if (!python || !helper || marker || !id) throw new Error("Missing CG turn host");
    const result = spawnSync(python, ["-IB", helper], {
      env: {...process.env, CG_TURN_RESULT: id},
      input: JSON.stringify(event), encoding: "utf8", timeout: 6000, maxBuffer: 32768,
    });
    if (result.status !== 0 || result.error) throw new Error("CG consultation failed");
    return JSON.parse(result.stdout);
  }
  // Inspect the actual managed completions payload, including queued follow-ups.
  // Keep the addition out of Pi's persistent chat and system prompt.
  pi.on("before_provider_request", event => {
    type Content = string | {type: string, text: string}[];
    const body = event.payload as {messages: {role: string, content: Content}[]};
    const last = body.messages.at(-1);
    if (last?.role === "user") {
      context = "";
      const prompt = typeof last.content === "string" ? last.content :
        last.content.map(part => part.text).join("\n");
      context = consult({hook_event_name: "UserPromptSubmit", prompt}).context;
    }
    if (!context) return;
    return {...body, messages: body.messages.map(message => message.role === "system"
      ? {...message, content: typeof message.content === "string" ? message.content + "\n" + context :
        [...message.content, {type: "text", text: context}]} : message)};
  });
  pi.on("tool_call", () => ({block: true, reason: "Text-only CG session"}));
}
