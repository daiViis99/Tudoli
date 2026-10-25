import { Folder, FolderGit2, GraduationCap, HeartPulse, Home, Plane, ShoppingCart, User, Wallet, type LucideIcon } from "lucide-react";
import type { Project } from "../api/types";

const BY_NAME: Record<string, LucideIcon> = {
  "git-branch": FolderGit2,
  user: User,
  home: Home,
  "heart-pulse": HeartPulse,
  wallet: Wallet,
  plane: Plane,
  "graduation-cap": GraduationCap,
  "shopping-cart": ShoppingCart,
};

/** The icon of a project: its template icon, a repo folder for linked code, else a plain folder. */
export function ProjectIcon({ project, size = 15 }: { project: Pick<Project, "icon" | "repo_path" | "color">; size?: number }) {
  const Icon = (project.icon && BY_NAME[project.icon]) || (project.repo_path ? FolderGit2 : Folder);
  return <Icon size={size} style={{ color: project.color ?? undefined }} aria-hidden />;
}
