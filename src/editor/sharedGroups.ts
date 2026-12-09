import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "./projectSession";
import { useCutroomEvent } from "./useCutroomEvent";

export const defaultGroupId = "00000000-0000-0000-0000-000000000000";
export type SharedGroup = { id: string; name: string };
export type GroupDirectory = {
  groups: SharedGroup[];
  memberships: Record<string, string>;
  projects: { id: string; title: string | null; path: string }[];
};

function useGroupQuery<T>(command: string) {
  const [value, setValue] = useState<T | null>(null);
  const [error, setError] = useState("");
  const version = useRef(0);
  const update = useCallback(async (work: () => Promise<T>) => {
    const request = ++version.current;
    const result = await work();
    if (request === version.current) { setValue(result); setError(""); }
    return result;
  }, []);
  const refresh = useCallback(async () => {
    const loading = update(() => invoke<T>(command));
    const request = version.current;
    try {
      await loading;
    } catch (e) {
      if (request === version.current) { setValue(null); setError(String(e)); }
    }
  }, [command, update]);
  useCutroomEvent("cutroom-shared-groups-changed", () => { void refresh(); });
  useEffect(() => {
    void refresh();
    return () => { version.current++; };
  }, [refresh]);
  return { value, error, refresh, update };
}

export const useGroupDirectory = () => useGroupQuery<GroupDirectory>("shared_groups_list");
export const useProjectGroup = () => useGroupQuery<SharedGroup>("shared_group_current");
