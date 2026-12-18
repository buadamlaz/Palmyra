/** Hands the name of a user just deleted to the users page, which confirms it. */
export function deletedUserState(name: string): { deletedUser: string } {
  return { deletedUser: name };
}

export function deletedUserOf(state: unknown): string | null {
  if (typeof state !== "object" || state === null || !("deletedUser" in state)) {
    return null;
  }
  return typeof state.deletedUser === "string" ? state.deletedUser : null;
}
