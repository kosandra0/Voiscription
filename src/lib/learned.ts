/** Languages that really are yours: heard in at least 3 sessions and in a tenth of all. One or two stray guesses of the speech
 * provider (it may name Urdu or Italian for Hindi speech) are not shown and not used. The same rule is used by the app. */
export function usualLanguages<T extends { count: number; hidden?: boolean }>(list: T[]): T[] {
  const total = list.reduce((sum, l) => sum + l.count, 0);
  return list.filter((l) => !l.hidden && l.count >= 3 && l.count * 10 >= total);
}
