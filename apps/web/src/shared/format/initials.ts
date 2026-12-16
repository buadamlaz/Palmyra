export interface NamedPerson {
  firstName: string;
  lastName: string;
  username: string;
}

/** The first letters of the first and last name, or of the username when both are empty. */
export function initials(person: NamedPerson): string {
  const letters = `${person.firstName.trim().slice(0, 1)}${person.lastName.trim().slice(0, 1)}`;
  return (letters === "" ? person.username.slice(0, 1) : letters).toUpperCase();
}
