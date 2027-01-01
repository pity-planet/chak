/** A provider can report either limit independently. A missing report has no percentage. */
export function usageRows<T extends { name: string }>(both: boolean, values: readonly (T | null)[]) {
  const present = values.filter(v => v !== null);
  const names = both ? ["5시간", "주간"] : present.map(v => v.name);
  return names.map(name => ({ name, value: present.find(v => v.name === name) }));
}
