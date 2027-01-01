// Test-only extension. No model prompt, provider credentials or user configuration.
import { spawnSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";

export default function fixture(pi: ExtensionAPI) {
  pi.on("session_start", async () => {
    if (!process.env.CG_PI_TEST_LAUNCH || process.cwd() !== process.env.HOME) return;
    const { binary, launch } = JSON.parse(process.env.CG_PI_TEST_LAUNCH);
    const results = [0, 1, 2].map((index) => {
      const result = spawnSync(binary, [
        "--operation", "session.continue", "--request", `${index}.json`, ...launch,
      ], { encoding: "utf8", env: {}, timeout: 15000 });
      if (result.status !== (index === 1 ? 1 : 0)) throw new Error("Unexpected cg-local exit");
      return JSON.parse(result.stdout);
    });
    writeFileSync("results.json", JSON.stringify(results), { flag: "wx", mode: 0o600 });
  });
}
