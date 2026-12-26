import { call, type Project } from "../lib/api";

/** Projects something here can belong to; none while that function is off. */
export async function projects(): Promise<Project[]> {
  try {
    if (!(await call("modules.list", {})).some((m) => m.id === "context" && m.enabled)) return [];
    return (await call("projects.list", {})).projects.filter((p) => !p.archived);
  } catch { return []; }
}
