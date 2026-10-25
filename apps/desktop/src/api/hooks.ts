import { useMutation, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { call } from "./client";
import { toast } from "../store/toast";
import type {
  Agent,
  AgendaDay,
  AgentPolicy,
  CompleteResult,
  FieldDef,
  NewTask,
  Project,
  Habit,
  ProjectTemplate,
  Run,
  Proposal,
  ProposalStatus,
  SavedView,
  Status,
  Tag,
  Task,
  TaskDetail,
  TaskFilter,
  TaskPatch,
  TudoliEvent,
} from "./types";

export const keys = {
  all: ["tudoli"] as const,
  tasks: (f: TaskFilter) => ["tudoli", "tasks", f] as const,
  task: (ref: string) => ["tudoli", "task", ref] as const,
};

export function invalidateAll(qc: QueryClient) {
  return qc.invalidateQueries({ queryKey: keys.all });
}

export const useProjects = (includeArchived = false) =>
  useQuery({
    queryKey: ["tudoli", "projects", includeArchived],
    queryFn: () => call<Project[]>("list_projects", { include_archived: includeArchived }),
  });

export const useStatuses = (project?: string | null) =>
  useQuery({
    queryKey: ["tudoli", "statuses", project ?? null],
    queryFn: () => call<Status[]>("list_statuses", project ? { project } : {}),
  });

export const useTasks = (filter: TaskFilter, enabled = true) =>
  useQuery({
    queryKey: keys.tasks(filter),
    queryFn: () => call<Task[]>("list_tasks", filter),
    enabled,
    placeholderData: (prev) => prev,
  });

export const useTask = (ref: string | null) =>
  useQuery({
    queryKey: keys.task(ref ?? ""),
    queryFn: () => call<TaskDetail>("get_task", { ref }),
    enabled: !!ref,
    retry: false,
  });

export const useAgenda = (days: number, project?: string | null) =>
  useQuery({
    queryKey: ["tudoli", "agenda", days, project ?? null],
    queryFn: () => call<AgendaDay[]>("agenda", { days, project: project ?? undefined }),
  });

export const useTags = () => useQuery({ queryKey: ["tudoli", "tags"], queryFn: () => call<Tag[]>("list_tags") });

export const useFields = (project?: string | null) =>
  useQuery({
    queryKey: ["tudoli", "fields", project ?? null],
    queryFn: () => call<FieldDef[]>("list_fields", project ? { project } : {}),
  });

export const useViews = () =>
  useQuery({ queryKey: ["tudoli", "views"], queryFn: () => call<SavedView[]>("list_views") });

export const useAgents = () =>
  useQuery({ queryKey: ["tudoli", "agents"], queryFn: () => call<Agent[]>("list_agents") });

export const useDefaultPolicy = () =>
  useQuery({
    queryKey: ["tudoli", "default-policy"],
    queryFn: () => call<AgentPolicy>("get_default_agent_policy"),
  });

export const useEvents = (filter: { actor?: string; limit?: number; entity_id?: number }) =>
  useQuery({
    queryKey: ["tudoli", "events", filter],
    queryFn: () => call<TudoliEvent[]>("list_events", filter),
  });

export const useSettings = () =>
  useQuery({
    queryKey: ["tudoli", "settings"],
    queryFn: () => call<Record<string, unknown>>("get_settings"),
    staleTime: Infinity,
  });

export const useProposals = (status?: ProposalStatus) =>
  useQuery({
    queryKey: ["tudoli", "proposals", status ?? "all"],
    queryFn: () => call<Proposal[]>("list_proposals", status ? { status } : {}),
  });

export const useRuns = (limit = 50) =>
  useQuery({
    queryKey: ["tudoli", "runs", limit],
    queryFn: () => call<Run[]>("list_runs", { limit }),
    refetchInterval: (q) => (q.state.data?.some((r) => r.status === "running") ? 2000 : false),
  });

export const useRunLog = (id: number | null, running: boolean) =>
  useQuery({
    queryKey: ["tudoli", "run-log", id],
    queryFn: () => call<string>("get_run_log", { id, tail: 400 }),
    enabled: id !== null,
    refetchInterval: running ? 1000 : false,
    placeholderData: (prev) => prev,
  });

export const useInfo = () =>
  useQuery({
    queryKey: ["tudoli", "info"],
    queryFn: () => call<{ version: string; db_path: string | null; last_seq: number }>("info"),
  });

/** Generic mutation that refreshes everything on success and toasts errors. */
export function useCall<P extends object, R = unknown>(method: string, opts?: { success?: (r: R) => string | void }) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (params: P) => call<R>(method, params),
    onSuccess: (r) => {
      const msg = opts?.success?.(r);
      if (msg) toast(msg);
      return invalidateAll(qc);
    },
    onError: (e: Error) => toast(e.message, "error"),
  });
}

export const useCreateTask = () => useCall<NewTask, Task>("create_task");
export const useQuickAdd = () => useCall<{ text: string } & Partial<NewTask>, Task>("quick_add");
export const useUpdateTask = () => useCall<{ ref: string } & TaskPatch, Task>("update_task");
export const useDeleteTask = () =>
  useCall<{ ref: string }, Task>("delete_task", { success: (t) => `Deleted ${t.ref}` });
export const useCompleteTask = () =>
  useCall<{ ref: string }, CompleteResult>("complete_task", {
    success: (r) =>
      r.review_requested ? `${r.task.ref} moved to Review` : r.next ? `Done — next ${r.next.ref} scheduled` : undefined,
  });
export const useReopenTask = () => useCall<{ ref: string }, Task>("reopen_task");

/** Toggle done/open with optimistic feedback. */
export function useToggleDone() {
  const complete = useCompleteTask();
  const reopen = useReopenTask();
  return (task: Task) =>
    task.category === "done" || task.category === "cancelled"
      ? reopen.mutate({ ref: task.ref })
      : complete.mutate({ ref: task.ref });
}

export const useProjectTemplates = () =>
  useQuery({ queryKey: ["tudoli", "project-templates"], queryFn: () => call<ProjectTemplate[]>("list_project_templates"), staleTime: Infinity });

export const useHabits = (includeArchived = false) =>
  useQuery({
    queryKey: ["tudoli", "habits", includeArchived],
    queryFn: () => call<Habit[]>("list_habits", { include_archived: includeArchived }),
    // the "today" of a habit changes at midnight
    refetchInterval: 5 * 60 * 1000,
  });
