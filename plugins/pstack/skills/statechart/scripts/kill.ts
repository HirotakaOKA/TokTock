import { spawn, type ChildProcess } from "node:child_process";
import path from "node:path";

// Only used for the worker created by this check, in its own process group.
export async function stopWorker(worker: ChildProcess): Promise<void> {
  const pid = worker.pid;
  const running = () => worker.exitCode === null && worker.signalCode === null;
  if (!pid || pid <= 1 || !running()) return;
  if (process.platform !== "win32") {
    try {
      process.kill(-pid, "SIGKILL");
      return;
    } catch {
      // The process may already be exiting.
    }
  } else {
    const root = process.env.SystemRoot;
    if (root && path.isAbsolute(root)) {
      const complete = await new Promise<boolean>((resolve) => {
        // Never resolve maintenance tools in the working copy.
        const tool = path.join(root, "System32", "taskkill.exe");
        spawn(tool, ["/pid", String(pid), "/t", "/f"], {
          stdio: "ignore", windowsHide: true, timeout: 5000,
        }).once("error", () => resolve(false)).once("exit", code => resolve(code === 0));
      });
      if (complete) return;
    }
  }
  if (running()) worker.kill("SIGKILL");
  console.error("Could not confirm that all child processes stopped. Check the isolated workspace.");
}
